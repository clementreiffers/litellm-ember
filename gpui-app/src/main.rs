//! Ember en GPUI / gpui-kit : point d'entrée et boucle menubar.
//!
//! Le GPUI épinglé par gpui-kit 0.12 n'expose pas `hide` / `show` /
//! `set_bounds` sur `Window` : la bascule du panneau se fait donc en
//! fermant puis en rouvrant la fenêtre (l'état survit dans `SharedState`).
//! Sur macOS, le mode de fermeture par défaut est `Explicit` : l'app reste
//! en vie sans fenêtre, pilotée par le tray. Sur Linux, on force aussi
//! `QuitMode::Explicit`.
//!
//! Sur Linux, le tray système est désactivé et le panneau s'ouvre comme
//! une fenêtre normale — voir `docs/gpui-interface.md`.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use gpui_kit::*;
use shared::Stats;

use ember_gpui::app::EmberView;
use ember_gpui::panel::{self, PanelState};
use ember_gpui::settings::SettingsStore;
use ember_gpui::state::SharedState;
use ember_gpui::tray::{Tray, TrayAction, TrayRect};
use ember_gpui::tray_title::title_for;

const PANEL_WIDTH: f32 = 460.0;
const PANEL_HEIGHT: f32 = 700.0;

struct PanelManager {
    shared: Arc<SharedState>,
    /// Icône système, si sa création a réussi. `None` quand le tray est
    /// indisponible (création ratée) : le cycle menubar tourne quand même,
    /// sans icône ni bascule par clic — voir `main()`.
    tray: Option<Arc<Tray>>,
    /// Fenêtre du panneau si elle est ouverte.
    window: Mutex<Option<AnyWindowHandle>>,
    view: Mutex<Option<Entity<EmberView>>>,
    panel: Mutex<PanelState>,
    shown_at: Mutex<Option<Instant>>,
}

fn panel_options(bounds: Bounds<Pixels>) -> WindowOptions {
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: None,
        focus: true,
        show: true,
        kind: WindowKind::PopUp,
        is_movable: false,
        is_resizable: false,
        window_background: WindowBackgroundAppearance::Transparent,
        ..Default::default()
    }
}

impl PanelManager {
    fn open_panel(&self, cx: &mut App, bounds: Bounds<Pixels>) {
        if self.window.lock().expect("fenêtre empoisonnée").is_some() {
            return;
        }
        let shared = self.shared.clone();
        let view_cell: Arc<Mutex<Option<Entity<EmberView>>>> = Arc::new(Mutex::new(None));
        let view_cell_clone = view_cell.clone();
        match gpui_kit::open_window(panel_options(bounds), cx, move |window, cx| {
            let view = cx.new(|cx| EmberView::new(window, cx, shared));
            *view_cell_clone.lock().expect("vue empoisonnée") = Some(view.clone());
            view
        }) {
            Ok((handle, _)) => {
                eprintln!(
                    "Ember [panneau] : ouvert (x={:.0} y={:.0} larg={:.0} haut={:.0})",
                    bounds.origin.x.as_f32(),
                    bounds.origin.y.as_f32(),
                    bounds.size.width.as_f32(),
                    bounds.size.height.as_f32(),
                );
                *self.window.lock().expect("fenêtre empoisonnée") = Some(handle);
                *self.view.lock().expect("vue empoisonnée") =
                    view_cell.lock().expect("vue empoisonnée").clone();
                *self.shown_at.lock().expect("shown_at empoisonné") = Some(Instant::now());
            }
            Err(e) => {
                eprintln!("Ember : ouverture du panneau impossible : {e}");
            }
        }
    }

    fn close_panel(&self, cx: &mut App, reason: &str) {
        let Some(handle) = self.window.lock().expect("fenêtre empoisonnée").take() else {
            return;
        };
        eprintln!("Ember [panneau] : fermé ({reason})");
        *self.view.lock().expect("vue empoisonnée") = None;
        self.panel.lock().expect("panel empoisonné").invalidate();
        *self.shown_at.lock().expect("shown_at empoisonné") = None;
        let _ = cx.update_window(handle, |_, window, _| window.remove_window());
    }

