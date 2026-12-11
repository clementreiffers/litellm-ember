//! Client LiteLLM minimal mais réel, porté de `src-tauri/src/litellm.rs`.
//!
//! Mêmes endpoints que l'app Tauri, même périmètre (clé administrateur =
//! tout le proxy, sinon portée à la clé via un hash SHA-256 de la clé,
//! jamais la clé elle-même) et mêmes agrégations. Ce qui n'est pas porté
//! ici : le cache fin des journées (`daily.rs`), l'historique local des
//! harnais et la déduplication inter-cycles du service complet — voir
//! `docs/gpui-interface.md`. Aucune donnée n'est inventée : un onglet sans
//! réponse réseau reste vide avec son message d'erreur.

use chrono::{DateTime, Duration, Local, NaiveDate, TimeZone, Timelike, Utc};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use shared::{
    Activity, DayCost, HistoryDay, HourBucket, ModelActivity, ModelCost, ModelUsage,
    PromptCacheUsage, Stats, TopRequest, WeekDetails,
};
use std::collections::HashMap;
use std::sync::Mutex;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    Message(String),
}

impl From<Error> for String {
    fn from(error: Error) -> Self {
        error.to_string()
    }
}

pub struct KeyData {
    pub period_spend: f64,
    pub whole_proxy: bool,
    pub max_budget: Option<f64>,
    pub budget_reset_at: Option<String>,
    pub period_start: Option<String>,
}

fn parse_date(s: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(s.get(..10)?, "%Y-%m-%d").ok()
}

fn parse_instant(value: &str) -> Option<DateTime<Utc>> {
    value
        .parse()
        .ok()
        .or_else(|| parse_date(value)?.and_hms_opt(0, 0, 0).map(|d| d.and_utc()))
}

fn parse_duration(value: &str) -> Option<Duration> {
    let split = value
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(value.len());
    let n: i64 = value[..split].parse().ok()?;
    if n <= 0 {
        return None;
    }
    let factor = match &value[split..] {
        "s" => 1,
        "m" => 60,
        "h" => 3600,
        "d" | "" => 86400,
        "w" => 7 * 86400,
        "mo" => 30 * 86400,
        _ => return None,
    };
    Duration::try_seconds(n.checked_mul(factor)?)
}

fn period_start(info: &KeyInfoInner) -> Option<String> {
    let reset = parse_instant(info.budget_reset_at.as_deref()?)?;
    let duration = parse_duration(info.budget_duration.as_deref().unwrap_or("7d"))?;
    Some(reset.checked_sub_signed(duration)?.to_rfc3339())
}

fn project_instants(
    spend: f64,
    start: DateTime<Utc>,
    reset: DateTime<Utc>,
    now: DateTime<Utc>,
) -> Option<f64> {
    let total = (reset - start).num_seconds() as f64;
    let elapsed = (now - start).num_seconds() as f64;
    let projection = spend / elapsed * total;
    (total > 0.0 && elapsed >= 21600.0 && now <= reset && projection.is_finite())
        .then_some(projection)
}

/// `openai/gpt-6-sol` et `gpt-6-sol` sont le même modèle ; `bedrock/invoke/x` → `x`.
pub fn normalize_model(name: &str) -> Option<&str> {
    let short = name.rsplit('/').next().unwrap_or(name).trim();
    (!short.is_empty()).then_some(short)
}

#[derive(Deserialize)]
struct KeyInfo {
    info: KeyInfoInner,
}

#[derive(Deserialize)]
struct KeyInfoInner {
    spend: f64,
    user_id: Option<String>,
    max_budget: Option<f64>,
    budget_reset_at: Option<String>,
    budget_duration: Option<String>,
}

#[derive(Deserialize)]
pub(crate) struct DaySummary {
    #[serde(default)]
    models: HashMap<String, f64>,
    #[serde(default)]
    spend: f64,
    #[serde(default, rename = "startTime")]
    start_time: Option<String>,
}

