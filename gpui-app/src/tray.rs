//! Icône de la barre des menus système.
//!
//! gpui-kit / GPUI ne fournit **pas** de tray système : son composant
//! `Menubar` est une barre de menus *dans* la fenêtre, pas la barre macOS.
//! L'icône système est donc assurée par le crate `tray-icon` (celui que
//! Tauri utilise en interne, NSStatusItem sur macOS), uniquement pour
//! l'icône + le menu contextuel ; toute l'interface du panneau reste en
//! GPUI / gpui-kit.
//!
//! Clic gauche = bascule du panneau, clic droit = menu (Rafraîchir /
//! Quitter) : voir `Tray::new()` — `tray-icon` affiche le menu au clic
//! gauche par défaut, ce qui consommerait le clic destiné au panneau.
//!
//! Sur Linux, le tray est désactivé (repli documenté) : le panneau s'ouvre
//! comme une fenêtre normale et le titre est simplement affiché dans
//! l'en-tête.

#[derive(Debug, Clone, Copy)]
pub struct TrayRect {
    /// Coordonnées physiques (pixels), origine en haut à gauche.
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Debug)]
pub enum TrayAction {
    /// Clic gauche sur l'icône, avec le rectangle du tray si connu.
    Toggle(Option<TrayRect>),
    /// Menu « Rafraîchir ».
    Refresh,
    /// Menu « Quitter ».
    Quit,
}

#[cfg(target_os = "macos")]
pub struct Tray {
    icon: tray_icon::TrayIcon,
}

#[cfg(target_os = "macos")]
impl Tray {
    /// Crée l'icône système. À appeler sur le thread principal (exigence macOS).
    ///
    /// À appeler uniquement APRÈS le démarrage de GPUI (dans le closure de
    /// `application().run()`, voir `main.rs`) : avant, l'accès à
    /// `NSStatusBar` crée le singleton `NSApplication` ordinaire et GPUI
    /// panique ensuite (« platform ivar is missing »).
    pub fn new() -> Result<Self, String> {
        use tray_icon::{
            menu::{Menu, MenuItem},
            Icon, TrayIconBuilder,
        };
        let menu = Menu::new();
        menu.append(&MenuItem::with_id("refresh", "Rafraîchir", true, None))
            .map_err(|e| e.to_string())?;
        menu.append(&MenuItem::with_id("quit", "Quitter", true, None))
            .map_err(|e| e.to_string())?;
        let icon = Icon::from_rgba(icon_rgba(), 32, 32).map_err(|e| e.to_string())?;
        // Le menu ne s'affiche qu'au clic DROIT — mais le réglage
        // `with_menu_on_left_click(false)` SEUL ne suffisait pas, et c'est
        // la vraie cause du bug vu sur Mac le 11 déc. 2026 (clic gauche =
        // menu Rafraîchir / Quitter, panneau jamais ouvert, malgré le
        // réglage, sur la version avec tray-icon 0.21) :
        //
        // tray-icon 0.21 attachait le menu EN PERMANENCE au `NSStatusItem`
        // (`ns_status_item.setMenu(...)` dans `TrayIcon::create()`,
        // `src/platform_impl/macos/mod.rs`). Or, quand un `NSStatusItem`
        // a un menu, AppKit l'affiche nativement au clic gauche sur le
        // bouton de la barre des menus : le clic n'atteint même pas le
        // `TrayTarget` de tray-icon, donc le test de `menu_on_left_click`
        // dans `on_tray_click` (qui, lui, n'appelle pas `performClick`
        // quand le réglage est à false) n'a jamais l'occasion de jouer.
        //
        // tray-icon 0.25 (la version que Tauri utilise, et celle qu'on
        // utilise ici depuis ce correctif) a corrigé exactement ça : le
        // menu n'est plus attaché à la création ni dans `set_menu` ; dans
        // `on_tray_click`, il n'est attaché que transitoirement autour de
        // `performClick` (`setMenu(menu); performClick; setMenu(None)`),
        // et seulement pour le bouton demandé (`menu_on_right_click` par
        // défaut, `menu_on_left_click` si activé). Avec
        // `with_menu_on_left_click(false)`, le clic gauche produit donc
        // bien un `TrayIconEvent::Click` (bouton relevé) que `poll()`
        // transforme en bascule du panneau, et le clic droit affiche le
        // menu. L'app Tauri d'origine mettait déjà
        // `show_menu_on_left_click(false)` (`src-tauri/src/tray.rs`) :
        // c'est le même réglage, mais il ne marche qu'avec un tray-icon
        // qui n'attache pas le menu en permanence.
        let tray_icon = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .with_tooltip("Ember")
            .with_title("…")
            .with_icon(icon)
            .with_icon_as_template(true)
            .build()
            .map_err(|e| e.to_string())?;
        eprintln!("Ember [tray] : icône créée (tray-icon 0.25, menu au clic droit seulement)");
        Ok(Self { icon: tray_icon })
    }

