//! Mise en forme de l'onglet Activité, portée de `ui/src/details.rs`
//! (`ActivityTab`, `PromptCacheCard`).
//!
//! Logique pure, sans GPUI : formats des coûts et des latences, message
//! et taux du cache de prompts, niveau du taux d'erreur, tri du tableau
//! de cache par modèle. Le rendu (cartes, tableaux, colonnes) est dans
//! `app.rs`.
//!
//! Règles reprises de l'original :
//! - coût : `$x.xx` dès 1 $, `$x.xxx` en dessous (`fmt_cost`) ;
//! - latence : « — » si absente, `x.x s` dès 1 000 ms, `x ms` sinon
//!   (`fmt_ms`) ;
//! - taux d'erreur : rouge dès 10 %, orange dès 3 % (`.crit` / `.warn`
//!   dans `ui/style.css`) ;
//! - cache de prompts : message selon l'éligibilité, taux sur les
//!   requêtes renseignées, tableau trié par tokens réutilisés
//!   décroissants puis par nom de modèle.

use shared::{ModelActivity, PromptCacheUsage};

/// Couleur du taux d'erreur (`.crit` / `.warn` dans `ui/style.css`).
pub const ERROR_CRIT_COLOR: u32 = 0xff6961;
pub const ERROR_WARN_COLOR: u32 = 0xffb340;

/// Coût affiché : deux décimales dès 1 $, trois en dessous.
pub fn fmt_cost(v: f64) -> String {
    if v >= 1.0 {
        format!("${v:.2}")
    } else {
        format!("${v:.3}")
    }
}

/// Latence affichée : « — » si absente, secondes dès 1 000 ms.
pub fn fmt_ms(ms: Option<f64>) -> String {
    match ms {
        None => "—".into(),
        Some(v) if v >= 1000.0 => format!("{:.1} s", v / 1000.0),
        Some(v) => format!("{v:.0} ms"),
    }
}

/// Taux d'erreur en % (0 si aucune requête).
pub fn error_pct(errors: u64, requests: u64) -> f64 {
    if requests > 0 {
        errors as f64 / requests as f64 * 100.0
    } else {
        0.0
    }
}

/// Couleur du taux d'erreur : rouge dès 10 %, orange dès 3 %, sinon
/// aucune (couleur de texte par défaut).
pub fn error_color(pct: f64) -> Option<u32> {
    if pct >= 10.0 {
        Some(ERROR_CRIT_COLOR)
    } else if pct >= 3.0 {
        Some(ERROR_WARN_COLOR)
    } else {
        None
    }
}

/// Taux de cache des réponses LiteLLM : « x % » ou « Indisponible ».
pub fn cache_rate_label(rate: Option<f64>) -> String {
    rate.map(|c| format!("{:.0} %", c * 100.0))
        .unwrap_or_else(|| "Indisponible".into())
}

/// Part des tokens d'entrée réutilisés : « x.x % » ou « — ».
pub fn prompt_cache_rate(usage: &PromptCacheUsage) -> String {
    usage
        .rate()
        .map(|rate| format!("{:.1} %", rate * 100.0))
        .unwrap_or_else(|| "—".into())
}

/// Message du cache de prompts selon l'éligibilité et les données.
pub fn prompt_cache_message(usage: &PromptCacheUsage) -> &'static str {
    if usage.eligible_requests == 0 {
        "Aucune requête éligible aujourd’hui"
    } else if usage.reported_requests == 0 {
        "Données de cache de prompts indisponibles"
    } else {
        "Sur les requêtes renseignées"
    }
}

/// Modèles du tableau de cache de prompts : seuls les modèles avec au
/// moins une requête éligible, triés par tokens réutilisés décroissants
/// puis par nom.
pub fn sorted_prompt_cache_models(models: &[ModelActivity]) -> Vec<&ModelActivity> {
    let mut models: Vec<&ModelActivity> = models
        .iter()
        .filter(|m| m.prompt_cache.eligible_requests > 0)
        .collect();
    models.sort_by(|a, b| {
        b.prompt_cache
            .cached_tokens
            .cmp(&a.prompt_cache.cached_tokens)
            .then(a.model.cmp(&b.model))
    });
    models
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn costs_use_three_decimals_below_one_dollar() {
        assert_eq!(fmt_cost(10.71), "$10.71");
        assert_eq!(fmt_cost(1.0), "$1.00");
        assert_eq!(fmt_cost(0.05), "$0.050");
        assert_eq!(fmt_cost(0.0), "$0.000");
    }

    #[test]
    fn latencies_use_seconds_above_one_second_and_dash_when_missing() {
        assert_eq!(fmt_ms(None), "—");
        assert_eq!(fmt_ms(Some(250.0)), "250 ms");
        assert_eq!(fmt_ms(Some(1000.0)), "1.0 s");
        assert_eq!(fmt_ms(Some(2340.0)), "2.3 s");
    }

    #[test]
    fn error_rate_is_zero_without_requests_and_coloured_by_threshold() {
        assert_eq!(error_pct(0, 0), 0.0);
        assert_eq!(error_pct(1, 100), 1.0);
        assert_eq!(error_color(1.0), None);
        assert_eq!(error_color(2.9), None);
        assert_eq!(error_color(3.0), Some(ERROR_WARN_COLOR));
        assert_eq!(error_color(9.9), Some(ERROR_WARN_COLOR));
        assert_eq!(error_color(10.0), Some(ERROR_CRIT_COLOR));
    }

    #[test]
    fn response_cache_rate_is_unavailable_when_missing() {
        assert_eq!(cache_rate_label(None), "Indisponible");
        assert_eq!(cache_rate_label(Some(0.42)), "42 %");
    }

    #[test]
    fn prompt_cache_labels_distinguish_missing_data_from_zero_usage() {
        let mut usage = PromptCacheUsage::default();
        assert_eq!(
            prompt_cache_message(&usage),
            "Aucune requête éligible aujourd’hui"
        );
        usage.eligible_requests = 2;
        assert_eq!(
            prompt_cache_message(&usage),
            "Données de cache de prompts indisponibles"
        );
        assert_eq!(prompt_cache_rate(&usage), "—");
        usage.reported_requests = 1;
        assert_eq!(prompt_cache_message(&usage), "Sur les requêtes renseignées");
        assert_eq!(prompt_cache_rate(&usage), "—");
        usage.input_tokens = 100;
        assert_eq!(prompt_cache_rate(&usage), "0.0 %");
        usage.cached_tokens = 75;
        assert_eq!(prompt_cache_rate(&usage), "75.0 %");
    }

    fn model(name: &str, cached: u64, eligible: u64) -> ModelActivity {
        ModelActivity {
            model: name.into(),
            prompt_cache: PromptCacheUsage {
                cached_tokens: cached,
                eligible_requests: eligible,
                ..Default::default()
            },
            ..Default::default()
        }
    }

    #[test]
    fn prompt_cache_table_keeps_only_eligible_models_sorted_by_cached_tokens() {
        let models = vec![
            model("b", 10, 2),
            model("a", 10, 1),
            model("c", 50, 1),
            model("d", 99, 0),
        ];
        let sorted = sorted_prompt_cache_models(&models);
        let names: Vec<&str> = sorted.iter().map(|m| m.model.as_str()).collect();
        assert_eq!(names, vec!["c", "a", "b"]);
    }
}