    fn is_open(&self) -> bool {
        self.window.lock().expect("fenêtre empoisonnée").is_some()
    }

    /// Place le panneau sous l'icône du tray, sur le bon écran.
    ///
    /// Les bornes d'écran GPUI et le rectangle du tray sont tous deux en
    /// pixels ; le rectangle du tray est en pixels physiques, on le convertit
    /// avec le dernier facteur d'échelle observé (1.0 par défaut).
    fn bounds_under_tray(&self, cx: &mut App, rect: Option<TrayRect>) -> Bounds<Pixels> {
        let displays = cx.displays();
        let scale = *self.shared.last_scale.lock().expect("échelle empoisonnée");
        let center_x = rect.map(|r| (r.x + r.width / 2.0) / scale as f64);
        let display = center_x
            .and_then(|x| {
                displays.iter().find(|d| {
                    let b = d.bounds();
                    let left = b.origin.x.as_f32() as f64;
                    let right = left + b.size.width.as_f32() as f64;
                    x >= left && x < right
                })
            })
            .or_else(|| displays.first());
        let Some(display) = display else {
            return Bounds {
                origin: point(px(0.0), px(0.0)),
                size: size(px(PANEL_WIDTH), px(PANEL_HEIGHT)),
            };
        };
        let visible = display.visible_bounds();
        let area = panel::Rect {
            x: visible.origin.x.as_f32() as f64,
            y: visible.origin.y.as_f32() as f64,
            width: visible.size.width.as_f32() as f64,
            height: visible.size.height.as_f32() as f64,
        };
        let center = center_x.unwrap_or_else(|| area.x + area.width / 2.0);
        let target = panel::placement_top(area, center);
        Bounds {
            origin: point(px(target.x as f32), px(target.y as f32)),
            size: size(px(target.width as f32), px(target.height as f32)),
        }
    }