    /// Met à jour le titre affiché à côté de l'icône (montant dépensé).
    pub fn set_title(&self, title: &str) {
        let _ = self.icon.set_title(Some(title));
    }

    /// Vide les files d'événements du tray et du menu (non bloquant).
    ///
    /// Chaque événement reçu est journalisé (stderr, préfixe
    /// `Ember [tray]`) : c'est le diagnostic du clic — si le menu
    /// s'ouvre au clic gauche sans qu'aucune ligne `clic` n'apparaisse
    /// ici, l'événement n'arrive jamais jusqu'à l'app (menu affiché
    /// nativement par AppKit ou ancienne instance qui détient l'icône).
    /// Les événements `Move` ne sont pas journalisés : la zone de suivi
    /// est `ActiveAlways` + `MouseMoved`, ils inonderaient le terminal.
    pub fn poll(&self) -> Vec<TrayAction> {
        use tray_icon::{menu::MenuEvent, MouseButton, MouseButtonState, TrayIconEvent};
        let mut actions = Vec::new();
        while let Ok(event) = TrayIconEvent::receiver().try_recv() {
            match &event {
                TrayIconEvent::Click {
                    button,
                    button_state,
                    rect,
                    ..
                } => {
                    eprintln!(
                        "Ember [tray] : clic {:?} {:?} (rect x={:.0} y={:.0} larg={:.0} haut={:.0})",
                        button,
                        button_state,
                        rect.position.x,
                        rect.position.y,
                        rect.size.width,
                        rect.size.height,
                    );
                }
                TrayIconEvent::Enter { .. } => {
                    eprintln!("Ember [tray] : souris entrée sur l'icône");
                }
                TrayIconEvent::Leave { .. } => {
                    eprintln!("Ember [tray] : souris sortie de l'icône");
                }
                TrayIconEvent::Move { .. } => {
                    // Volontairement silencieux (voir doc ci-dessus).
                }
                TrayIconEvent::DoubleClick { button, .. } => {
                    eprintln!("Ember [tray] : double-clic {:?}", button);
                }
                // `TrayIconEvent` est `#[non_exhaustive]` depuis tray-icon
                // 0.25 : le compilateur exige ce bras joker, même si toutes
                // les variantes connues sont couvertes ci-dessus. Les
                // futures variantes de tray-icon seront ignorées ici.
                &_ => {}
            }
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                rect,
                ..
            } = event
            {
                actions.push(TrayAction::Toggle(Some(TrayRect {
                    x: rect.position.x as f64,
                    y: rect.position.y as f64,
                    width: rect.size.width as f64,
                    height: rect.size.height as f64,
                })));
            }
        }
        while let Ok(event) = MenuEvent::receiver().try_recv() {
            eprintln!("Ember [tray] : action menu « {} »", event.id.as_ref());
            match event.id.as_ref() {
                "refresh" => actions.push(TrayAction::Refresh),
                "quit" => actions.push(TrayAction::Quit),
                _ => {}
            }
        }
        actions
    }
}

/// Icône 32×32 (RGBA) : disque orange « braise » sur fond transparent.
/// Le vrai logo (`src-tauri/icons/icon.png`) est utilisé dans le bundle
/// macOS ; cette icône procédurale évite une dépendance de décodage PNG.
#[cfg(target_os = "macos")]
fn icon_rgba() -> Vec<u8> {
    let mut pixels = vec![0u8; 32 * 32 * 4];
    for y in 0..32 {
        for x in 0..32 {
            let dx = x as f64 - 15.5;
            let dy = y as f64 - 15.5;
            let dist = (dx * dx + dy * dy).sqrt();
            if dist <= 13.0 {
                let i = (y * 32 + x) * 4;
                // Dégradé orange → rouge vers le bord.
                let t = dist / 13.0;
                pixels[i] = (255.0 - 90.0 * t) as u8;
                pixels[i + 1] = (140.0 - 90.0 * t) as u8;
                pixels[i + 2] = 40;
                pixels[i + 3] = 255;
            }
        }
    }
    pixels
}

#[cfg(not(target_os = "macos"))]
pub struct Tray {
    title: std::sync::Mutex<String>,
}

#[cfg(not(target_os = "macos"))]
impl Tray {
    pub fn new() -> Result<Self, String> {
        Ok(Self {
            title: std::sync::Mutex::new("…".to_string()),
        })
    }

    pub fn set_title(&self, title: &str) {
        *self.title.lock().expect("titre empoisonné") = title.to_owned();
    }

    pub fn poll(&self) -> Vec<TrayAction> {
        Vec::new()
    }
}
