//! Placement du panneau, porté de `src-tauri/src/panel.rs`.
//!
//! Logique pure (aucune dépendance Tauri/AppKit/GPUI) : les mêmes règles
//! s'appliquent quel que soit le moteur de fenêtre. Les coordonnées sont en
//! points logiques, origine en bas à gauche côté AppKit (macOS) ; côté GPUI,
//! l'appelant convertit depuis les coordonnées physiques du tray et les
//! bornes d'écran GPUI avant d'appeler ces fonctions.

use std::time::{Duration, Instant};

/// Largeur nominale du panneau (points).
pub const WIDTH: f64 = 460.0;
/// Hauteur nominale du panneau (points).
pub const HEIGHT: f64 = 700.0;
/// Délai d'ouverture pendant lequel la perte de focus n'est pas prise en compte immédiatement.
pub const GRACE: Duration = Duration::from_millis(600);
/// Anti-réouverture après un masquage par perte de focus.
pub const REOPEN_DELAY: Duration = Duration::from_millis(300);

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Rect {
    pub fn contains_point(self, x: f64, y: f64) -> bool {
        x >= self.x && x < self.x + self.width && y >= self.y && y < self.y + self.height
    }

    pub fn contains(self, rect: Self) -> bool {
        // Tolérance pour l'arrondi aux pixels effectué par AppKit.
        const EPSILON: f64 = 1.0;
        rect.x >= self.x - EPSILON
            && rect.y >= self.y - EPSILON
            && rect.x + rect.width <= self.x + self.width + EPSILON
            && rect.y + rect.height <= self.y + self.height + EPSILON
    }
}

#[derive(Clone, Copy)]
pub struct Screen {
    pub id: u32,
    pub frame: Rect,
    pub visible: Rect,
    pub scale: f64,
}

#[derive(Clone, Copy, Debug)]
pub struct Anchor {
    pub screen: u32,
    pub x: f64,
}

/// Variante pour les coordonnées GPUI (origine en haut à gauche, y vers le
/// bas) : le panneau se place en haut de l'écran visible, sous la barre des
/// menus, centré sur l'icône du tray.
pub fn placement_top(visible: Rect, center_x: f64) -> Rect {
    let width = WIDTH.min(visible.width);
    let height = HEIGHT.min(visible.height);
    Rect {
        x: (center_x - width / 2.0).clamp(visible.x, visible.x + visible.width - width),
        y: visible.y,
        width,
        height,
    }
}

/// AppKit place l'origine en bas à gauche, y croissant vers le haut.
pub fn placement(visible: Rect, center_x: f64) -> Rect {
    let width = WIDTH.min(visible.width);
    let height = HEIGHT.min(visible.height);
    Rect {
        x: (center_x - width / 2.0).clamp(visible.x, visible.x + visible.width - width),
        y: visible.y + visible.height - height,
        width,
        height,
    }
}

/// Centre horizontal (points logiques) d'un rectangle de tray en pixels physiques.
pub fn tray_center(physical_x: f64, physical_width: f64, scale: f64) -> f64 {
    physical_x / scale + physical_width / (2.0 * scale)
}

pub fn choose_screen(
    screens: &[Screen],
    previous: Option<Anchor>,
    pointer_x: f64,
    pointer_y: f64,
) -> Option<Screen> {
    previous
        .and_then(|anchor| screens.iter().find(|screen| screen.id == anchor.screen))
        .or_else(|| {
            screens
                .iter()
                .find(|screen| screen.frame.contains_point(pointer_x, pointer_y))
        })
        // L'écran principal est en premier.
        .or_else(|| screens.first())
        .copied()
}