#[derive(Deserialize, Clone)]
struct LogRow {
    #[serde(default)]
    model: String,
    #[serde(default)]
    spend: f64,
    #[serde(default, rename = "prompt_tokens")]
    prompt: u64,
    #[serde(default, rename = "completion_tokens")]
    completion: u64,
    #[serde(default, rename = "total_tokens")]
    total: u64,
    #[serde(rename = "startTime")]
    start_time: Option<DateTime<Utc>>,
    #[serde(default, rename = "endTime")]
    end_time: Option<DateTime<Utc>>,
    #[serde(default, rename = "completionStartTime")]
    completion_start: Option<DateTime<Utc>>,
    #[serde(default)]
    status: Option<String>,
    #[serde(default, rename = "cache_hit")]
    cache_hit: Option<serde_json::Value>,
    #[serde(
        default,
        rename = "metadata",
        deserialize_with = "deserialize_prompt_cache"
    )]
    prompt_cache: Option<(u64, u64)>,
}

fn deserialize_prompt_cache<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<(u64, u64)>, D::Error> {
    let mut metadata = serde_json::Value::deserialize(deserializer)?;
    if let Some(encoded) = metadata.as_str() {
        metadata = serde_json::from_str(encoded).unwrap_or_default();
    }
    let counts = (|| {
        let usage = metadata.get("usage_object")?;
        let input = usage.get("prompt_tokens")?.as_u64()?;
        let cached = usage
            .get("prompt_tokens_details")?
            .get("cached_tokens")?
            .as_u64()?;
        (cached <= input).then_some((input, cached))
    })();
    Ok(counts)
}

impl LogRow {
    fn failed(&self) -> bool {
        self.status.as_deref() == Some("failure")
    }

    fn cache(&self) -> Option<bool> {
        use serde_json::Value;
        match self.cache_hit.as_ref()? {
            Value::Bool(b) => Some(*b),
            Value::String(s) if s.eq_ignore_ascii_case("true") => Some(true),
            Value::String(s) if s.eq_ignore_ascii_case("false") => Some(false),
            _ => None,
        }
    }

    fn latency_ms(&self) -> Option<f64> {
        let ms = (self.end_time? - self.start_time?).num_milliseconds() as f64;
        (ms > 0.0).then_some(ms)
    }

    fn ttft_ms(&self) -> Option<f64> {
        let ms = (self.completion_start? - self.start_time?).num_milliseconds() as f64;
        (ms > 0.0).then_some(ms)
    }
}

fn record_prompt_cache(summary: &mut PromptCacheUsage, row: &LogRow) {
    if row.failed() || row.cache() == Some(true) {
        return;
    }
    summary.eligible_requests += 1;
    if let Some((input, cached)) = row.prompt_cache {
        if let (Some(input), Some(cached)) = (
            summary.input_tokens.checked_add(input),
            summary.cached_tokens.checked_add(cached),
        ) {
            summary.reported_requests += 1;
            summary.input_tokens = input;
            summary.cached_tokens = cached;
        }
    }
}

pub(crate) fn aggregate_totals(days: &[DaySummary]) -> Vec<ModelCost> {
    let mut acc: HashMap<&str, f64> = HashMap::new();
    for (name, spend) in days.iter().flat_map(|d| d.models.iter()) {
        if let Some(model) = normalize_model(name) {
            *acc.entry(model).or_default() += spend;
        }
    }
    let mut out: Vec<_> = acc
        .into_iter()
        .map(|(model, spend)| ModelCost {
            model: model.to_owned(),
            spend,
        })
        .collect();
    out.sort_by(|a, b| b.spend.total_cmp(&a.spend).then(a.model.cmp(&b.model)));
    out
}

