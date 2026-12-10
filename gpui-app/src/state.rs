//! État partagé de l'application GPUI.
//!
//! La fenêtre GPUI ne peut pas être masquée/affichée par API publique dans
//! le GPUI épinglé par gpui-kit 0.12 (pas de `hide`/`show`/`set_bounds` sur
//! `Window`) : la bascule du panneau se fait donc en fermant puis en
//! rouvrant la fenêtre. L'état doit donc survivre à la fenêtre : il vit ici,
//! hors de la vue, et chaque nouvelle fenêtre le relit.

use std::sync::{Arc, Mutex};
use std::time::Instant;

use shared::{Activity, HistoryDay, Stats, WeekDetails};

use crate::{litellm::Client, settings::SettingsStore};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Usage,
    History,
    Activity,
    Settings,
}

pub struct SharedState {
    pub store: Arc<SettingsStore>,
    pub client: Mutex<Option<Arc<Client>>>,
    pub stats: Mutex<Stats>,
    pub refreshing: Mutex<bool>,
    pub tab: Mutex<Tab>,
    pub week: Mutex<Option<WeekDetails>>,
    pub week_error: Mutex<Option<String>>,
    pub history: Mutex<Option<Vec<HistoryDay>>>,
    pub history_error: Mutex<Option<String>>,
    pub activity: Mutex<Option<Activity>>,
    pub activity_error: Mutex<Option<String>>,
    pub settings_msg: Mutex<Option<String>>,
    pub last_poll: Mutex<Instant>,
    /// Dernier facteur d'échelle observé (pour convertir le rectangle du
    /// tray, en pixels physiques, vers les points GPUI).
    pub last_scale: Mutex<f32>,
}

impl SharedState {
    pub fn new(store: Arc<SettingsStore>) -> Arc<Self> {
        let client = make_client(&store);
        Arc::new(Self {
            store,
            client: Mutex::new(client),
            stats: Mutex::new(Stats::default()),
            refreshing: Mutex::new(false),
            tab: Mutex::new(Tab::Usage),
            week: Mutex::new(None),
            week_error: Mutex::new(None),
            history: Mutex::new(None),
            history_error: Mutex::new(None),
            activity: Mutex::new(None),
            activity_error: Mutex::new(None),
            settings_msg: Mutex::new(None),
            last_poll: Mutex::new(Instant::now() - std::time::Duration::from_secs(3600)),
            last_scale: Mutex::new(1.0),
        })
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