/// Décide si le panneau doit se fermer pour perte de focus.
///
/// `panel_active` est l'état « fenêtre clé » du panneau lui-même
/// (`Window::is_window_active`) : `Some(true)` tant que le panneau est
/// la fenêtre clé, `Some(false)` quand il a perdu le focus (clic ailleurs,
/// autre app au premier plan), `None` quand l'état est inconnu (fenêtre
/// fermée ou empruntée) — on ne ferme pas dans ce cas, l'état sera
/// réévalué au cycle suivant.
///
/// La grâce `GRACE` protège l'ouverture : entre l'ouverture et le moment
/// où la fenêtre devient clé, on ne ferme pas.
///
/// NE PAS décider à partir de `App::active_window()` : sur macOS il
/// renvoie la `mainWindow` de l'app filtrée sur la classe `GPUIWindow` —
/// un panneau `PopUp` (`GPUIPanel`, `NonactivatingPanel`) n'est jamais la
/// `mainWindow`, donc `active_window()` vaut toujours `None` pour lui et
/// le panneau se fermait 600 ms après chaque ouverture.
pub fn should_close_on_blur(panel_active: Option<bool>, shown_elapsed: Duration) -> bool {
    panel_active == Some(false) && shown_elapsed >= GRACE
}

#[derive(Clone, Copy, Default)]
pub struct PanelState {
    pub generation: u64,
    pub shown_at: Option<Instant>,
    pub anchor: Option<Anchor>,
    pub blur_hidden: Option<(u32, Instant)>,
}

#[derive(Debug, PartialEq)]
pub enum Action {
    Show,
    Hide,
    Ignore,
}

impl PanelState {
    pub fn action(self, screen: u32, visible: bool, in_bounds: bool, now: Instant) -> Action {
        let same_screen = self.anchor.is_some_and(|anchor| anchor.screen == screen);
        if visible && same_screen && in_bounds {
            Action::Hide
        } else if !visible
            && in_bounds
            && self.blur_hidden.is_some_and(|(hidden_screen, at)| {
                hidden_screen == screen && now.saturating_duration_since(at) < REOPEN_DELAY
            })
        {
            Action::Ignore
        } else {
            Action::Show
        }
    }

    pub fn invalidate(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.shown_at = None;
        self.blur_hidden = None;
    }

    pub fn begin_show(&mut self, anchor: Anchor, now: Instant) -> u64 {
        self.invalidate();
        self.anchor = Some(anchor);
        self.shown_at = Some(now);
        self.generation
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x: f64, y: f64, width: f64, height: f64) -> Rect {
        Rect {
            x,
            y,
            width,
            height,
        }
    }

    fn screen(id: u32, frame: Rect, scale: f64) -> Screen {
        Screen {
            id,
            frame,
            visible: Rect {
                height: frame.height - 25.0,
                ..frame
            },
            scale,
        }
    }

    #[test]
    fn switching_retina_scales_does_not_depend_on_the_previous_screen() {
        let screens = [
            screen(1, rect(0.0, 0.0, 1920.0, 1080.0), 1.0),
            screen(2, rect(1920.0, 0.0, 1512.0, 982.0), 2.0),
        ];
        for index in [0, 1, 0, 1, 0] {
            let screen = screens[index];
            let logical_x = screen.frame.x + 700.0;
            let physical_x = logical_x * screen.scale;
            let center = tray_center(physical_x, 80.0 * screen.scale, screen.scale);
            let target = placement(screen.visible, center);
            assert_eq!(target.x, logical_x + 40.0 - WIDTH / 2.0);
            assert_eq!((target.width, target.height), (WIDTH, HEIGHT));
            assert!(screen.visible.contains(target));
        }
    }

    #[test]
    fn placement_top_puts_the_panel_under_the_menu_bar() {
        let area = rect(0.0, 0.0, 1920.0, 1055.0);
        let target = placement_top(area, 900.0);
        assert_eq!((target.x, target.y), (670.0, 0.0));
        assert_eq!((target.width, target.height), (WIDTH, HEIGHT));
        assert_eq!(placement_top(area, 100.0).x, 0.0);
        assert_eq!(placement_top(area, 1900.0).x, 1920.0 - WIDTH);
    }

    #[test]
    fn placement_handles_identical_screens_and_negative_or_vertical_origins() {
        for (x, y) in [
            (0.0, 0.0),
            (1920.0, 0.0),
            (-1920.0, 0.0),
            (0.0, -1080.0),
            (0.0, 1080.0),
        ] {
            let area = rect(x, y, 1920.0, 1055.0);
            let target = placement(area, x + 900.0);
            assert_eq!(target.x, x + 670.0);
            assert_eq!(target.y, y + 355.0);
            assert!(area.contains(target));
        }
    }

