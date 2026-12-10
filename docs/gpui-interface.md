# Interface GPUI (branche `gpui/gpui-kit-menubar`)

Ember existe en deux interfaces dans ce dépôt :

| | App Tauri (`src-tauri/` + `ui/`) | App GPUI (`gpui-app/`) |
|---|---|---|
| Moteur UI | Tauri v2 + Leptos / WASM (Trunk) | GPUI + gpui-kit, Rust uniquement |
| Menubar macOS | Tauri `tray-icon` + `panel.rs` AppKit | `tray-icon` + panneau GPUI `PopUp` |
| Backend LiteLLM | `src-tauri/src/service.rs` (complet) | `gpui-app/src/litellm.rs` (client réel, périmètre réduit, voir ci-dessous) |
| Paramètres | `settings.json` + Trousseau macOS | **même fichier** `settings.json` + même Trousseau : les deux apps partagent leurs réglages |

L'app Tauri reste intacte et compilable sur macOS ; rien n'a été supprimé.
(Sur Linux, `cargo check -p ember` ne compile pas, comme avant cette
branche : le code Tauri utilise des API macOS uniquement.)

## Lancer l'app GPUI

```sh
# macOS (cible principale)
cargo run -p ember-gpui

# Build release
cargo build -p ember-gpui --release
# binaire : target/release/ember-gpui
```

Sur Linux, le build fonctionne aussi (`cargo check -p ember-gpui`, `cargo test -p ember-gpui`) :
le panneau s'ouvre comme une fenêtre normale et le tray est désactivé
(la clé API est alors gardée en mémoire seulement, jamais persistée).

## Ce qui est porté

- **Menubar système macOS** : icône tray dont le titre est le montant dépensé
  (`$4.26`, `⚠︎ LiteLLM` en erreur sans données, `$x.xx ⚠︎` si données périmées),
  clic gauche = bascule du panneau, menu clic droit = Rafraîchir / Quitter.
  Panneau unique 460×700, sans décorations, non redimensionnable, toujours au
  premier plan, masqué à la perte de focus (délai de grâce 600 ms,
  anti-réouverture 300 ms), placé sous l'icône du tray sur le bon écran
  (multi-écran, Retina, origines négatives — logique portée de `panel.rs`,
  tests inclus).
- **Onglet Consommation** : dépenses du jour par modèle (tokens in/out),
  coût de la période par modèle, jauge budget (limite, date de reset).
- **Onglet Historique** : coûts des 30 derniers jours + semaine en cours et
  projection de fin de période.
- **Onglet Activité** : requêtes, erreurs, cache (réponses et prompts),
  latences p50/p95, activité horaire, détail par modèle.
- **Paramètres** : endpoint, clé API, intervalle de rafraîchissement,
  seuils de notification. La clé API reste dans le Trousseau macOS uniquement
  (`io.github.clementreiffers.ember` / `litellm-api-key`), jamais exposée ni
  écrite dans `settings.json`. Poll LiteLLM toutes les 30 s par défaut.
- **Client LiteLLM réel** : mêmes endpoints que l'app Tauri
  (`/key/info`, `/spend/logs?summarize=true|false`), même périmètre
  (clé administrateur = tout le proxy, sinon hash SHA-256 de la clé en
  paramètre `api_key`, jamais la clé en clair), mêmes agrégations
  (totaux par modèle, journée locale, activité, projection).

## Choix tray : pourquoi `tray-icon` et pas gpui-kit

gpui-kit ne fournit **pas** de tray système. Son composant `Menubar` est une
barre de menus *dans* la fenêtre, pas la barre macOS. Le tray système est
donc assuré par le crate `tray-icon` (0.21) — celui que Tauri utilise en
interne, basé sur `NSStatusItem` sur macOS — uniquement pour l'icône et le
menu contextuel. Toute l'interface du panneau est en GPUI / gpui-kit
(`gpui-kit = "0.12"`, une seule dépendance qui ré-exporte GPUI,
gpui-base et gpui-component).

### Ordre d'initialisation (crash « platform ivar is missing »)