fn aggregate_today(rows: &[LogRow], today: NaiveDate, timezone: &impl TimeZone) -> Vec<ModelUsage> {
    let mut acc: HashMap<&str, ModelUsage> = HashMap::new();
    for row in rows {
        let Some(start) = row.start_time else {
            continue;
        };
        if start.with_timezone(timezone).date_naive() != today {
            continue;
        }
        let Some(model) = normalize_model(&row.model) else {
            continue;
        };
        let u = acc.entry(model).or_insert_with(|| ModelUsage {
            model: model.to_owned(),
            ..Default::default()
        });
        u.spend += row.spend;
        u.requests += 1;
        u.prompt_tokens += row.prompt;
        u.completion_tokens += row.completion;
        u.total_tokens += row.total;
    }
    let mut out: Vec<_> = acc.into_values().collect();
    out.sort_by(|a, b| {
        b.total_tokens
            .cmp(&a.total_tokens)
            .then(a.model.cmp(&b.model))
    });
    out
}

/// Percentile par rang le plus proche ; `None` si la liste est vide.
fn percentile_sorted(values: &[f64], p: f64) -> Option<f64> {
    if values.is_empty() {
        return None;
    }
    let idx = ((p / 100.0) * (values.len() - 1) as f64).round() as usize;
    Some(values[idx])
}

fn aggregate_activity(rows: &[LogRow], today: NaiveDate, timezone: &impl TimeZone) -> Activity {
    let mut hourly = vec![HourBucket::default(); 24];
    let mut request_count = 0_u64;
    let mut top: Option<&LogRow> = None;

    #[derive(Default)]
    struct Acc {
        requests: u64,
        errors: u64,
        spend: f64,
        tokens: u64,
        latencies: Vec<f64>,
        prompt_cache: PromptCacheUsage,
    }
    let mut per_model: HashMap<&str, Acc> = HashMap::new();
    let (mut errors, mut spend, mut tokens) = (0_u64, 0.0_f64, 0_u64);
    let (mut hits, mut tracked) = (0_u64, 0_u64);
    let mut prompt_cache = PromptCacheUsage::default();
    let (mut latencies, mut ttfts) = (Vec::new(), Vec::new());

    for r in rows {
        let Some(local) = r.start_time.map(|t| t.with_timezone(timezone)) else {
            continue;
        };
        if local.date_naive() != today {
            continue;
        }
        request_count += 1;
        if r.spend > 0.0 && top.is_none_or(|previous| r.spend.total_cmp(&previous.spend).is_ge()) {
            top = Some(r);
        }
        let failed = r.failed();
        record_prompt_cache(&mut prompt_cache, r);
        errors += failed as u64;
        spend += r.spend;
        tokens += r.total;
        if let Some(hit) = r.cache() {
            tracked += 1;
            hits += hit as u64;
        }
        if !failed {
            latencies.extend(r.latency_ms());
            ttfts.extend(r.ttft_ms());
        }
        let bucket = &mut hourly[local.hour() as usize];
        bucket.requests += 1;
        bucket.spend += r.spend;
        if let Some(model) = normalize_model(&r.model) {
            let a = per_model.entry(model).or_default();
            a.requests += 1;
            record_prompt_cache(&mut a.prompt_cache, r);
            a.errors += failed as u64;
            a.spend += r.spend;
            a.tokens += r.total;
            if !failed {
                a.latencies.extend(r.latency_ms());
            }
        }
    }

    let requests = request_count.max(1) as f64;
    latencies.sort_by(f64::total_cmp);
    ttfts.sort_by(f64::total_cmp);
    let mut per_model: Vec<ModelActivity> = per_model
        .into_iter()
        .map(|(model, mut a)| {
            let requests = a.requests.max(1) as f64;
            a.latencies.sort_by(f64::total_cmp);
            ModelActivity {
                model: model.to_owned(),
                requests: a.requests,
                prompt_cache: a.prompt_cache,
                errors: a.errors,
                spend: a.spend,
                avg_cost: a.spend / requests,
                avg_tokens: a.tokens as f64 / requests,
                latency_p50_ms: percentile_sorted(&a.latencies, 50.0),
                latency_p95_ms: percentile_sorted(&a.latencies, 95.0),
            }
        })
        .collect();
    per_model.sort_by(|a, b| b.requests.cmp(&a.requests).then(a.model.cmp(&b.model)));

    let top_request = top.map(|r| TopRequest {
        model: normalize_model(&r.model).unwrap_or_default().to_owned(),
        spend: r.spend,
        total_tokens: r.total,
        time: r
            .start_time
            .map(|t| {
                t.with_timezone(timezone)
                    .naive_local()
                    .format("%H:%M")
                    .to_string()
            })
            .unwrap_or_default(),
    });

    Activity {
        requests: request_count,
        errors,
        avg_cost: spend / requests,
        avg_tokens: tokens as f64 / requests,
        cache_rate: (tracked > 0).then(|| hits as f64 / tracked as f64),
        prompt_cache,
        latency_p50_ms: percentile_sorted(&latencies, 50.0),
        latency_p95_ms: percentile_sorted(&latencies, 95.0),
        ttft_p50_ms: percentile_sorted(&ttfts, 50.0),
        per_model,
        hourly,
        top_request,
    }
}

