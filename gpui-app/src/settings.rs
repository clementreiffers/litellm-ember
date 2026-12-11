//! Paramètres persistants, portés de `src-tauri/src/settings.rs`.
//!
//! Même format JSON que l'app Tauri (`settings.json`) : les deux apps
//! partagent le même répertoire de données sur macOS
//! (`~/Library/Application Support/io.github.clementreiffers.ember/`), donc
//! les paramètres survivent au changement d'interface.
//!
//! La clé API n'est jamais écrite dans ce fichier : sur macOS elle vit dans
//! le Trousseau (`io.github.clementreiffers.ember` / `litellm-api-key`),
//! exactement comme dans l'app Tauri. Sur Linux, il n'y a pas de Trousseau :
//! la clé est gardée en mémoire seulement, pour la session en cours, et
//! n'est jamais persistée sur disque en clair.

use serde::{Deserialize, Serialize};
use shared::{KeySource, SettingsInput, SettingsView};
use std::{
    io::Write,
    path::{Path, PathBuf},
    sync::Mutex,
};

pub const DEFAULT_REFRESH_SECS: u32 = 30;
pub const MIN_REFRESH_SECS: u32 = 5;
pub const MAX_REFRESH_SECS: u32 = 3600;
#[cfg(target_os = "macos")]
const KEYCHAIN_SERVICE: &str = "io.github.clementreiffers.ember";
#[cfg(target_os = "macos")]
const KEYCHAIN_ACCOUNT: &str = "litellm-api-key";

/// Répertoire de données de l'application (partagé avec l'app Tauri sur macOS).
pub fn data_dir() -> Option<PathBuf> {
    let home = std::env::var_os("HOME").map(PathBuf::from)?;
    #[cfg(target_os = "macos")]
    {
        Some(
            home.join("Library")
                .join("Application Support")
                .join(KEYCHAIN_SERVICE),
        )
    }
    #[cfg(not(target_os = "macos"))]
    {
        Some(home.join(".config").join("ember-gpui"))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub harnesses: shared::HarnessSettings,
    #[serde(flatten)]
    pub spend_increase: shared::SpendIncreaseSettings,
    pub base_url: String,
    pub refresh_secs: u32,
    pub notifications_enabled: bool,
    pub notify_info_percent: u32,
    pub notify_critical_percent: u32,
    /// Identité opaque du cache ; ne contient aucune information sur la clé.
    pub source_id: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            harnesses: Default::default(),
            spend_increase: Default::default(),
            base_url: String::new(),
            refresh_secs: DEFAULT_REFRESH_SECS,
            notifications_enabled: true,
            notify_info_percent: 50,
            notify_critical_percent: 75,
            source_id: String::new(),
        }
    }
}

pub trait KeyStorage: Send + Sync {
    fn get(&self) -> Result<Option<String>, String>;
    fn set(&self, key: &str) -> Result<(), String>;
    fn delete(&self) -> Result<(), String>;
}

#[cfg(target_os = "macos")]
struct Keychain;
#[cfg(target_os = "macos")]
impl Keychain {
    fn entry() -> Result<keyring::Entry, String> {
        keyring::Entry::new(KEYCHAIN_SERVICE, KEYCHAIN_ACCOUNT)
            .map_err(|e| format!("Trousseau indisponible: {e}"))
    }
}
#[cfg(target_os = "macos")]
impl KeyStorage for Keychain {
    fn get(&self) -> Result<Option<String>, String> {
        match Self::entry()?.get_password() {
            Ok(key) => Ok(Some(key)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(format!("Lecture du Trousseau impossible: {e}")),
        }
    }
    fn set(&self, key: &str) -> Result<(), String> {
        Self::entry()?
            .set_password(key)
            .map_err(|e| format!("Écriture dans le Trousseau impossible: {e}"))
    }
    fn delete(&self) -> Result<(), String> {
        match Self::entry()?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(format!("Suppression dans le Trousseau impossible: {e}")),
        }
    }
}