    /// Un cycle de la boucle menubar : tray, perte de focus, polling.
    fn tick(&self, cx: &mut App) {
        // --- Tray ---
        if let Some(tray) = &self.tray {
            for action in tray.poll() {
                match action {
                    TrayAction::Quit => {
                        eprintln!("Ember [panneau] : action Quitter");
                        cx.quit();
                    }
                    TrayAction::Refresh => {
                        eprintln!("Ember [panneau] : action Rafraîchir");
                        if let Some(view) = self.view.lock().expect("vue empoisonnée").clone() {
                            view.update(cx, |view, cx| view.refresh_now(cx));
                        }
                    }
                    TrayAction::Toggle(rect) => {
                        eprintln!("Ember [panneau] : bascule demandée par clic gauche");
                        if self.is_open() {
                            self.close_panel(cx, "bascule par clic gauche");
                        } else {
                            // Anti-réouverture 300 ms après un masquage par perte de focus.
                            let ignore = self
                                .panel
                                .lock()
                                .expect("panel empoisonné")
                                .blur_hidden
                                .is_some_and(|(_, at)| at.elapsed() < panel::REOPEN_DELAY);
                            if ignore {
                                eprintln!(
                                    "Ember [panneau] : bascule ignorée (anti-réouverture 300 ms)"
                                );
                            }
                            if !ignore {
                                let bounds = self.bounds_under_tray(cx, rect);
                                let anchor = panel::Anchor {
                                    screen: 0,
                                    x: rect.map(|r| r.x + r.width / 2.0).unwrap_or(0.0),
                                };
                                self.panel
                                    .lock()
                                    .expect("panel empoisonné")
                                    .begin_show(anchor, Instant::now());
                                self.open_panel(cx, bounds);
                            }
                        }
                    }
                }
            }
        }

        // --- Perte de focus : masque le panneau après le délai de grâce. ---
        // Signal utilisé : l'état « fenêtre clé » du panneau LUI-MÊME
        // (`Window::is_window_active`, nourri par `windowDidBecomeKey` /
        // `windowDidResignKey` côté macOS). Le panneau devient clé dès
        // l'ouverture (GPUI appelle `makeKeyAndOrderFront:`, la classe
        // `GPUIPanel` accepte `canBecomeKeyWindow`, et le masque
        // `NonactivatingPanel` lui permet de devenir clé sans activer
        // l'app) ; il cesse de l'être quand l'utilisateur clique ailleurs
        // ou passe à une autre app — c'est là qu'on le masque.
        //
        // NE PAS utiliser `cx.active_window()` ici : sur macOS il renvoie
        // la `mainWindow` de l'app filtrée sur la classe `GPUIWindow`
        // (`MacWindow::active_window`, gpui-pre-macos `window.rs`) — un
        // panneau `PopUp` (`GPUIPanel`) n'est jamais la `mainWindow`, donc
        // `active_window()` valait toujours `None` pour lui et le panneau
        // se fermait 600 ms (`GRACE`) après chaque ouverture.
        if self.is_open() {
            let active = {
                let window = self.window.lock().expect("fenêtre empoisonnée");
                window.and_then(|handle| {
                    handle
                        .update(cx, |_, window, _| window.is_window_active())
                        .ok()
                })
            };
            let shown_elapsed = self
                .shown_at
                .lock()
                .expect("shown_at empoisonné")
                .map(|at| at.elapsed());
            if let Some(elapsed) = shown_elapsed {
                if panel::should_close_on_blur(active, elapsed) {
                    eprintln!(
                        "Ember [panneau] : perte de focus détectée (fenêtre clé : {active:?}, ouvert depuis {elapsed:?})"
                    );
                    let mut panel = self.panel.lock().expect("panel empoisonné");
                    panel.invalidate();
                    panel.blur_hidden = Some((0, Instant::now()));
                    drop(panel);
                    self.close_panel(cx, "perte de focus");
                }
            }
        }

        // --- Titre du tray ---
        let stats = self.shared.stats_snapshot();
        if let Some(tray) = &self.tray {
            tray.set_title(&title_for(&stats));
        }

        // --- Poll LiteLLM quand l'intervalle est écoulé. ---
        let due = {
            let last = *self.shared.last_poll.lock().expect("last_poll empoisonné");
            last.elapsed() >= Duration::from_secs(self.shared.refresh_secs())
        };
        if due {
            if let Some(view) = self.view.lock().expect("vue empoisonnée").clone() {
                view.update(cx, |view, cx| view.refresh_now(cx));
            } else if self
                .shared
                .client
                .lock()
                .expect("client empoisonné")
                .is_some()
                && !*self
                    .shared
                    .refreshing
                    .lock()
                    .expect("refreshing empoisonné")
            {
                // Pas de fenêtre ouverte : le cycle tourne quand même pour
                // garder le titre du tray à jour.
                let shared = self.shared.clone();
                let client = self
                    .shared
                    .client
                    .lock()
                    .expect("client empoisonné")
                    .clone()
                    .expect("client vérifié ci-dessus");
                let previous: Stats = shared.stats_snapshot();
                *shared.refreshing.lock().expect("refreshing empoisonné") = true;
                *shared.last_poll.lock().expect("last_poll empoisonné") = Instant::now();
                cx.background_executor()
                    .spawn(async move {
                        let stats = client.fetch_stats(&previous);
                        *shared.stats.lock().expect("stats empoisonnées") = stats;
                        *shared.refreshing.lock().expect("refreshing empoisonné") = false;
                    })
                    .detach();
            } else {
                self.shared.mark_unconfigured();
            }
        }
    }
}