fn aggregate_days(summary: &[DaySummary], start: NaiveDate, today: NaiveDate) -> Vec<DayCost> {
    let mut by_day: HashMap<NaiveDate, f64> = HashMap::new();
    for d in summary {
        if let Some(date) = d.start_time.as_deref().and_then(parse_date) {
            *by_day.entry(date).or_default() += d.spend;
        }
    }
    let first = start.max(today - Duration::days(13));
    (0..=(today - first).num_days())
        .map(|i| {
            let date = first + Duration::days(i);
            DayCost {
                date: date.to_string(),
                spend: by_day.get(&date).copied().unwrap_or(0.0),
            }
        })
        .collect()
}

/// Nombre de jours affichés dans l'historique (calendrier 30 jours).
pub const HISTORY_DAYS: i64 = 30;

pub struct Client {
    http: reqwest::blocking::Client,
    base_url: String,
    api_key: String,
    /// `None` : portée inconnue ; `Some(None)` : clé administrateur (tout le proxy).
    user_id: Mutex<Option<Option<String>>>,
}

impl Client {
    pub fn new(base_url: &str, api_key: String) -> Result<Self, String> {
        if base_url.trim().is_empty() {
            return Err("Endpoint LiteLLM manquant".into());
        }
        let http = reqwest::blocking::Client::builder()
            .timeout(std::time::Duration::from_secs(60))
            .build()
            .map_err(|e| format!("requête échouée: {}", e.without_url()))?;
        Ok(Self {
            http,
            base_url: crate::settings::validate_url(base_url)?,
            api_key,
            user_id: Mutex::new(None),
        })
    }

    fn scoped_path(&self, path: String) -> String {
        let guard = self.user_id.lock().expect("portée empoisonnée");
        match guard.as_ref() {
            Some(Some(_)) => format!(
                "{path}&api_key={:x}",
                Sha256::digest(self.api_key.as_bytes())
            ),
            _ => path,
        }
    }

    fn get<T: for<'de> Deserialize<'de>>(&self, path: &str) -> Result<T, String> {
        let url = format!("{}{}", self.base_url, path);
        let resp = self
            .http
            .get(&url)
            .bearer_auth(&self.api_key)
            .send()
            .map_err(|e| format!("requête échouée: {}", e.without_url()))?;
        let safe_path = path.split('?').next().unwrap_or(path);
        let status = resp.status();
        if !status.is_success() {
            return Err(format!("HTTP {status} sur {safe_path}"));
        }
        resp.json()
            .map_err(|e| format!("réponse invalide ({safe_path}): {}", e.without_url()))
    }

    /// Étape 1 : dépense de la période de budget en cours (`/key/info`).
    pub fn fetch_key(&self) -> Result<KeyData, String> {
        let key: KeyInfo = self.get("/key/info")?;
        let user_id = key.info.user_id.clone();
        *self.user_id.lock().expect("portée empoisonnée") = Some(user_id.clone());
        Ok(KeyData {
            period_spend: key.info.spend,
            whole_proxy: user_id.is_none(),
            max_budget: key.info.max_budget,
            budget_reset_at: key.info.budget_reset_at.clone(),
            period_start: period_start(&key.info),
        })
    }

