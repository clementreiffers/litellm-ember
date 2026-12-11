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
  répartition prompt / completion, barres de dépenses par modèle sur la
  période, jauge budget (limite, date de reset). Donut des tokens par
  modèle (`Donut` de `ui/src/chart.rs`, dessiné au canvas GPUI — GPUI n'a
  pas de SVG — même géométrie : 120×120, rayon 42, épaisseur 14, écart
  1,5 px entre segments, rotation −90°, total au centre), gros total $ du
  jour, barres « Tokens par modèle » et « $ par modèle » du jour
  (`DailyBreakdown` de `ui/src/daily_view.rs`).
- **Onglet Historique** : calendrier façon GitHub des 30 derniers jours
  (cases colorées selon la dépense, légende, total, détail du jour cliqué),
  semaine en cours (projection de fin de période, aujourd'hui vs hier,
  colonnes d'évolution). Le jour sélectionné affiche aussi son
  `DailyBreakdown` complet (donut, tokens, $) : pour aujourd'hui les
  données viennent des stats, pour un jour passé elles sont récupérées
  avec le même mécanisme (`/spend/logs`, `fetch_day_usage`).
- **Titre `⚠︎` quand l'app n'est pas configurée** : sans endpoint (ou sans
  client), l'erreur « Renseignez l’endpoint LiteLLM et la clé API dans les
  paramètres. » est posée dès le démarrage (`SharedState::mark_unconfigured`)
  : le titre affiche `⚠︎ LiteLLM` au lieu d'un `$0.00` ambigu, et le panneau
  montre le même message en rouge. Un vrai `$0.00` après un fetch réussi
  s'affiche « Aucune consommation aujourd’hui. » dans l'onglet Consommation.
- **Onglet Activité** comme Tauri (`ActivityTab` de `ui/src/details.rs`) :
  grille KPI « Aujourd'hui en un coup d'œil » (requêtes, coût moyen / req,
  tokens moyens / req, taux d'erreur coloré ≥3 % orange / ≥10 % rouge,
  cache de réponses, latence p50 / p95 + 1er token), carte « Cache de
  prompts · Aujourd'hui » (totaux, barre de progression, tableau par
  modèle), tableau « Par modèle » (req, $/req, p50, p95, erreurs en rouge),
  histogramme compact « Rythme horaire (requêtes) » (24 barres, labels
  toutes les 6 h), carte « Requête la plus chère » quand elle existe.
- **Paramètres** comme Tauri (`Settings` de `ui/src/settings.rs`, sans les
  sections Mises à jour et harnais, non portées) : endpoint, clé API (hint
  selon la source : Trousseau ou absente), intervalle de rafraîchissement,
  section « Notifications » (case + seuils Information / Critique),
  section « Hausse inhabituelle des dépenses » (case + hausse minimum /
  surcoût minimum), mêmes validations que Tauri (fréquence entière,
  seuils entiers, `parse_increase_settings`). La clé API reste dans le
  Trousseau macOS uniquement (`io.github.clementreiffers.ember` /
  `litellm-api-key`), jamais exposée ni écrite dans `settings.json`.
  Différence d'adaptation : dans Tauri Paramètres est une modale et
  « Annuler » la ferme ; en GPUI c'est un onglet, donc « Annuler »
  réinitialise les champs aux valeurs enregistrées (et revient à
  Consommation). Poll LiteLLM toutes les 30 s par défaut.
- **Client LiteLLM réel** : mêmes endpoints que l'app Tauri
  (`/key/info`, `/spend/logs?summarize=true|false`), même périmètre
  (clé administrateur = tout le proxy, sinon hash SHA-256 de la clé en
  paramètre `api_key`, jamais la clé en clair), mêmes agrégations
  (totaux par modèle, journée locale, activité, projection).

## Choix tray : pourquoi `tray-icon` et pas gpui-kit

gpui-kit ne fournit **pas** de tray système. Son composant `Menubar` est une
barre de menus *dans* la fenêtre, pas la barre macOS. Le tray système est
donc assuré par le crate `tray-icon` (0.25) — celui que Tauri utilise en
interne, basé sur `NSStatusItem` sur macOS — uniquement pour l'icône et le
menu contextuel. Toute l'interface du panneau est en GPUI / gpui-kit
(`gpui-kit = "0.12"`, une seule dépendance qui ré-exporte GPUI,
gpui-base et gpui-component).

### Ordre d'initialisation (crash « platform ivar is missing »)