/// Hors macOS : mémoire seulement, jamais persistée (voir l'en-tête du module).
#[cfg(not(target_os = "macos"))]
struct MemoryKey {
    key: Mutex<Option<String>>,
}
#[cfg(not(target_os = "macos"))]
impl KeyStorage for MemoryKey {
    fn get(&self) -> Result<Option<String>, String> {
        Ok(self.key.lock().expect("état de clé empoisonné").clone())
    }
    fn set(&self, key: &str) -> Result<(), String> {
        *self.key.lock().expect("état de clé empoisonné") = Some(key.to_owned());
        Ok(())
    }
    fn delete(&self) -> Result<(), String> {
        *self.key.lock().expect("état de clé empoisonné") = None;
        Ok(())
    }
}

fn key_storage() -> Box<dyn KeyStorage> {
    #[cfg(target_os = "macos")]
    {
        Box::new(Keychain)
    }
    #[cfg(not(target_os = "macos"))]
    {
        Box::new(MemoryKey {
            key: Mutex::new(None),
        })
    }
}

/// Écriture atomique (fichier temporaire puis renommage), comme `persistence::write`.
fn write_atomic(path: &Path, value: &impl Serialize) -> Result<(), String> {
    let temporary = path.with_extension(format!("{}.tmp", uuid::Uuid::new_v4()));
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(&temporary).map_err(|e| e.to_string())?;
    file.write_all(&serde_json::to_vec_pretty(value).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    file.sync_all().map_err(|e| e.to_string())?;
    drop(file);
    match std::fs::rename(&temporary, path) {
        Ok(()) => Ok(()),
        Err(e) => {
            let _ = std::fs::remove_file(&temporary);
            Err(e.to_string())
        }
    }
}

/// Même validation métier que le formulaire Tauri (`ui/src/settings.rs`,
/// `parse_increase_settings`) : pourcentages entiers, montants, puis
/// `validate()` du backend partagé.
pub fn parse_increase_settings(
    enabled: bool,
    percent: &str,
    min_usd: &str,
) -> Result<shared::SpendIncreaseSettings, &'static str> {
    let settings = shared::SpendIncreaseSettings {
        enabled,
        percent: percent
            .trim()
            .parse()
            .map_err(|_| "La hausse doit être un pourcentage entier")?,
        min_usd: min_usd
            .trim()
            .parse()
            .map_err(|_| "Le surcoût minimum doit être un montant en dollars")?,
    };
    settings.validate()?;
    Ok(settings)
}

pub fn validate_url(value: &str) -> Result<String, String> {
    let value = value.trim().trim_end_matches('/');
    if value.is_empty() {
        return Err("Renseignez l’endpoint LiteLLM dans les paramètres.".into());
    }
    let url = reqwest::Url::parse(value).map_err(|_| "Endpoint LiteLLM invalide")?;
    if !matches!(url.scheme(), "http" | "https")
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err("L'endpoint doit être une URL http:// ou https:// sans identifiants, paramètres ni fragment".into());
    }
    Ok(url.as_str().trim_end_matches('/').to_owned())
}

fn validate(input: &SettingsInput) -> Result<String, String> {
    let url = validate_url(&input.base_url)?;
    input.spend_increase.validate()?;
    if !(MIN_REFRESH_SECS..=MAX_REFRESH_SECS).contains(&input.refresh_secs) {
        return Err(format!(
            "La fréquence doit être entre {MIN_REFRESH_SECS} et {MAX_REFRESH_SECS} secondes"
        ));
    }
    if !(1..=99).contains(&input.notify_info_percent)
        || !(2..=100).contains(&input.notify_critical_percent)
        || input.notify_info_percent >= input.notify_critical_percent
    {
        return Err("Les seuils doivent être entre 1 et 100 %, avec information < critique".into());
    }
    Ok(url)
}

pub struct SettingsStore {
    path: Option<PathBuf>,
    settings: Mutex<Settings>,
    key: Mutex<Option<(String, KeySource)>>,
    storage: Box<dyn KeyStorage>,
    fault: Mutex<Option<String>>,
}