    /// Étape 2 : coût par modèle depuis le début de la période (agrégat, sans tokens).
    pub fn fetch_models(&self, period_start: Option<&str>) -> Result<Vec<ModelCost>, String> {
        let now = Utc::now().date_naive();
        let tomorrow = now + Duration::days(1);
        let start = period_start
            .and_then(parse_date)
            .map(|d| d.to_string())
            .unwrap_or_else(|| (now - Duration::days(7)).to_string());
        let path = self.scoped_path(format!(
            "/spend/logs?summarize=true&start_date={start}&end_date={tomorrow}"
        ));
        let summary: Vec<DaySummary> = self.get(&path)?;
        Ok(aggregate_totals(&summary))
    }

    /// Lignes détaillées d'une journée locale donnée (bornes UTC de la
    /// journée) : même endpoint que pour aujourd'hui, avec la date en
    /// paramètre — c'est comme ça que l'app Tauri récupère le détail
    /// d'un jour de l'historique (`day_usage`).
    fn fetch_day_rows(&self, date: NaiveDate) -> Result<Vec<LogRow>, String> {
        let start = date
            .and_hms_opt(0, 0, 0)
            .and_then(|d| d.and_local_timezone(Local).earliest())
            .map(|d| d.with_timezone(&Utc).date_naive())
            .unwrap_or(date);
        let end = date + Duration::days(1);
        let path = self.scoped_path(format!(
            "/spend/logs?summarize=false&start_date={start}&end_date={end}"
        ));
        self.get(&path)
    }

    /// Lignes détaillées de la journée locale (bornes UTC de la journée).
    fn fetch_today_rows(&self) -> Result<(NaiveDate, Vec<LogRow>), String> {
        let today = Local::now().date_naive();
        Ok((today, self.fetch_day_rows(today)?))
    }

    pub fn fetch_today(&self) -> Result<Vec<ModelUsage>, String> {
        let (today, rows) = self.fetch_today_rows()?;
        Ok(aggregate_today(&rows, today, &Local))
    }

    /// Usage par modèle d'une journée donnée (YYYY-MM-DD, locale) :
    /// sert au détail du jour sélectionné dans l'Historique. Même
    /// agrégation que pour aujourd'hui ; une journée sans consommation
    /// renvoie une liste vide, pas une erreur.
    pub fn fetch_day_usage(&self, date: &str) -> Result<Vec<ModelUsage>, String> {
        let date = NaiveDate::parse_from_str(date, "%Y-%m-%d")
            .map_err(|_| format!("Date invalide : {date}"))?;
        let rows = self.fetch_day_rows(date)?;
        Ok(aggregate_today(&rows, date, &Local))
    }

    pub fn fetch_activity(&self) -> Result<Activity, String> {
        let (today, rows) = self.fetch_today_rows()?;
        Ok(aggregate_activity(&rows, today, &Local))
    }

    /// Historique 30 jours : un coût par jour (UTC), jours sans dépense = 0.
    pub fn fetch_history(&self) -> Result<Vec<HistoryDay>, String> {
        let today = Utc::now().date_naive();
        let start = today - Duration::days(HISTORY_DAYS - 1);
        let end = today + Duration::days(1);
        let path = self.scoped_path(format!(
            "/spend/logs?summarize=true&start_date={start}&end_date={end}"
        ));
        let rows: Vec<DaySummary> = self.get(&path)?;
        let mut by_day: HashMap<NaiveDate, f64> = HashMap::new();
        for row in &rows {
            if let Some(date) = row.start_time.as_deref().and_then(parse_date) {
                *by_day.entry(date).or_default() += row.spend;
            }
        }
        Ok((0..HISTORY_DAYS)
            .map(|i| {
                let date = start + Duration::days(i);
                HistoryDay {
                    date: date.to_string(),
                    spend: Some(by_day.get(&date).copied().unwrap_or(0.0)),
                }
            })
            .collect())
    }

