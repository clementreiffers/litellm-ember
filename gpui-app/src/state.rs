//! État partagé de l'application GPUI.
//!
//! La fenêtre GPUI ne peut pas être masquée/affichée par API publique dans
//! le GPUI épinglé par gpui-kit 0.12 (pas de `hide`/`show`/`set_bounds` sur
//! `Window`) : la bascule du panneau se fait donc en fermant puis en
//! rouvrant la fenêtre. L'état doit donc survivre à la fenêtre : il vit ici,
//! hors de la vue, et chaque nouvelle fenêtre le relit.

use std::sync::{Arc, Mutex};
use std::time::Instant;

use shared::{Activity, HistoryDay, ModelUsage, Stats, WeekDetails};

use crate::{litellm::Client, settings::SettingsStore};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Usage,
    History,
    Activity,
    Settings,
}

/// Erreur affichée quand aucun client LiteLLM n'est configuré (endpoint
/// vide, ou création du client impossible) : elle fait afficher `⚠︎ LiteLLM`
/// dans la barre des menus au lieu d'un `$0.00` ambigu — même message que
/// `EmberView::refresh_now()` quand on clique Rafraîchir sans client.
pub const UNCONFIGURED_ERROR: &str =
    "Renseignez l’endpoint LiteLLM et la clé API dans les paramètres.";

pub struct SharedState {
    pub store: Arc<SettingsStore>,
    pub client: Mutex<Option<Arc<Client>>>,
    pub stats: Mutex<Stats>,
    pub refreshing: Mutex<bool>,
    pub tab: Mutex<Tab>,
    /// Jour sélectionné dans le calendrier d'historique (YYYY-MM-DD).
    /// `None` = le jour le plus récent (aujourd'hui) est détaillé.
    pub selected_day: Mutex<Option<String>>,
    pub week: Mutex<Option<WeekDetails>>,
    pub week_error: Mutex<Option<String>>,
    pub history: Mutex<Option<Vec<HistoryDay>>>,
    pub history_error: Mutex<Option<String>>,
    pub activity: Mutex<Option<Activity>>,
    pub activity_error: Mutex<Option<String>>,
    /// Détail du jour sélectionné dans l'Historique : (date, usage par
    /// modèle). `None` = pas encore chargé pour le jour sélectionné.
    /// Pour aujourd'hui, il est rempli depuis les stats (pas de requête
    /// réseau) ; pour un jour passé, via `fetch_day_usage`.
    pub day_usage: Mutex<Option<(String, Vec<ModelUsage>)>>,
    /// (date, message) de l'erreur du dernier chargement du détail.
    pub day_usage_error: Mutex<Option<(String, String)>>,
    /// Date dont le détail est en cours de chargement, s'il y en a une.
    pub day_usage_loading: Mutex<Option<String>>,
    pub settings_msg: Mutex<Option<String>>,
    pub last_poll: Mutex<Instant>,
    /// Dernier facteur d'échelle observé (pour convertir le rectangle du
    /// tray, en pixels physiques, vers les points GPUI).
    pub last_scale: Mutex<f32>,
}

impl SharedState {
    pub fn new(store: Arc<SettingsStore>) -> Arc<Self> {
        let client = make_client(&store);
        let state = Arc::new(Self {
            store,
            client: Mutex::new(client),
            stats: Mutex::new(Stats::default()),
            refreshing: Mutex::new(false),
            tab: Mutex::new(Tab::Usage),
            selected_day: Mutex::new(None),
            week: Mutex::new(None),
            week_error: Mutex::new(None),
            history: Mutex::new(None),
            history_error: Mutex::new(None),
            activity: Mutex::new(None),
            activity_error: Mutex::new(None),
            day_usage: Mutex::new(None),
            day_usage_error: Mutex::new(None),
            day_usage_loading: Mutex::new(None),
            settings_msg: Mutex::new(None),
            last_poll: Mutex::new(Instant::now() - std::time::Duration::from_secs(3600)),
            last_scale: Mutex::new(1.0),
        });
        // Sans client, aucun rafraîchissement ne partira jamais : signaler
        // l'absence de configuration dès le démarrage, sinon le titre reste
        // indéfiniment à `$0.00` sans ⚠︎ et on ne peut pas savoir si l'app
        // fonctionne.
        state.mark_unconfigured();
        state
    }

    /// Si aucun client n'est configuré, met l'erreur explicite dans les
    /// stats (titre `⚠︎ LiteLLM`, bandeau rouge dans le panneau). Ne fait
    /// rien quand un client existe : un succès de fetch efface l'erreur.
    pub fn mark_unconfigured(&self) {
        if self.client.lock().expect("client empoisonné").is_none() {
            *self.stats.lock().expect("stats empoisonnées") = {
                let mut stats = self.stats_snapshot();
                stats.error = Some(UNCONFIGURED_ERROR.to_string());
                stats
            };
        }
    }

    pub fn refresh_secs(&self) -> u64 {
        self.store.get().refresh_secs.clamp(5, 3600).into()
    }

    pub fn set_client_from_settings(&self) {
        *self.client.lock().expect("client empoisonné") = make_client(&self.store);
    }

    pub fn reset_tab_data(&self) {
        *self.week.lock().expect("semaine empoisonnée") = None;
        *self.history.lock().expect("historique empoisonné") = None;
        *self.activity.lock().expect("activité empoisonnée") = None;
        *self.day_usage.lock().expect("détail empoisonné") = None;
        *self.day_usage_error.lock().expect("erreur empoisonnée") = None;
        *self
            .day_usage_loading
            .lock()
            .expect("chargement empoisonné") = None;
    }

    pub fn stats_snapshot(&self) -> Stats {
        self.stats.lock().expect("stats empoisonnées").clone()
    }
}

pub fn make_client(store: &SettingsStore) -> Option<Arc<Client>> {
    let settings = store.get();
    if settings.base_url.is_empty() {
        return None;
    }
    let key = store.api_key().unwrap_or_default();
    Client::new(&settings.base_url, key).ok().map(Arc::new)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tray_title::title_for;

    #[test]
    fn unconfigured_at_startup_shows_a_warning_instead_of_zero_dollars() {
        // Aucun endpoint dans les paramètres : pas de client, donc le titre
        // doit afficher ⚠︎ dès le démarrage, pas `$0.00`.
        let shared = SharedState::new(Arc::new(SettingsStore::load(None)));
        assert!(shared.client.lock().expect("client").is_none());
        assert_eq!(
            shared.stats_snapshot().error.as_deref(),
            Some(UNCONFIGURED_ERROR)
        );
        assert_eq!(title_for(&shared.stats_snapshot()), "⚠︎ LiteLLM");
    }

    #[test]
    fn mark_unconfigured_leaves_a_configured_client_alone() {
        let dir = std::env::temp_dir().join(format!("ember-gpui-state-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let store = SettingsStore::load(Some(dir.join("settings.json")));
        store
            .save(shared::SettingsInput {
                base_url: "https://llm.example.com".into(),
                refresh_secs: 30,
                notifications_enabled: true,
                notify_info_percent: 50,
                notify_critical_percent: 75,
                ..Default::default()
            })
            .unwrap();
        let shared = SharedState::new(Arc::new(store));
        assert!(shared.client.lock().expect("client").is_some());
        assert_eq!(shared.stats_snapshot().error, None);
        shared.mark_unconfigured();
        assert_eq!(shared.stats_snapshot().error, None);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