impl SettingsStore {
    pub fn load(path: Option<PathBuf>) -> Self {
        if let Some(p) = &path {
            if let Some(parent) = p.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
        }
        let loaded = path
            .as_ref()
            .map(|p| match std::fs::read(p) {
                Ok(bytes) => serde_json::from_slice::<Settings>(&bytes)
                    .map_err(|_| "Fichier de paramètres invalide".to_string()),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Settings::default()),
                Err(e) => Err(format!("Lecture des paramètres impossible: {e}")),
            })
            .unwrap_or_else(|| Ok(Settings::default()));
        let mut fault = loaded.as_ref().err().cloned();
        let mut settings = loaded.unwrap_or_default();
        if !settings.base_url.is_empty() {
            let input = SettingsInput {
                spend_increase: settings.spend_increase,
                base_url: settings.base_url.clone(),
                refresh_secs: settings.refresh_secs,
                notifications_enabled: settings.notifications_enabled,
                notify_info_percent: settings.notify_info_percent,
                notify_critical_percent: settings.notify_critical_percent,
                ..Default::default()
            };
            if let Err(e) = validate(&input) {
                fault = Some(e);
            }
        }
        if fault.is_none() && !settings.base_url.is_empty() && settings.source_id.is_empty() {
            settings.source_id = uuid::Uuid::new_v4().to_string();
            if let Some(path) = &path {
                if let Err(e) = write_atomic(path, &settings) {
                    fault = Some(e);
                }
            }
        }
        let storage = key_storage();
        let key = match storage.get() {
            Ok(k) => k
                .filter(|k| !k.is_empty())
                .map(|k| (k, KeySource::Keychain)),
            Err(e) => {
                fault = Some(e);
                None
            }
        };
        Self {
            path,
            settings: Mutex::new(settings),
            key: Mutex::new(key),
            storage,
            fault: Mutex::new(fault),
        }
    }

    pub fn get(&self) -> Settings {
        self.settings
            .lock()
            .expect("état des paramètres empoisonné")
            .clone()
    }

    pub fn fault(&self) -> Option<String> {
        self.fault.lock().expect("état d'erreur empoisonné").clone()
    }

    pub fn api_key(&self) -> Option<String> {
        self.key
            .lock()
            .expect("état de clé empoisonné")
            .as_ref()
            .map(|(k, _)| k.clone())
    }

    pub fn view(&self) -> SettingsView {
        let s = self.get();
        SettingsView {
            spend_increase: s.spend_increase,
            base_url: s.base_url,
            refresh_secs: s.refresh_secs,
            notifications_enabled: s.notifications_enabled,
            notify_info_percent: s.notify_info_percent,
            notify_critical_percent: s.notify_critical_percent,
            key_source: if self.key.lock().expect("état de clé empoisonné").is_some() {
                KeySource::Keychain
            } else {
                KeySource::Missing
            },
        }
    }

    /// Enregistre les paramètres ; renvoie `true` si la source de données a changé.
    pub fn save(&self, input: SettingsInput) -> Result<bool, String> {
        let base_url = validate(&input)?;
        let previous = self.get();
        let old_key = self.storage.get()?;
        let next_key = if input.clear_key {
            None
        } else {
            input
                .api_key
                .as_deref()
                .map(str::trim)
                .filter(|k| !k.is_empty())
                .map(str::to_owned)
                .or_else(|| old_key.clone())
        };
        let changed =
            previous.base_url != base_url || old_key != next_key || previous.source_id.is_empty();
        let new = Settings {
            harnesses: previous.harnesses.clone(),
            spend_increase: input.spend_increase,
            base_url,
            refresh_secs: input.refresh_secs,
            notifications_enabled: input.notifications_enabled,
            notify_info_percent: input.notify_info_percent,
            notify_critical_percent: input.notify_critical_percent,
            source_id: if changed {
                uuid::Uuid::new_v4().to_string()
            } else {
                previous.source_id
            },
        };
        if old_key != next_key {
            match &next_key {
                Some(k) => self.storage.set(k)?,
                None => self.storage.delete()?,
            }
        }
        if let Some(path) = &self.path {
            if let Err(error) = write_atomic(path, &new) {
                // Remet la clé précédente en cas d'échec de l'écriture JSON.
                match old_key.as_deref() {
                    Some(k) => {
                        let _ = self.storage.set(k);
                    }
                    None => {
                        let _ = self.storage.delete();
                    }
                }
                return Err(error);
            }
        }
        *self
            .settings
            .lock()
            .map_err(|_| "Paramètres indisponibles")? = new;
        *self.key.lock().map_err(|_| "État indisponible")? =
            next_key.map(|k| (k, KeySource::Keychain));
        *self.fault.lock().map_err(|_| "État indisponible")? = None;
        Ok(changed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store_in(dir: &std::path::Path) -> SettingsStore {
        SettingsStore::load(Some(dir.join("settings.json")))
    }

    fn input(url: &str, secs: u32) -> SettingsInput {
        SettingsInput {
            base_url: url.into(),
            refresh_secs: secs,
            notifications_enabled: true,
            notify_info_percent: 50,
            notify_critical_percent: 75,
            ..Default::default()
        }
    }

    #[test]
    fn defaults_match_the_tauri_app() {
        let settings = Settings::default();
        assert_eq!(settings.refresh_secs, 30);
        assert!(settings.notifications_enabled);
        assert_eq!(settings.notify_info_percent, 50);
        assert_eq!(settings.notify_critical_percent, 75);
        assert!(settings.base_url.is_empty());
    }

    #[test]
    fn validate_url_rejects_credentials_query_and_fragment() {
        assert!(validate_url("https://llm.example.com").is_ok());
        assert_eq!(
            validate_url("https://llm.example.com/"),
            Ok("https://llm.example.com".into())
        );
        assert!(validate_url("").is_err());
        assert!(validate_url("https://user:pass@host").is_err());
        assert!(validate_url("https://host?x=1").is_err());
        assert!(validate_url("https://host#frag").is_err());
        assert!(validate_url("ftp://host").is_err());
    }

    #[test]
    fn save_roundtrips_and_assigns_a_source_id() {
        let dir =
            std::env::temp_dir().join(format!("ember-gpui-settings-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let store = store_in(&dir);
        let mut saved = input("https://llm.example.com", 30);
        saved.api_key = Some("secret".into());
        assert!(store.save(saved).unwrap());
        assert_eq!(store.get().base_url, "https://llm.example.com");
        assert_eq!(store.api_key().as_deref(), Some("secret"));
        assert!(!store.get().source_id.is_empty());
        // Relecture : la clé reste accessible et l'URL est conservée.
        let reloaded = store_in(&dir);
        assert_eq!(reloaded.get().base_url, "https://llm.example.com");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn increase_form_parses_and_validates_values_before_saving() {
        assert_eq!(
            parse_increase_settings(true, " 50 ", "3.00").unwrap(),
            shared::SpendIncreaseSettings::default()
        );
        for (percent, minimum) in [
            ("", "3"),
            ("1.5", "3"),
            ("0", "3"),
            ("50", "NaN"),
            ("50", "0"),
            ("50", "abc"),
        ] {
            assert!(parse_increase_settings(true, percent, minimum).is_err());
        }
        assert!(!parse_increase_settings(false, "50", "3").unwrap().enabled);
    }

    #[test]
    fn save_rejects_bad_intervals_and_thresholds() {
        let dir =
            std::env::temp_dir().join(format!("ember-gpui-settings-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let store = store_in(&dir);
        assert!(store.save(input("https://x", 0)).is_err());
        assert!(store.save(input("https://x", 3601)).is_err());
        let mut bad = input("https://x", 30);
        bad.notify_info_percent = 75;
        bad.notify_critical_percent = 75;
        assert!(store.save(bad).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