    /// Onglet « Semaine » : coût par jour depuis le début de la période + projection.
    pub fn fetch_week(
        &self,
        period_start: Option<&str>,
        budget_reset_at: Option<&str>,
        period_spend: f64,
    ) -> Result<WeekDetails, String> {
        let now = Utc::now();
        let today = now.date_naive();
        let start = period_start
            .and_then(parse_date)
            .unwrap_or(today - Duration::days(6));
        let path = self.scoped_path(format!(
            "/spend/logs?summarize=true&start_date={start}&end_date={}",
            today + Duration::days(1)
        ));
        let summary: Vec<DaySummary> = self.get(&path)?;
        Ok(WeekDetails {
            days: aggregate_days(&summary, start, today),
            projection: period_start
                .and_then(parse_instant)
                .zip(budget_reset_at.and_then(parse_instant))
                .and_then(|(start, reset)| project_instants(period_spend, start, reset, now)),
        })
    }

    /// Cycle complet du panneau : budget + modèles de la période + journée.
    /// En cas d'échec d'une étape secondaire, l'erreur est conservée mais les
    /// valeurs déjà connues sont gardées (comme dans le service Tauri).
    pub fn fetch_stats(&self, previous: &Stats) -> Stats {
        let mut stats = previous.clone();
        stats.refreshing = false;
        match self.fetch_key() {
            Ok(key) => {
                stats.period_spend = key.period_spend;
                stats.total_spend = key.period_spend;
                stats.whole_proxy = key.whole_proxy;
                stats.max_budget = key.max_budget;
                stats.budget_reset_at = key.budget_reset_at.clone();
                stats.period_start = key.period_start.clone();
                stats.error = None;
                stats.updated_at = Some(Local::now().format("%H:%M:%S").to_string());
                stats.today_date = Some(Local::now().format("%Y-%m-%d").to_string());
                match self.fetch_models(key.period_start.as_deref()) {
                    Ok(models) => stats.models_total = models,
                    Err(e) => stats.error = Some(e),
                }
                match self.fetch_today() {
                    Ok(today) => stats.today = today,
                    Err(e) => {
                        if stats.error.is_none() {
                            stats.error = Some(e);
                        }
                    }
                }
            }
            Err(e) => {
                stats.error = Some(e);
            }
        }
        stats
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use httpmock::prelude::*;

    fn client(server: &MockServer) -> Client {
        Client::new(&server.base_url(), "test-key".into()).unwrap()
    }

    #[test]
    fn normalize_model_strips_provider_prefixes() {
        assert_eq!(normalize_model("openai/gpt-6-sol"), Some("gpt-6-sol"));
        assert_eq!(normalize_model("bedrock/invoke/x"), Some("x"));
        assert_eq!(normalize_model("gpt-4"), Some("gpt-4"));
        assert_eq!(normalize_model(""), None);
        assert_eq!(normalize_model("a/"), None);
    }

    #[test]
    fn period_start_subtracts_budget_duration_from_reset() {
        let info = KeyInfoInner {
            spend: 0.0,
            user_id: None,
            max_budget: None,
            budget_reset_at: Some("2026-10-12T00:00:00Z".into()),
            budget_duration: Some("7d".into()),
        };
        assert_eq!(
            period_start(&info).as_deref(),
            Some("2026-10-05T00:00:00+00:00")
        );
    }

    #[test]
    fn projection_requires_six_hours_elapsed_and_a_future_reset() {
        let start = Utc::now() - Duration::hours(7);
        let reset = Utc::now() + Duration::days(1);
        assert!(project_instants(10.0, start, reset, Utc::now()).is_some());
        let recent = Utc::now() - Duration::hours(1);
        assert!(project_instants(10.0, recent, reset, Utc::now()).is_none());
    }

    #[test]
    fn fetch_key_and_models_use_the_same_endpoints_as_the_tauri_app() {
        let server = MockServer::start();
        server.mock(|when, then| {
            when.path("/key/info");
            then.status(200).json_body(serde_json::json!({
                "info": {"spend": 10.0, "max_budget": 100.0, "budget_reset_at": "2026-10-12T00:00:00Z", "budget_duration": "7d"}
            }));
        });
        server.mock(|when, then| {
            when.path("/spend/logs").query_param("summarize", "true");
            then.status(200)
                .json_body(serde_json::json!([{"startTime": "2026-10-05", "spend": 10.0, "models": {"m": 10.0}}]));
        });
        let c = client(&server);
        let key = c.fetch_key().unwrap();
        assert_eq!(key.period_spend, 10.0);
        assert_eq!(key.max_budget, Some(100.0));
        assert!(key.whole_proxy);
        assert_eq!(
            key.period_start.as_deref(),
            Some("2026-10-05T00:00:00+00:00")
        );
        let models = c.fetch_models(key.period_start.as_deref()).unwrap();
        assert_eq!(models.len(), 1);
        assert_eq!(models[0].model, "m");
        assert_eq!(models[0].spend, 10.0);
    }

    #[test]
    fn key_failure_keeps_previous_values() {
        let server = MockServer::start();
        server.mock(|when, then| {
            when.path("/key/info");
            then.status(500);
        });
        let c = client(&server);
        let previous = Stats {
            total_spend: 3.0,
            updated_at: Some("09:00:00".into()),
            ..Default::default()
        };
        let stats = c.fetch_stats(&previous);
        assert_eq!(stats.total_spend, 3.0);
        assert_eq!(stats.updated_at.as_deref(), Some("09:00:00"));
        assert!(stats.error.as_deref().unwrap().contains("500"));
    }

    #[test]
    fn scoped_requests_hash_the_key_instead_of_sending_it() {
        let server = MockServer::start();
        let key_mock = server.mock(|when, then| {
            when.path("/key/info");
            then.status(200).json_body(serde_json::json!({
                "info": {"spend": 1.0, "user_id": "u1"}
            }));
        });
        // Même règle que l'app Tauri : la clé n'est jamais envoyée en clair,
        // seul son hash SHA-256 hexadécimal part en paramètre `api_key`.
        let expected_hash = format!("{:x}", Sha256::digest(b"test-key"));
        let logs_mock = server.mock(|when, then| {
            when.path("/spend/logs")
                .query_param("api_key", expected_hash);
            then.status(200).json_body(serde_json::json!([]));
        });
        let c = client(&server);
        c.fetch_key().unwrap();
        assert_eq!(key_mock.hits(), 1);
        let _ = c.fetch_models(None).unwrap();
        assert_eq!(logs_mock.hits(), 1);
    }

    #[test]
    fn day_usage_aggregates_a_given_day_like_today() {
        let server = MockServer::start();
        server.mock(|when, then| {
            when.path("/spend/logs").query_param("summarize", "false");
            then.status(200).json_body(serde_json::json!([
                {"model": "openai/gpt-6-sol", "spend": 1.5, "prompt_tokens": 100, "completion_tokens": 50, "total_tokens": 150, "startTime": "2026-12-10T10:00:00Z", "status": "success"},
                {"model": "openai/gpt-6-sol", "spend": 0.5, "prompt_tokens": 10, "completion_tokens": 5, "total_tokens": 15, "startTime": "2026-12-10T11:00:00Z", "status": "success"},
                {"model": "anthropic/claude-x", "spend": 2.0, "prompt_tokens": 200, "completion_tokens": 0, "total_tokens": 200, "startTime": "2026-12-10T12:00:00Z", "status": "success"}
            ]));
        });
        let c = client(&server);
        let usage = c.fetch_day_usage("2026-12-10").unwrap();
        assert_eq!(usage.len(), 2);
        // Tri par tokens décroissants (`aggregate_today`).
        assert_eq!(usage[0].model, "claude-x");
        assert_eq!(usage[0].total_tokens, 200);
        assert_eq!(usage[0].spend, 2.0);
        assert_eq!(usage[1].model, "gpt-6-sol");
        assert_eq!(usage[1].requests, 2);
        assert_eq!(usage[1].total_tokens, 165);
        assert_eq!(usage[1].spend, 2.0);
        assert!(c.fetch_day_usage("pas-une-date").is_err());
    }
}