fn main() {
    let data_dir = ember_gpui::settings::data_dir();
    let store = Arc::new(SettingsStore::load(
        data_dir.map(|dir| dir.join("settings.json")),
    ));
    let shared = SharedState::new(store);

    gpui_kit::application().run(move |cx| {
        gpui_kit::init(cx);
        cx.set_quit_mode(QuitMode::Explicit);
        #[cfg(target_os = "macos")]
        cx.set_activation_policy(ActivationPolicy::Accessory);

        // Le tray est créé ICI, après le démarrage de GPUI — jamais avant
        // `run()`. Sur macOS, `Tray::new()` touche à `NSStatusBar`, ce qui
        // force la création du singleton `NSApplication` ordinaire ; GPUI
        // panique ensuite (« platform ivar is missing ») car
        // `[GPUIApplication sharedApplication]` retourne alors l'instance
        // ordinaire, sans l'ivar `platform` que GPUI y écrit au démarrage
        // (gpui-pre-macos `platform.rs`, `MacPlatform::run` puis
        // `mac_platform_ivar`). Créé ici, le tray arrive après
        // `GPUIApplication` et son delegate, donc après l'écriture de
        // l'ivar. Si la création échoue, l'app démarre quand même sans
        // icône plutôt que de planter.
        //
        // Non testable sous Linux (pas de `NSApplication` : le panic ne
        // peut pas s'y reproduire) ; l'ordre est garanti par la place de
        // cet appel dans `main()` et par le commentaire dans `tray.rs`.
        // Un test GPUI (`#[gpui_kit::test]`) du repli sans tray a été
        // tenté : l'expansion de la macro fait déborder la pile de rustc
        // dans ce binaire (limite de récursion 512 puis SIGSEGV dans
        // gpui-pre-macros), il a donc été retiré.
        let tray = match Tray::new() {
            Ok(tray) => Some(Arc::new(tray)),
            Err(e) => {
                eprintln!(
                    "Ember : création du tray impossible ({e}) — l'app démarre sans icône de menubar"
                );
                None
            }
        };
        // Journal de diagnostic (voir `docs/gpui-interface.md`,
        // « Diagnostiquer le clic ») : le pid distingue les instances
        // quand plusieurs `ember-gpui` tournent en même temps — deux
        // icônes identiques dans la barre des menus, dont une ancienne
        // qui ouvre encore le menu au clic gauche.
        eprintln!(
            "Ember (gpui) : démarrage — pid {}, tray {}",
            std::process::id(),
            if tray.is_some() {
                "créé (tray-icon 0.25)"
            } else {
                "absent"
            },
        );

        let manager = Arc::new(PanelManager {
            shared: shared.clone(),
            tray,
            window: Mutex::new(None),
            view: Mutex::new(None),
            panel: Mutex::new(PanelState::default()),
            shown_at: Mutex::new(None),
        });

        // Linux (pas de tray) : le panneau est visible directement.
        #[cfg(not(target_os = "macos"))]
        {
            let bounds = manager.bounds_under_tray(cx, None);
            manager.open_panel(cx, bounds);
        }

        // Premier rafraîchissement immédiat, même sans fenêtre ouverte.
        // Sans client, aucun fetch ne part : l'erreur « non configuré »
        // est posée ici aussi (en plus de `SharedState::new`) pour que le
        // titre passe à ⚠︎ au lieu de rester à `$0.00`.
        {
            let shared = shared.clone();
            let client = shared.client.lock().expect("client empoisonné").clone();
            if let Some(client) = client {
                let previous = shared.stats_snapshot();
                *shared.refreshing.lock().expect("refreshing empoisonné") = true;
                *shared.last_poll.lock().expect("last_poll empoisonné") = Instant::now();
                cx.background_executor()
                    .spawn(async move {
                        let stats = client.fetch_stats(&previous);
                        *shared.stats.lock().expect("stats empoisonnées") = stats;
                        *shared.refreshing.lock().expect("refreshing empoisonné") = false;
                    })
                    .detach();
            } else {
                shared.mark_unconfigured();
            }
        }

        let manager_loop = manager.clone();
        cx.spawn(async move |cx| loop {
            cx.background_executor()
                .timer(Duration::from_millis(100))
                .await;
            cx.update(|cx| manager_loop.tick(cx));
        })
        .detach();
    });
}