    #[test]
    fn placement_clamps_both_edges_and_restores_nominal_size() {
        let area = rect(-1000.0, 50.0, 1000.0, 800.0);
        assert_eq!(placement(area, -1200.0).x, -1000.0);
        assert_eq!(placement(area, 200.0).x, -460.0);
        let small = rect(0.0, 50.0, 400.0, 600.0);
        assert_eq!(placement(small, 200.0), small);
        let restored = placement(area, -500.0);
        assert_eq!((restored.width, restored.height), (WIDTH, HEIGHT));
    }

    #[test]
    fn disconnected_screen_falls_back_to_pointer_then_primary() {
        let screens = [
            screen(1, rect(0.0, 0.0, 1920.0, 1080.0), 1.0),
            screen(2, rect(-1512.0, 0.0, 1512.0, 982.0), 2.0),
        ];
        let old = Some(Anchor { screen: 3, x: 0.0 });
        assert_eq!(choose_screen(&screens, old, -500.0, 500.0).unwrap().id, 2);
        assert_eq!(choose_screen(&screens, old, 9000.0, 500.0).unwrap().id, 1);
        assert!(choose_screen(&[], old, 0.0, 0.0).is_none());
        let previous = Some(Anchor {
            screen: 2,
            x: -500.0,
        });
        assert_eq!(
            choose_screen(&screens, previous, 500.0, 500.0).unwrap().id,
            2
        );
    }

    #[test]
    fn click_moves_between_screens_and_recovers_offscreen_windows() {
        let now = Instant::now();
        let mut state = PanelState::default();
        state.begin_show(
            Anchor {
                screen: 1,
                x: 500.0,
            },
            now,
        );
        assert_eq!(state.action(1, true, true, now), Action::Hide);
        assert_eq!(state.action(2, true, true, now), Action::Show);
        assert_eq!(state.action(1, true, false, now), Action::Show);
        state.blur_hidden = Some((1, now));
        assert_eq!(state.action(1, false, true, now), Action::Ignore);
        assert_eq!(state.action(2, false, true, now), Action::Show);
        assert_eq!(state.action(1, false, false, now), Action::Show);
        assert_eq!(
            state.action(1, false, true, now + REOPEN_DELAY),
            Action::Show
        );
    }

    #[test]
    fn should_close_on_blur_needs_a_real_loss_of_focus_after_the_grace_period() {
        // Panneau clé : jamais fermé, même après la grâce.
        assert!(!should_close_on_blur(Some(true), GRACE));
        assert!(!should_close_on_blur(Some(true), GRACE * 10));
        // Perte de focus réelle, après la grâce : fermé.
        assert!(should_close_on_blur(Some(false), GRACE));
        assert!(should_close_on_blur(Some(false), GRACE * 10));
        // Perte de focus pendant la grâce (ouverture en cours) : pas fermé.
        assert!(!should_close_on_blur(
            Some(false),
            GRACE - Duration::from_millis(1)
        ));
        assert!(!should_close_on_blur(Some(false), Duration::ZERO));
        // État inconnu (fenêtre empruntée) : pas fermé, réévalué au cycle suivant.
        assert!(!should_close_on_blur(None, GRACE * 10));
    }

    #[test]
    fn reopening_or_failure_invalidates_old_focus_tasks_and_allows_retry() {
        let now = Instant::now();
        let mut state = PanelState::default();
        let first = state.begin_show(
            Anchor {
                screen: 1,
                x: 500.0,
            },
            now,
        );
        let second = state.begin_show(
            Anchor {
                screen: 2,
                x: 2400.0,
            },
            now,
        );
        assert_ne!(first, second);
        state.invalidate();
        assert_ne!(state.generation, second);
        assert!(state.shown_at.is_none());
        assert_eq!(state.action(2, false, true, now), Action::Show);
        let retry = state.begin_show(
            Anchor {
                screen: 2,
                x: 2400.0,
            },
            now,
        );
        assert_ne!(retry, second);
        assert_eq!(state.shown_at, Some(now));
    }
}