Le tray doit être créé **après** le démarrage de GPUI, dans le closure de
`application().run()` — jamais avant. Sur macOS, `Tray::new()` touche à
`NSStatusBar` (`tray-icon` 0.25, `src/platform_impl/macos/mod.rs`,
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

### Clic gauche = panneau, clic droit = menu (pas l'inverse)

`tray-icon` affiche le menu au clic gauche par défaut
(`menu_on_left_click: true`, `TrayIconAttributes`, `tray-icon` 0.25,
`src/lib.rs`). L'app Tauri d'origine mettait déjà
`show_menu_on_left_click(false)` (`src-tauri/src/tray.rs`) ; la version
GPUI reprend ce réglage via
`TrayIconBuilder::with_menu_on_left_click(false)` dans `tray.rs`.

**Mais ce réglage seul ne suffisait pas** — c'est la vraie cause du bug
vu sur Mac le 11 déc. 2026 (clic gauche = menu Rafraîchir / Quitter,
panneau jamais ouvert, malgré le réglage, avec tray-icon 0.21) :
tray-icon 0.21 attachait le menu **en permanence** au `NSStatusItem`
(`ns_status_item.setMenu(...)` dans `TrayIcon::create()`,
`src/platform_impl/macos/mod.rs`). Or, quand un `NSStatusItem` a un
menu, AppKit l'affiche nativement au clic gauche sur le bouton de la
barre des menus : le clic n'atteint même pas le `TrayTarget` de
tray-icon, donc le test de `menu_on_left_click` dans `on_tray_click`
(qui, lui, n'appelle pas `performClick` quand le réglage est à false)
n'a jamais l'occasion de jouer.

tray-icon **0.25** (la version que Tauri utilise — l'app Tauri de ce
dépôt la tire déjà via Tauri 2 — et celle que la version GPUI utilise
depuis ce correctif) a corrigé exactement ça : le menu n'est plus
attaché à la création ni dans `set_menu` ; dans `on_tray_click`, il
n'est attaché que transitoirement autour de `performClick`
(`setMenu(menu); performClick; setMenu(None)`), et seulement pour le
bouton demandé (`menu_on_right_click` par défaut, `menu_on_left_click`
si activé). Avec `with_menu_on_left_click(false)` : clic gauche =
`TrayIconEvent::Click` (bouton relevé) → bascule du panneau, clic
droit = menu. Ce n'est pas reproductible sous Linux (le menu ne s'y
affiche pas au clic gauche de la même façon) : le comportement repose
sur ce correctif amont et sur le réglage, documentés ici et dans
`tray.rs`.

### Diagnostiquer le clic (logs `Ember [tray]` / `Ember [panneau]`)

Si le menu s'ouvre encore au clic gauche malgré la version avec
tray-icon 0.25, c'est presque sûrement une **ancienne instance** qui
détient l'icône cliquée (deux `ember-gpui` lancés, deux icônes
identiques `$0.00` dans la barre des menus, dont une sans le
correctif). Vérifier avant tout :

```sh
pgrep -af ember-gpui
# doit n'afficher QU'UNE SEULE ligne (la version en cours de test).
# S'il y en a deux, tuer toutes les instances puis relancer une seule :
pkill -f ember-gpui
git checkout gpui/gpui-kit-menubar
git pull          # doit contenir le commit du bump tray-icon 0.25
cargo run -p ember-gpui
```

L'app journalise sur stderr (terminal de lancement) :

- `Ember (gpui) : démarrage — pid …, tray créé (tray-icon 0.25)` :
  une ligne par instance lancée — le pid permet de distinguer les
  instances et de vérifier que celle qu'on teste est bien la nouvelle.
- `Ember [tray] : clic Left Up (rect …)` : l'événement de clic gauche
  est bien arrivé jusqu'à l'app.
- `Ember [panneau] : bascule demandée par clic gauche` puis
  `Ember [panneau] : ouvert (x=… y=… …)` : le panneau s'ouvre.
- `Ember [tray] : action menu « refresh »` / `« quit »` : un item du
  menu a été choisi (clic droit).

Interprétation :

- **Clic gauche → menu, et aucune ligne `[tray]`** : l'événement
  n'arrive pas jusqu'à l'app — c'est l'icône d'une ancienne instance
  (vérifier `pgrep -af ember-gpui`) ou le menu est affiché nativement
  par AppKit. Copier la sortie de `pgrep` et les lignes de démarrage.
- **Clic gauche → lignes `[tray] : clic Left Up` mais pas de
  `bascule demandée`** : le cycle menubar (`tick()` toutes les 100 ms
  dans `main.rs`) ne traite pas l'événement — copier les lignes `[tray]`.
- **Bascule demandée + `ouvert`, mais le panneau n'apparaît pas** :
  problème de placement ou de focus — copier la ligne `ouvert` avec
  ses coordonnées, et dire sur quel écran / facteur Retina.
- **Panneau qui se referme tout seul** : copier la ligne
  `Ember [panneau] : fermé (…)`. `fermé (perte de focus)` est précédée
  de `perte de focus détectée (fenêtre clé : …)` : `Some(false)` = le
  panneau a réellement perdu le focus (clic ailleurs, autre app) ;
  `Some(true)` ne devrait jamais apparaître sur cette ligne ;
  `None` = état de focus inconnu au moment de la décision.
- **Bascule ignorée (anti-réouverture 300 ms)** : le panneau venait
  d'être masqué par perte de focus ; re-cliquer après une seconde.

### Placement du panneau : première ouverture sur Retina

`bounds_under_tray` convertit le rectangle du tray (pixels physiques)
en points logiques avec le dernier facteur d'échelle observé
(`SharedState::last_scale`, mis à jour à chaque rendu du panneau).
À la toute première ouverture, aucune fenêtre n'a encore été rendue :
le facteur vaut 1.0 par défaut, donc sur un écran Retina le panneau
peut s'ouvrir centré sur l'écran plutôt que sous l'icône ; dès la
deuxième ouverture, le facteur réel est connu et le panneau se place
sous l'icône. Les bornes d'écran GPUI sont en points logiques sur macOS
(`CGDisplayBounds` dans `gpui-pre-macos`, `src/display.rs`), donc la
conversion est correcte une fois le facteur connu.

## Ce qui n'est pas encore porté

- **Agents locaux** (Codex / Claude Code / OpenCode) : l'onglet n'apparaît pas
  dans cette version. Le code existe dans `src-tauri/src/harness/` et pourra
  être factorisé dans une librairie partagée.
- **Notifications macOS de budget** (seuils 50 % / 75 %) : les seuils sont
  enregistrés, mais aucune notification n'est envoyée pour l'instant. Le
  bouton « Envoyer une notification de test » de l'original est donc omis
  (il ne pourrait rien envoyer) ; le formulaire l'explique en note.
- **Survol du rythme horaire** : dans Tauri, survoler une barre du
  « Rythme horaire » affiche son détail ; en GPUI les barres sont
  reproduites sans ce survol.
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