Le tray doit être créé **après** le démarrage de GPUI, dans le closure de
`application().run()` — jamais avant. Sur macOS, `Tray::new()` touche à
`NSStatusBar` (`tray-icon` 0.21, `src/platform_impl/macos/mod.rs:55`,
`NSStatusBar::systemStatusBar().statusItemWithLength(...)`), ce qui force
la création du singleton `NSApplication` ordinaire. GPUI exige ensuite sa
propre sous-classe `GPUIApplication` : dans `MacPlatform::run`
(gpui-pre-macos 0.3.15, `src/platform.rs`), `[GPUIApplication
sharedApplication]` retourne alors l'instance ordinaire déjà créée, et
`mac_platform_ivar()` panique à la ligne 1331 (`.expect("platform ivar is
missing")`) car cette instance n'a pas l'ivar `platform` que GPUI y écrit.
Créé dans le closure — appelé depuis `did_finish_launching`, après la
création de `GPUIApplication` et l'écriture de l'ivar — le tray ne pose
plus ce problème. `tray-icon` ne touche pas au delegate de
`NSApplication` (seul le delegate du `NSMenu` est réglé, sur le
`NSStatusItem`), donc pas de second conflit de ce côté. Si la création du
tray échoue, l'app démarre quand même sans icône (`PanelManager.tray` est
`Option`, le cycle tourne sans elle) plutôt que de planter.

Ce panic n'est pas reproductible ni testable sous Linux (pas de
`NSApplication`) : l'ordre est garanti par la place de `Tray::new()` dans
`main()` et documenté ici et dans `tray.rs`. Un test GPUI du repli sans
tray (`#[gpui_kit::test]`) a été tenté puis retiré : l'expansion de la
macro fait déborder la pile de rustc dans ce binaire.

## Ce qui n'est pas encore porté

- **Agents locaux** (Codex / Claude Code / OpenCode) : l'onglet n'apparaît pas
  dans cette version. Le code existe dans `src-tauri/src/harness/` et pourra
  être factorisé dans une librairie partagée.
- **Notifications macOS de budget** (seuils 50 % / 75 %) : les seuils sont
  enregistrés, mais aucune notification n'est envoyée pour l'instant.
- **Mises à jour intégrées** (Tauri updater, signature) : non portées ; les
  releases restent à installer manuellement depuis GitHub Releases.
- **Cache fin des journées** (`daily.rs`) et déduplication inter-cycles du
  service Tauri : le client GPUI refait les requêtes `/spend/logs` à chaque
  ouverture d'onglet secondaire (cache 60 s côté onglets secondaires non
  repris). Aucune donnée n'est inventée : sans réponse réseau, l'onglet
  reste vide avec son message d'erreur.
- **Liquid Glass macOS 26 / vibrancy** : le panneau GPUI utilise un fond
  sombre uni transparent ; l'effet verre n'est pas reproduit.

## Limites connues

- Validation faite sur Linux le 10 déc. 2026 (Rust 1.100.1) :
  `cargo build -p ember-gpui` OK, `cargo test -p ember-gpui` 22/22 OK,
  `cargo clippy -p ember-gpui --all-targets -- -D warnings` OK,
  `cargo fmt --all -- --check` OK, `cargo check -p shared` et
  `cargo test -p shared` 10/10 OK. Le build Linux demande la librairie
  système `libxkbcommon-x11` (`libxkbcommon-x11-dev`).
- Test visuel macOS non fait : le rendu du panneau, le clic tray et le
  placement multi-écran restent à valider sur un Mac.
- Le check `aarch64-apple-darwin` a été tenté mais échoue dans cette VM
  Linux : pas de SDK Apple, le `cc` Linux rejette `-arch arm64` et
  `-mmacosx-version-min=11.0` (build script de `ring`). Il reste à faire
  sur un Mac ou avec une toolchain de cross-compilation macOS.
- L'`ActivationPolicy` Accessory (pas d'icône Dock) est demandée via GPUI ;
  à confirmer visuellement sur macOS.
