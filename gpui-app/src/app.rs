//! Panneau Ember en GPUI / gpui-kit.
//!
//! Onglets portés : Consommation, Historique, Activité, Paramètres.
//! L'onglet Agents (harnais locaux Codex / Claude Code / OpenCode) n'est
//! pas porté dans cette première version : voir `docs/gpui-interface.md`.
//! Les notifications macOS et le metteur à jour intégré ne sont pas portés
//! non plus ; les seuils sont enregistrés mais n'envoient rien pour
//! l'instant.
//!
//! Visualisations portées de l'app Tauri (`ui/src/`) : jauge de budget dans
//! l'en-tête (voir `render()`), donut des tokens par modèle et barres
//! « Tokens par modèle » / « $ par modèle » dans Consommation et dans le
//! détail du jour de l'Historique (`chart.rs`, `daily_view.rs`), calendrier
//! façon GitHub des 30 derniers jours, comparaison aujourd'hui / hier et
//! colonnes d'évolution dans Historique (`history.rs`, `details.rs`),
//! onglet Activité comme Tauri (KPI, cache de prompts, tableau par modèle,
//! rythme horaire, requête la plus chère — `details.rs`), formulaire des
//! Paramètres comme Tauri (`settings.rs`, sans les sections Mises à jour
//! et harnais, non portées).
//!
//! Ce qui n'est toujours pas porté : le donut n'existait pas en GPUI (pas
//! de SVG) — il est dessiné au canvas GPUI (`donut.rs` pour la géométrie) ;
//! les notifications macOS et le metteur à jour intégré ne le sont pas non
//! plus ; les seuils sont enregistrés mais n'envoient rien pour l'instant,
//! et le bouton « Envoyer une notification de test » est omis (voir
//! `render_settings`).

use std::sync::Arc;

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::*;
use shared::{KeySource, ModelUsage, SettingsInput};

use crate::{
    activity::{
        cache_rate_label, error_color, error_pct, fmt_cost, fmt_ms, prompt_cache_message,
        prompt_cache_rate, sorted_prompt_cache_models,
    },
    budget::{budget_color, fmt_tokens},
    donut::{donut_segments, donut_total},
    history::{
        calendar_cells, calendar_total, cell_color, column_height_pct, day_label,
        today_vs_yesterday, weekday_offset, BAR_COLORS, COLUMN_COLOR, COLUMN_TODAY_COLOR,
        COMPLETION_COLOR, PROMPT_COLOR,
    },
    layout::{bar_fill_fraction, split_fractions},
    settings::parse_increase_settings,
    state::{SharedState, Tab},
};

pub struct EmberView {
    shared: Arc<SharedState>,
    base_url_input: Entity<InputState>,
    api_key_input: Entity<InputState>,
    refresh_input: Entity<InputState>,
    notify_info_input: Entity<InputState>,
    notify_critical_input: Entity<InputState>,
    increase_percent_input: Entity<InputState>,
    increase_min_input: Entity<InputState>,
    /// « Prévenir quand le budget atteint un seuil » (case du formulaire).
    notif_enabled: bool,
    /// « Prévenir en cas de hausse inhabituelle des dépenses » (case).
    increase_enabled: bool,
}

impl EmberView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>, shared: Arc<SharedState>) -> Self {
        let settings = shared.store.get();
        let base_url_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("https://…/llm")
                .default_value(&settings.base_url)
        });
        let api_key_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("sk-…").masked(true));
        let refresh_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("30")
                .default_value(settings.refresh_secs.to_string())
        });
        let notify_info_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("50")
                .default_value(settings.notify_info_percent.to_string())
        });
        let notify_critical_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("75")
                .default_value(settings.notify_critical_percent.to_string())
        });
        let increase_percent_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("50")
                .default_value(settings.spend_increase.percent.to_string())
        });
        let increase_min_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("3")
                .default_value(settings.spend_increase.min_usd.to_string())
        });
        Self {
            shared,
            base_url_input,
            api_key_input,
            refresh_input,
            notify_info_input,
            notify_critical_input,
            increase_percent_input,
            increase_min_input,
            notif_enabled: settings.notifications_enabled,
            increase_enabled: settings.spend_increase.enabled,
        }
    }

    /// Recrée les champs du formulaire depuis les paramètres enregistrés
    /// (utilisé par « Annuler » et après un enregistrement réussi pour
    /// vider le champ de clé). `InputState` n'expose pas de méthode pour
    /// changer sa valeur : on recrée l'entité, comme dans `new()`.
    fn reset_inputs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let settings = self.shared.store.get();
        let base_url = settings.base_url.clone();
        let refresh = settings.refresh_secs.to_string();
        let notify_info = settings.notify_info_percent.to_string();
        let notify_critical = settings.notify_critical_percent.to_string();
        let increase_percent = settings.spend_increase.percent.to_string();
        let increase_min = settings.spend_increase.min_usd.to_string();
        self.base_url_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("https://…/llm")
                .default_value(&base_url)
        });
        self.api_key_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("sk-…").masked(true));
        self.refresh_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("30")
                .default_value(&refresh)
        });
        self.notify_info_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("50")
                .default_value(&notify_info)
        });
        self.notify_critical_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("75")
                .default_value(&notify_critical)
        });
        self.increase_percent_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("50")
                .default_value(&increase_percent)
        });
        self.increase_min_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("3")
                .default_value(&increase_min)
        });
        self.notif_enabled = settings.notifications_enabled;
        self.increase_enabled = settings.spend_increase.enabled;
    }

    /// Lance un rafraîchissement LiteLLM en arrière-plan (sans bloquer l'UI).
    pub fn refresh_now(&self, cx: &mut Context<Self>) {
        let Some(client) = self
            .shared
            .client
            .lock()
            .expect("client empoisonné")
            .clone()
        else {
            *self.shared.stats.lock().expect("stats empoisonnées") = {
                let mut stats = self.shared.stats_snapshot();
                stats.error = Some(
                    "Renseignez l’endpoint LiteLLM et la clé API dans les paramètres.".to_string(),
                );
                stats
            };
            cx.notify();
            return;
        };
        if *self
            .shared
            .refreshing
            .lock()
            .expect("refreshing empoisonné")
        {
            return;
        }
        *self
            .shared
            .refreshing
            .lock()
            .expect("refreshing empoisonné") = true;
        *self.shared.last_poll.lock().expect("last_poll empoisonné") = std::time::Instant::now();
        let shared = self.shared.clone();
        let previous = shared.stats_snapshot();
        cx.spawn(async move |this, cx| {
            let stats = cx
                .background_executor()
                .spawn(async move { client.fetch_stats(&previous) })
                .await;
            let _ = this.update(cx, |_, cx| {
                *shared.stats.lock().expect("stats empoisonnées") = stats;
                *shared.refreshing.lock().expect("refreshing empoisonné") = false;
                cx.notify();
            });
        })
        .detach();
    }

    fn load_tab_data(&self, cx: &mut Context<Self>) {
        let Some(client) = self
            .shared
            .client
            .lock()
            .expect("client empoisonné")
            .clone()
        else {
            return;
        };
        let tab = *self.shared.tab.lock().expect("onglet empoisonné");
        let shared = self.shared.clone();
        match tab {
            Tab::History => {
                if shared
                    .history
                    .lock()
                    .expect("historique empoisonné")
                    .is_some()
                {
                    return;
                }
                let period_start = shared.stats_snapshot().period_start.clone();
                let reset = shared.stats_snapshot().budget_reset_at.clone();
                let spend = shared.stats_snapshot().period_spend;
                let client_history = client.clone();
                let client_week = client.clone();
                cx.spawn(async move |this, cx| {
                    let history = cx
                        .background_executor()
                        .spawn(async move { client_history.fetch_history() })
                        .await;
                    let week = cx
                        .background_executor()
                        .spawn(async move {
                            client_week.fetch_week(period_start.as_deref(), reset.as_deref(), spend)
                        })
                        .await;
                    let _ = this.update(cx, |_, cx| {
                        match history {
                            Ok(days) => {
                                *shared.history.lock().expect("historique empoisonné") = Some(days);
                                *shared.history_error.lock().expect("erreur empoisonnée") = None;
                            }
                            Err(e) => {
                                *shared.history_error.lock().expect("erreur empoisonnée") = Some(e);
                            }
                        }
                        match week {
                            Ok(w) => {
                                *shared.week.lock().expect("semaine empoisonnée") = Some(w);
                                *shared.week_error.lock().expect("erreur empoisonnée") = None;
                            }
                            Err(e) => {
                                *shared.week_error.lock().expect("erreur empoisonnée") = Some(e);
                            }
                        }
                        cx.notify();
                    });
                })
                .detach();
            }
            Tab::Activity => {
                if shared
                    .activity
                    .lock()
                    .expect("activité empoisonnée")
                    .is_some()
                {
                    return;
                }
                cx.spawn(async move |this, cx| {
                    let activity = cx
                        .background_executor()
                        .spawn(async move { client.fetch_activity() })
                        .await;
                    let _ = this.update(cx, |_, cx| {
                        match activity {
                            Ok(a) => {
                                *shared.activity.lock().expect("activité empoisonnée") = Some(a);
                                *shared.activity_error.lock().expect("erreur empoisonnée") = None;
                            }
                            Err(e) => {
                                *shared.activity_error.lock().expect("erreur empoisonnée") =
                                    Some(e);
                            }
                        }
                        cx.notify();
                    });
                })
                .detach();
            }
            _ => {}
        }
    }

    fn set_tab(&mut self, tab: Tab, cx: &mut Context<Self>) {
        *self.shared.tab.lock().expect("onglet empoisonné") = tab;
        self.load_tab_data(cx);
        cx.notify();
    }

    /// Sélectionne un jour du calendrier et charge son détail (donut,
    /// tokens, $). Pour aujourd'hui, les données sont déjà dans les
    /// stats : pas de requête réseau. Pour un jour passé, le détail est
    /// récupéré avec le même mécanisme que pour aujourd'hui
    /// (`fetch_day_usage`). Un clic sur un jour dont le chargement a
    /// échoué relance la récupération.
    fn select_day(&mut self, cx: &mut Context<Self>, date: String) {
        let changed = self
            .shared
            .selected_day
            .lock()
            .expect("jour empoisonné")
            .replace(date.clone())
            != Some(date.clone());
        if changed {
            *self.shared.day_usage.lock().expect("détail empoisonné") = None;
            *self
                .shared
                .day_usage_error
                .lock()
                .expect("erreur empoisonnée") = None;
        } else {
            // Même jour re-cliqué : une erreur précédente est effacée pour
            // permettre une nouvelle tentative.
            if self
                .shared
                .day_usage_error
                .lock()
                .expect("erreur empoisonnée")
                .as_ref()
                .is_some_and(|(d, _)| d == &date)
            {
                *self
                    .shared
                    .day_usage_error
                    .lock()
                    .expect("erreur empoisonnée") = None;
            }
        }
        self.load_day_detail(cx, date);
        cx.notify();
    }

    /// Charge le détail d'un jour, sauf s'il est déjà chargé ou en cours
    /// de chargement pour ce jour, ou si son chargement a échoué (la
    /// nouvelle tentative passe par `select_day`). Appelé depuis le rendu
    /// de l'Historique et depuis le clic sur une case : les gardes
    /// empêchent les chargements en boucle.
    fn load_day_detail(&self, cx: &mut Context<Self>, date: String) {
        if self
            .shared
            .day_usage
            .lock()
            .expect("détail empoisonné")
            .as_ref()
            .is_some_and(|(d, _)| d == &date)
        {
            return;
        }
        if self
            .shared
            .day_usage_loading
            .lock()
            .expect("chargement empoisonné")
            .as_ref()
            .is_some_and(|d| d == &date)
        {
            return;
        }
        if self
            .shared
            .day_usage_error
            .lock()
            .expect("erreur empoisonnée")
            .as_ref()
            .is_some_and(|(d, _)| d == &date)
        {
            return;
        }
        // Aujourd'hui : les données sont déjà dans les stats.
        if self.shared.stats_snapshot().today_date.as_deref() == Some(date.as_str()) {
            let today = self.shared.stats_snapshot().today;
            *self.shared.day_usage.lock().expect("détail empoisonné") = Some((date, today));
            return;
        }
        let Some(client) = self
            .shared
            .client
            .lock()
            .expect("client empoisonné")
            .clone()
        else {
            *self
                .shared
                .day_usage_error
                .lock()
                .expect("erreur empoisonnée") =
                Some((date, crate::state::UNCONFIGURED_ERROR.to_string()));
            return;
        };
        *self
            .shared
            .day_usage_loading
            .lock()
            .expect("chargement empoisonné") = Some(date.clone());
        let shared = self.shared.clone();
        cx.spawn(async move |this, cx| {
            let fetch_date = date.clone();
            let result = cx
                .background_executor()
                .spawn(async move { client.fetch_day_usage(&fetch_date) })
                .await;
            let _ = this.update(cx, |_, cx| {
                // Ne garde le résultat que si ce jour est toujours celui
                // en cours de chargement (l'utilisateur a pu cliquer
                // ailleurs entre-temps).
                let mut loading = shared
                    .day_usage_loading
                    .lock()
                    .expect("chargement empoisonné");
                if loading.as_deref() != Some(date.as_str()) {
                    return;
                }
                *loading = None;
                drop(loading);
                match result {
                    Ok(usage) => {
                        *shared.day_usage.lock().expect("détail empoisonné") =
                            Some((date.clone(), usage));
                        *shared.day_usage_error.lock().expect("erreur empoisonnée") = None;
                    }
                    Err(e) => {
                        *shared.day_usage_error.lock().expect("erreur empoisonnée") =
                            Some((date, e));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Enregistre le formulaire, avec la même validation que le formulaire
    /// Tauri (`ui/src/settings.rs`) : les champs invalides affichent un
    /// message au lieu d'être silencieusement remplacés par l'ancienne
    /// valeur. En cas de succès, le champ de clé est vidé (la clé n'est
    /// jamais relue) et un rafraîchissement est lancé si la source de
    /// données a changé.
    fn save_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let parse_u32 = |s: &str| s.trim().parse::<u32>();
        let refresh_secs = match parse_u32(&self.refresh_input.read(cx).value()) {
            Ok(v) => v,
            Err(_) => {
                *self.shared.settings_msg.lock().expect("message empoisonné") =
                    Some("La fréquence doit être un nombre entier de secondes".to_string());
                cx.notify();
                return;
            }
        };
        let (notify_info_percent, notify_critical_percent) = match (
            parse_u32(&self.notify_info_input.read(cx).value()),
            parse_u32(&self.notify_critical_input.read(cx).value()),
        ) {
            (Ok(info), Ok(critical)) => (info, critical),
            _ => {
                *self.shared.settings_msg.lock().expect("message empoisonné") =
                    Some("Les seuils de notification doivent être des nombres entiers".to_string());
                cx.notify();
                return;
            }
        };
        let spend_increase = match parse_increase_settings(
            self.increase_enabled,
            &self.increase_percent_input.read(cx).value(),
            &self.increase_min_input.read(cx).value(),
        ) {
            Ok(settings) => settings,
            Err(error) => {
                *self.shared.settings_msg.lock().expect("message empoisonné") =
                    Some(error.to_string());
                cx.notify();
                return;
            }
        };
        let input = SettingsInput {
            spend_increase,
            base_url: self.base_url_input.read(cx).value().to_string(),
            refresh_secs,
            api_key: {
                let v = self.api_key_input.read(cx).value().to_string();
                if v.trim().is_empty() {
                    None
                } else {
                    Some(v)
                }
            },
            clear_key: false,
            notifications_enabled: self.notif_enabled,
            notify_info_percent,
            notify_critical_percent,
        };
        match self.shared.store.save(input) {
            Ok(changed) => {
                if changed {
                    self.shared.set_client_from_settings();
                    self.shared.reset_tab_data();
                }
                // Recrée les champs depuis les valeurs enregistrées : le
                // champ de clé est ainsi vidé (la clé n'est jamais relue,
                // comme dans le formulaire Tauri).
                self.reset_inputs(window, cx);
                *self.shared.settings_msg.lock().expect("message empoisonné") =
                    Some("Paramètres enregistrés.".to_string());
                self.refresh_now(cx);
            }
            Err(e) => {
                *self.shared.settings_msg.lock().expect("message empoisonné") = Some(e);
            }
        }
        cx.notify();
    }

    /// « Annuler » : dans Tauri, Paramètres est une modale et Annuler la
    /// ferme ; en GPUI c'est un onglet, donc Annuler réinitialise les
    /// champs aux valeurs enregistrées (et revient à Consommation).
    fn reset_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.reset_inputs(window, cx);
        *self.shared.settings_msg.lock().expect("message empoisonné") = None;
        self.set_tab(Tab::Usage, cx);
    }

    fn clear_key(&mut self, cx: &mut Context<Self>) {
        let current = self.shared.store.get();
        let input = SettingsInput {
            spend_increase: current.spend_increase,
            base_url: current.base_url.clone(),
            refresh_secs: current.refresh_secs,
            api_key: None,
            clear_key: true,
            notifications_enabled: current.notifications_enabled,
            notify_info_percent: current.notify_info_percent,
            notify_critical_percent: current.notify_critical_percent,
        };
        match self.shared.store.save(input) {
            Ok(_) => {
                self.shared.set_client_from_settings();
                *self.shared.settings_msg.lock().expect("message empoisonné") =
                    Some("Clé API supprimée du Trousseau.".to_string());
            }
            Err(e) => {
                *self.shared.settings_msg.lock().expect("message empoisonné") = Some(e);
            }
        }
        cx.notify();
    }

    /// Ligne « libellé … valeur », comme `.bar-head` / `.val` dans
    /// `ui/style.css` : le libellé se tronque avec une ellipse quand il est
    /// trop long, la valeur garde sa largeur et reste alignée à droite —
    /// elle n'est jamais coupée ni collée au texte.
    fn row(label: &str, value: String) -> impl IntoElement {
        div()
            .flex()
            .justify_between()
            .items_center()
            .gap_2()
            .w_full()
            .child(
                div()
                    .flex_1()
                    .overflow_hidden()
                    .child(div().truncate().child(label.to_string())),
            )
            .child(
                div()
                    .flex_none()
                    .child(value)
                    .font_weight(FontWeight::SEMIBOLD),
            )
    }

    /// Titre de section, comme `h2` dans `ui/style.css` : petit, en
    /// majuscules, couleur secondaire.
    fn section_title(label: &str) -> impl IntoElement {
        div()
            .text_xs()
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(rgb(0x8e8e93))
            .child(label.to_uppercase())
    }

    /// Carte de section, comme `.card` dans `ui/style.css` : fond clair
    /// translucide, bordure fine, coins arrondis.
    fn card() -> Div {
        div()
            .flex()
            .flex_col()
            .gap_2()
            .p_4()
            .rounded(px(16.0))
            .bg(rgba(0xffffff12))
            .border_1()
            .border_color(rgba(0xffffff24))
    }

    /// Bouton secondaire sombre, comme `.actions button` dans
    /// `ui/style.css`. (Le `Button` gpui-kit par défaut rend une pastille
    /// claire, incohérente avec le thème sombre du panneau.)
    fn dark_button(
        &self,
        id: &'static str,
        label: &str,
        cx: &mut Context<Self>,
        on_click: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> impl IntoElement {
        div()
            .id(id)
            .flex()
            .items_center()
            .justify_center()
            .px(px(12.0))
            .py(px(6.0))
            .rounded(px(8.0))
            .bg(rgba(0xffffff14))
            .border_1()
            .border_color(rgba(0xffffff2e))
            .text_color(rgb(0xf5f5f7))
            .child(label.to_string())
            .on_click(cx.listener(move |this, _, window, cx| on_click(this, window, cx)))
    }

    /// Bouton secondaire désactivé (texte grisé, sans action) : par
    /// exemple « Supprimer la clé » quand aucune clé n'est enregistrée.
    fn dark_button_disabled(id: &'static str, label: &str) -> impl IntoElement {
        div()
            .id(id)
            .flex()
            .items_center()
            .justify_center()
            .px(px(12.0))
            .py(px(6.0))
            .rounded(px(8.0))
            .bg(rgba(0xffffff0a))
            .border_1()
            .border_color(rgba(0xffffff14))
            .text_color(rgb(0x8e8e93))
            .child(label.to_string())
    }

    /// Case à cocher du formulaire, comme `.check` dans `ui/style.css`.
    /// (Le `Checkbox` gpui-kit ne peut pas muter la vue depuis son
    /// `on_click` — il ne reçoit ni l'entité ni la fenêtre — donc la case
    /// est un `div` cliquable comme les onglets et les boutons sombres.)
    fn check_row(
        &self,
        id: &'static str,
        label: &str,
        checked: bool,
        cx: &mut Context<Self>,
        on_toggle: impl Fn(&mut Self, &mut Context<Self>) + 'static,
    ) -> impl IntoElement {
        div()
            .id(id)
            .flex()
            .items_center()
            .gap_2()
            .child(
                div()
                    .w(px(18.0))
                    .h(px(18.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(4.0))
                    .border_1()
                    .border_color(if checked {
                        rgb(0x7c5cff)
                    } else {
                        rgba(0xffffff40)
                    })
                    .bg(if checked {
                        rgb(0x7c5cff)
                    } else {
                        rgba(0x00000000)
                    })
                    .text_color(rgb(0xffffff))
                    .child(if checked { "✓" } else { "" }),
            )
            .child(div().child(label.to_string()))
            .on_click(cx.listener(move |this, _, _, cx| on_toggle(this, cx)))
    }

    /// Onglet du contrôle segmenté, comme `.tabs button` dans
    /// `ui/style.css` : fond discret quand il est inactif, fond clair et
    /// texte blanc semi-gras quand il est actif. (Le `Button` gpui-kit
    /// rendait l'onglet actif en simple texte et les inactifs en pastilles
    /// claires — l'inverse de l'attendu.)
    fn tab_button(
        &self,
        tab: Tab,
        label: &'static str,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let active = *self.shared.tab.lock().expect("onglet empoisonné") == tab;
        div()
            .id(format!("tab-{label}"))
            .flex_1()
            .flex()
            .justify_center()
            .items_center()
            .py(px(6.0))
            .px(px(4.0))
            .rounded(px(8.0))
            .bg(if active {
                rgba(0xffffff2e)
            } else {
                rgba(0x00000000)
            })
            .text_color(if active { rgb(0xffffff) } else { rgb(0xaeaeb2) })
            .child(
                div()
                    .font_weight(if active {
                        FontWeight::SEMIBOLD
                    } else {
                        FontWeight::NORMAL
                    })
                    .child(label),
            )
            .on_click(cx.listener(move |this, _, _, cx| this.set_tab(tab, cx)))
    }

    /// Barre horizontale, comme `Bars` dans `ui/src/chart.rs` : libellé
    /// déjà formaté (montant, tokens…), largeur relative au maximum, donc
    /// relative à la piste — jamais une largeur fixe en pixels.
    fn bar_row(name: &str, label: String, value: f64, max: f64, color: u32) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(Self::row(name, label))
            .child(
                div()
                    .w_full()
                    .h(px(8.0))
                    .bg(rgb(0x2a2a35))
                    .rounded_full()
                    .overflow_hidden()
                    .child(
                        div()
                            .h(px(8.0))
                            .w(relative(bar_fill_fraction(value, max)))
                            .bg(rgb(color))
                            .rounded_full(),
                    ),
            )
    }

    /// Barre de dépense par modèle, comme `Bars` dans `ui/src/chart.rs`.
    fn spend_bar(name: &str, value: f64, max: f64, color: u32) -> impl IntoElement {
        Self::bar_row(name, format!("${:.2}", value), value, max, color)
    }

    /// Point d'un cercle (angles en degrés, 0° = est, sens horaire,
    /// axe y vers le bas — comme en SVG).
    fn circle_point(center: Point<Pixels>, radius: f32, angle_deg: f64) -> Point<Pixels> {
        let angle = angle_deg.to_radians() as f32;
        point(
            center.x + px(radius * angle.cos()),
            center.y + px(radius * angle.sin()),
        )
    }

    /// Chemin d'arc de cercle, tracé au trait (`stroke`) : un segment du
    /// donut. `None` si le chemin ne peut pas être construit.
    fn arc_path(
        center: Point<Pixels>,
        radius: f32,
        start_deg: f64,
        end_deg: f64,
        width: f32,
    ) -> Option<Path> {
        let sweep = end_deg - start_deg;
        if sweep <= 0.0 {
            return None;
        }
        let mut builder = PathBuilder::stroke(px(width));
        let radii = point(px(radius), px(radius));
        if sweep >= 359.9 {
            // Cercle presque complet : deux demi-cercles (un seul arc de
            // 360° ne se construit pas).
            builder.move_to(Self::circle_point(center, radius, 0.0));
            builder.arc_to(
                radii,
                px(0.0),
                false,
                true,
                Self::circle_point(center, radius, 180.0),
            );
            builder.arc_to(
                radii,
                px(0.0),
                false,
                true,
                Self::circle_point(center, radius, 360.0),
            );
        } else {
            builder.move_to(Self::circle_point(center, radius, start_deg));
            builder.arc_to(
                radii,
                px(0.0),
                sweep > 180.0,
                true,
                Self::circle_point(center, radius, end_deg),
            );
        }
        builder.build().ok()
    }

    /// Chemin du cercle complet (anneau de fond du donut).
    fn circle_path(center: Point<Pixels>, radius: f32, width: f32) -> Option<Path> {
        Self::arc_path(center, radius, 0.0, 360.0, width)
    }

    /// Donut des tokens par modèle, comme `Donut` dans `ui/src/chart.rs`
    /// (SVG 120×120, rayon 42, épaisseur 14, rotation -90°). GPUI n'a
    /// pas de SVG : le donut est dessiné au canvas GPUI, avec la même
    /// géométrie (`donut.rs`), et le total au centre est une superposition
    /// de `div` (le texte reste dans le pipeline normal). `size_px` est
    /// le côté affiché (112 px dans Consommation, 96 px dans le détail
    /// d'un jour — `.donut` et `.day-recap .donut` dans `ui/style.css`).
    fn donut_chart(values: &[f64], size_px: f32) -> impl IntoElement {
        let segments = donut_segments(values);
        let total = donut_total(values);
        let scale = size_px / 120.0;
        let radius = 42.0 * scale;
        let width = 14.0 * scale;
        let center = point(px(size_px / 2.0), px(size_px / 2.0));
        div()
            .relative()
            .size(px(size_px))
            .flex_none()
            .child(canvas(
                |_, _, _| (),
                move |_, _, window, _| {
                    if let Some(ring) = Self::circle_path(center, radius, width) {
                        window.paint_path(ring, rgba(0xffffff1f));
                    }
                    for segment in &segments {
                        if let Some(path) = Self::arc_path(
                            center,
                            radius,
                            segment.start_deg,
                            segment.end_deg,
                            width,
                        ) {
                            window.paint_path(path, rgb(segment.color));
                        }
                    }
                },
            ))
            .child(
                div()
                    .absolute()
                    .top(px(0.0))
                    .left(px(0.0))
                    .size(px(size_px))
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .child(
                        div()
                            .text_lg()
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(0xf2f2f7))
                            .child(fmt_tokens(total as u64)),
                    )
                    .child(div().text_xs().text_color(rgb(0x8e8e93)).child("tokens")),
            )
    }

    /// Détail d'une journée (`DailyBreakdown` dans `ui/src/daily_view.rs`) :
    /// donut + gros total $ du jour + tokens + répartition entrée / sortie,
    /// puis barres « Tokens par modèle » et « $ par modèle ». Utilisé par
    /// l'onglet Consommation (aujourd'hui) et par le détail du jour
    /// sélectionné dans l'Historique. `usage` est trié par tokens
    /// décroissants (`aggregate_today`) ; les barres de $ sont triées par
    /// montant décroissant, comme dans l'original.
    fn day_breakdown(usage: &[ModelUsage], donut_size: f32) -> impl IntoElement {
        let total_spend: f64 = usage.iter().map(|m| m.spend).sum();
        let total_tokens: u64 = usage.iter().map(|m| m.total_tokens).sum();
        let prompt: u64 = usage.iter().map(|m| m.prompt_tokens).sum();
        let completion: u64 = usage.iter().map(|m| m.completion_tokens).sum();
        let (prompt_frac, completion_frac) = split_fractions(prompt, completion);
        let token_values: Vec<f64> = usage
            .iter()
            .filter(|m| m.total_tokens > 0)
            .map(|m| m.total_tokens as f64)
            .collect();
        let mut spend_rows: Vec<&ModelUsage> = usage.iter().filter(|m| m.spend > 0.0).collect();
        spend_rows.sort_by(|a, b| b.spend.total_cmp(&a.spend));
        let max_tokens = token_values.iter().fold(0.0_f64, |a, b| a.max(*b));
        let max_spend = spend_rows.first().map(|m| m.spend).unwrap_or(0.0);
        let mut token_bars = div().flex().flex_col().gap_2();
        for (i, model) in usage.iter().filter(|m| m.total_tokens > 0).enumerate() {
            token_bars = token_bars.child(Self::bar_row(
                &model.model,
                fmt_tokens(model.total_tokens),
                model.total_tokens as f64,
                max_tokens,
                BAR_COLORS[i % BAR_COLORS.len()],
            ));
        }
        let mut spend_bars = div().flex().flex_col().gap_2();
        for (i, model) in spend_rows.iter().enumerate() {
            spend_bars = spend_bars.child(Self::spend_bar(
                &model.model,
                model.spend,
                max_spend,
                BAR_COLORS[i % BAR_COLORS.len()],
            ));
        }
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .flex()
                    .gap_3()
                    .items_center()
                    .child(Self::donut_chart(&token_values, donut_size))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .text_2xl()
                                    .font_weight(FontWeight::BOLD)
                                    .child(format!("${total_spend:.2}")),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(rgb(0x9a9aad))
                                    .child(format!("{} tokens", fmt_tokens(total_tokens))),
                            )
                            .child(
                                div()
                                    .flex()
                                    .w_full()
                                    .h(px(8.0))
                                    .rounded_full()
                                    .overflow_hidden()
                                    .bg(rgb(0x2a2a35))
                                    .child(
                                        div()
                                            .flex_shrink_0()
                                            .h(px(8.0))
                                            .w(relative(prompt_frac))
                                            .bg(rgb(PROMPT_COLOR)),
                                    )
                                    .child(
                                        div()
                                            .flex_shrink_0()
                                            .h(px(8.0))
                                            .w(relative(completion_frac))
                                            .bg(rgb(COMPLETION_COLOR)),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .gap_3()
                                    .text_sm()
                                    .text_color(rgb(0x9a9aad))
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap_1()
                                            .child(
                                                div()
                                                    .w(px(7.0))
                                                    .h(px(7.0))
                                                    .rounded_full()
                                                    .bg(rgb(PROMPT_COLOR)),
                                            )
                                            .child(format!("Entrée {}", fmt_tokens(prompt))),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap_1()
                                            .child(
                                                div()
                                                    .w(px(7.0))
                                                    .h(px(7.0))
                                                    .rounded_full()
                                                    .bg(rgb(COMPLETION_COLOR)),
                                            )
                                            .child(format!("sortie {}", fmt_tokens(completion))),
                                    ),
                            ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(Self::section_title("Tokens par modèle"))
                    .child(token_bars),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(Self::section_title("$ par modèle"))
                    .child(spend_bars),
            )
    }

    fn render_usage(&self, cx: &mut Context<Self>) -> AnyElement {
        let stats = self.shared.stats_snapshot();
        let refreshing = *self
            .shared
            .refreshing
            .lock()
            .expect("refreshing empoisonné");
        let today = Self::day_breakdown(&stats.today, 112.0);
        let mut today_card = Self::card().child(Self::section_title("Aujourd'hui"));
        if stats.today.is_empty() {
            // Données chargées mais journée vide = vraiment $0 aujourd'hui ;
            // jamais chargées = configuration ou réseau à vérifier.
            let message = if stats.updated_at.is_some() {
                "Aucune consommation aujourd’hui."
            } else {
                "Données non chargées — vérifiez l’endpoint et la clé API dans Paramètres."
            };
            today_card = today_card.child(div().text_color(rgb(0x9a9aad)).child(message));
        } else {
            today_card = today_card.child(today);
        }
        // Barres de dépenses par modèle sur la période, triées par montant.
        let mut totals: Vec<_> = stats
            .models_total
            .iter()
            .filter(|m| m.spend > 0.0)
            .collect();
        totals.sort_by(|a, b| b.spend.total_cmp(&a.spend));
        let max_total = totals.first().map(|m| m.spend).unwrap_or(0.0);
        let mut bars = div().flex().flex_col().gap_2();
        for (i, model) in totals.iter().enumerate() {
            bars = bars.child(Self::spend_bar(
                &model.model,
                model.spend,
                max_total,
                BAR_COLORS[i % BAR_COLORS.len()],
            ));
        }
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(today_card)
            .child(
                Self::card()
                    .child(Self::section_title("Coût de la période par modèle"))
                    .child(bars)
                    .child(div().text_color(rgb(0x9a9aad)).text_sm().child(
                        "Les modèles sans prix dans LiteLLM apparaissent à $0 et sont masqués.",
                    )),
            )
            .child(self.dark_button(
                "refresh-usage",
                if refreshing {
                    "Actualisation…"
                } else {
                    "Rafraîchir"
                },
                cx,
                |this, _, cx| this.refresh_now(cx),
            ))
            .into_any_element()
    }

    fn render_history(&self, cx: &mut Context<Self>) -> AnyElement {
        let stats = self.shared.stats_snapshot();
        let history = self
            .shared
            .history
            .lock()
            .expect("historique empoisonné")
            .clone();
        let history_error = self
            .shared
            .history_error
            .lock()
            .expect("erreur empoisonnée")
            .clone();
        let week = self
            .shared
            .week
            .lock()
            .expect("semaine empoisonnée")
            .clone();
        let week_error = self
            .shared
            .week_error
            .lock()
            .expect("erreur empoisonnée")
            .clone();
        let selected = self
            .shared
            .selected_day
            .lock()
            .expect("jour empoisonné")
            .clone();
        let mut content = div().flex().flex_col().gap_3();
        if let Some(error) = history_error {
            content = content.child(div().text_color(rgb(0xff6b6b)).child(error));
        }
        match history {
            None => {
                content = content.child(div().child("Chargement de l’historique…"));
            }
            Some(days) => {
                let max = days.iter().filter_map(|d| d.spend).fold(0.0, f64::max);
                let total = calendar_total(&days);
                let offset = days.first().map(|d| weekday_offset(&d.date)).unwrap_or(0);
                let layout = calendar_cells(days.len(), offset);
                let today_date = days.last().map(|d| d.date.clone());
                // Calendrier façon GitHub (`HistoryCalendar` dans
                // `ui/src/history.rs`) : 7 lignes (Lun..Dim), une colonne
                // par semaine, cases colorées selon la dépense.
                let weekdays = ["Lun", "Mar", "Mer", "Jeu", "Ven", "Sam", "Dim"];
                let mut grid = div().flex().flex_col().gap_1();
                for (weekday, label) in weekdays.iter().enumerate() {
                    let mut row = div().flex().gap_1().items_center();
                    row = row.child(
                        div()
                            .w(px(28.0))
                            .text_sm()
                            .text_color(rgb(0x9a9aad))
                            .child(*label),
                    );
                    let mut col = weekday;
                    while col < layout.len() {
                        match layout[col] {
                            Some(idx) => {
                                let day = &days[idx];
                                let is_today = Some(&day.date) == today_date.as_ref();
                                let is_selected = selected.as_deref() == Some(day.date.as_str());
                                let date = day.date.clone();
                                let mut cell = div()
                                    .w(px(28.0))
                                    .h(px(28.0))
                                    .rounded(px(5.0))
                                    .bg(rgb(cell_color(day.spend, max)));
                                if is_today {
                                    cell = cell.border_2().border_color(rgb(0xf5f5f7));
                                } else if is_selected {
                                    cell = cell.border_2().border_color(rgb(0xaeaeb2));
                                }
                                let cell = cell.id(format!("history-day-{}", day.date)).on_click(
                                    cx.listener(move |this, _, _, cx| {
                                        this.select_day(cx, date.clone())
                                    }),
                                );
                                row = row.child(cell);
                            }
                            None => {
                                row = row.child(div().w(px(28.0)).h(px(28.0)));
                            }
                        }
                        col += 7;
                    }
                    grid = grid.child(row);
                }
                let detail_day = selected
                    .as_ref()
                    .and_then(|date| days.iter().find(|d| &d.date == date))
                    .or_else(|| days.last());
                let detail = detail_day
                    .map(|d| day_label(&d.date, d.spend, Some(&d.date) == today_date.as_ref()))
                    .unwrap_or_default();
                let mut legend = div().flex().gap_1().items_center().text_sm().child("Moins");
                for level in 0..5u8 {
                    legend = legend.child(
                        div()
                            .w(px(14.0))
                            .h(px(14.0))
                            .rounded(px(3.0))
                            .bg(rgb(crate::history::LEVEL_COLORS[level as usize])),
                    );
                }
                legend = legend
                    .child("Plus")
                    .child(
                        div()
                            .w(px(14.0))
                            .h(px(14.0))
                            .rounded(px(3.0))
                            .bg(rgb(crate::history::UNKNOWN_COLOR)),
                    )
                    .child("Inconnu");
                content = content.child(
                    Self::card()
                        .child(Self::section_title("Dépenses sur 30 jours"))
                        .child(
                            div()
                                .text_sm()
                                .text_color(rgb(0x9a9aad))
                                .child("Jours UTC · cliquez sur une case pour le détail."),
                        )
                        .child(div().text_sm().child(format!(
                            "≈ ${:.2} · {} jours",
                            total,
                            days.len()
                        )))
                        .child(grid)
                        .child(legend)
                        .child(div().text_sm().child(detail)),
                );
                // Détail du jour sélectionné (`DailyBreakdown` dans
                // `ui/src/history.rs`) : donut, tokens et $ par modèle.
                // Le détail d'un jour passé est récupéré avec le même
                // mécanisme que pour aujourd'hui ; pour aujourd'hui il
                // vient directement des stats.
                if let Some(day) = detail_day {
                    let date = day.date.clone();
                    let known_spend = day.spend;
                    let loading = self
                        .shared
                        .day_usage_loading
                        .lock()
                        .expect("chargement empoisonné")
                        .as_deref()
                        == Some(date.as_str());
                    let error = self
                        .shared
                        .day_usage_error
                        .lock()
                        .expect("erreur empoisonnée")
                        .clone()
                        .filter(|(d, _)| d == &date)
                        .map(|(_, e)| e);
                    let usage = self
                        .shared
                        .day_usage
                        .lock()
                        .expect("détail empoisonné")
                        .clone()
                        .filter(|(d, _)| d == &date)
                        .map(|(_, u)| u);
                    let mut recap =
                        Self::card().child(Self::section_title(&format!("Consommation · {date}")));
                    if loading {
                        recap = recap.child(
                            div()
                                .text_color(rgb(0x9a9aad))
                                .child("Chargement des détails de tokens…"),
                        );
                    } else if let Some(error) = error {
                        recap = recap.child(div().text_color(rgb(0xff6b6b)).child(error));
                        if let Some(spend) = known_spend {
                            recap = recap.child(div().text_color(rgb(0x9a9aad)).child(format!(
                                "Total connu : ${spend:.2} (détails indisponibles)."
                            )));
                        }
                    } else if let Some(usage) = usage {
                        if usage.is_empty() {
                            recap = recap.child(
                                div()
                                    .text_color(rgb(0x9a9aad))
                                    .child("Aucune consommation retournée pour cette journée."),
                            );
                        } else {
                            recap = recap.child(Self::day_breakdown(&usage, 96.0));
                        }
                    } else {
                        // Pas encore chargé pour ce jour : lance la
                        // récupération (protégée par les gardes de
                        // `load_day_detail`, donc pas de boucle).
                        self.load_day_detail(cx, date);
                        recap = recap.child(
                            div()
                                .text_color(rgb(0x9a9aad))
                                .child("Chargement des détails de tokens…"),
                        );
                    }
                    content = content.child(recap);
                }
            }
        }
        if let Some(week) = week {
            let max_week = week.days.iter().map(|d| d.spend).fold(0.0, f64::max);
            let (today, yesterday, delta) = today_vs_yesterday(&week.days);
            // Projection de fin de période (`WeekTab`).
            let projection =
                match week.projection {
                    Some(p) => {
                        let pct = stats.max_budget.filter(|b| *b > 0.0).map(|b| p / b * 100.0);
                        let caption = match pct {
                            Some(pct) => format!("au rythme actuel, soit {pct:.0} % du budget"),
                            None => "au rythme actuel".to_string(),
                        };
                        let [r, g, b] = pct.map(budget_color).unwrap_or([0xf2, 0xf2, 0xf5]);
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(Self::section_title("Projection de fin de période"))
                            .child(
                                div()
                                    .text_2xl()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(rgb(((r as u32) << 16)
                                        | ((g as u32) << 8)
                                        | (b as u32)))
                                    .child(format!("${p:.2}")),
                            )
                            .child(div().text_sm().text_color(rgb(0x9a9aad)).child(caption))
                    }
                    None => div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(Self::section_title("Projection de fin de période"))
                        .child(div().text_sm().text_color(rgb(0x9a9aad)).child(
                            "Pas assez de recul pour projeter (moins de 6 h dans la période).",
                        )),
                };
            // Aujourd'hui vs hier.
            let delta_view = match delta {
                Some(d) if d > 0.0 => div()
                    .text_color(rgb(0xff6b6b))
                    .child(format!("▲ {:.0} %", d.abs())),
                Some(d) => div()
                    .text_color(rgb(0x30d158))
                    .child(format!("▼ {:.0} %", d.abs())),
                None => div(),
            };
            let compare = div()
                .flex()
                .flex_col()
                .gap_1()
                .child(Self::section_title("Aujourd’hui vs hier"))
                .child(
                    div()
                        .flex()
                        .gap_4()
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .child(div().text_sm().text_color(rgb(0x9a9aad)).child("Hier"))
                                .child(
                                    div().text_2xl().font_weight(FontWeight::BOLD).child(
                                        yesterday
                                            .map(|y| format!("${y:.2}"))
                                            .unwrap_or_else(|| "—".to_string()),
                                    ),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .text_sm()
                                        .text_color(rgb(0x9a9aad))
                                        .child("Aujourd’hui"),
                                )
                                .child(
                                    div()
                                        .text_2xl()
                                        .font_weight(FontWeight::BOLD)
                                        .child(format!("${today:.2}")),
                                ),
                        )
                        .child(delta_view),
                )
                .child(
                    div()
                        .text_sm()
                        .text_color(rgb(0x9a9aad))
                        .child("Jours en UTC."),
                );
            // Évolution sur la période (`Columns`).
            let mut cols = div().flex().items_end().gap_1().h(px(80.0)).w_full();
            for (i, d) in week.days.iter().enumerate() {
                let height = column_height_pct(d.spend, max_week);
                let is_today = i + 1 == week.days.len();
                cols = cols.child(
                    div()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .justify_end()
                        .h_full()
                        .child(
                            div()
                                .w_full()
                                .h(px((80.0 * height / 100.0) as f32))
                                .bg(rgb(if is_today {
                                    COLUMN_TODAY_COLOR
                                } else {
                                    COLUMN_COLOR
                                }))
                                .rounded(px(2.0)),
                        ),
                );
            }
            let mut labels = div().flex().gap_1().w_full();
            for d in &week.days {
                labels = labels.child(
                    div()
                        .flex_1()
                        .text_xs()
                        .text_center()
                        .text_color(rgb(0x9a9aad))
                        .child(d.date.get(8..10).unwrap_or("").to_string()),
                );
            }
            let columns = div()
                .flex()
                .flex_col()
                .gap_1()
                .child(Self::section_title("Évolution sur la période"))
                .child(cols)
                .child(labels);
            content = content
                .child(Self::section_title("Semaine (période en cours)"))
                .child(Self::card().child(projection))
                .child(Self::card().child(compare))
                .child(Self::card().child(columns));
        }
        if let Some(error) = week_error {
            content = content.child(div().text_color(rgb(0xff6b6b)).child(error));
        }
        content.into_any_element()
    }

    /// Cellule d'un tableau (`.models` dans `ui/style.css`) : largeur
    /// fixe alignée à droite, ou flexible (nom du modèle, tronqué).
    fn table_cell(text: &str, width: Option<f32>, color: Option<u32>) -> impl IntoElement {
        let mut cell = div().text_sm();
        if let Some(w) = width {
            cell = cell.w(px(w)).flex_none().text_right();
        } else {
            cell = cell.flex_1().truncate();
        }
        if let Some(c) = color {
            cell = cell.text_color(rgb(c));
        }
        cell.child(text.to_string())
    }

    /// Indicateur de la grille KPI (`.kpi` dans `ui/style.css`) : valeur
    /// 17 px en gras, libellé et sous-ligne en secondaire.
    fn kpi(
        label: &str,
        value: String,
        sub: Option<String>,
        value_color: Option<u32>,
    ) -> impl IntoElement {
        let mut value_div = div().text_lg().font_weight(FontWeight::BOLD).child(value);
        if let Some(c) = value_color {
            value_div = value_div.text_color(rgb(c));
        }
        let mut cell = div()
            .flex()
            .flex_col()
            .gap_1()
            .bg(rgba(0xffffff0d))
            .rounded(px(10.0))
            .p(px(9.0))
            .child(
                div()
                    .text_sm()
                    .text_color(rgb(0x9a9aad))
                    .child(label.to_string()),
            )
            .child(value_div);
        if let Some(sub) = sub {
            cell = cell.child(div().text_sm().text_color(rgb(0x9a9aad)).child(sub));
        }
        cell
    }

    fn render_activity(&self) -> AnyElement {
        let activity = self
            .shared
            .activity
            .lock()
            .expect("activité empoisonnée")
            .clone();
        let activity_error = self
            .shared
            .activity_error
            .lock()
            .expect("erreur empoisonnée")
            .clone();
        let mut content = div().flex().flex_col().gap_3();
        if let Some(error) = activity_error {
            content = content.child(div().text_color(rgb(0xff6b6b)).child(error));
        }
        match activity {
            None => {
                content = content.child(div().child("Chargement de l’activité…"));
            }
            Some(activity) => {
                // « Aujourd'hui en un coup d'œil » (`ActivityTab` dans
                // `ui/src/details.rs`) : grille KPI 2 lignes × 3.
                let error_pct = error_pct(activity.requests, activity.errors);
                let error_sub = if activity.errors > 0 {
                    Some(format!(
                        "{} échec{}",
                        activity.errors,
                        if activity.errors > 1 { "s" } else { "" }
                    ))
                } else {
                    None
                };
                let latency_sub = activity.ttft_p50_ms.map(|ttft| {
                    format!(
                        "p95 {} · 1er token {}",
                        fmt_ms(activity.latency_p95_ms),
                        fmt_ms(Some(ttft))
                    )
                });
                let kpis = div()
                    .grid()
                    .grid_cols(3)
                    .gap_2()
                    .child(Self::kpi(
                        "Requêtes",
                        activity.requests.to_string(),
                        None,
                        None,
                    ))
                    .child(Self::kpi(
                        "Coût moyen / req",
                        fmt_cost(activity.avg_cost),
                        None,
                        None,
                    ))
                    .child(Self::kpi(
                        "Tokens moyens / req",
                        format!("{:.0}", activity.avg_tokens),
                        None,
                        None,
                    ))
                    .child(Self::kpi(
                        "Taux d'erreur",
                        format!("{error_pct:.1} %"),
                        error_sub,
                        error_color(error_pct),
                    ))
                    .child(Self::kpi(
                        "Cache de réponses LiteLLM",
                        cache_rate_label(activity.cache_rate),
                        None,
                        None,
                    ))
                    .child(Self::kpi(
                        "Latence p50 / p95",
                        format!(
                            "{} / {}",
                            fmt_ms(activity.latency_p50_ms),
                            fmt_ms(activity.latency_p95_ms)
                        ),
                        latency_sub,
                        None,
                    ));
                content = content.child(
                    Self::card()
                        .child(Self::section_title("Aujourd'hui en un coup d'œil"))
                        .child(kpis),
                );
                // « Cache de prompts · Aujourd'hui » (`PromptCacheCard`).
                let cache = &activity.prompt_cache;
                let cache_rate = cache.rate();
                let cache_frac = cache_rate.unwrap_or(0.0) as f32;
                let mut cache_card = Self::card()
                    .child(Self::section_title("Cache de prompts · Aujourd'hui"))
                    .child(
                        div()
                            .text_sm()
                            .text_color(rgb(0x9a9aad))
                            .child(prompt_cache_message(cache)),
                    )
                    .child(
                        div()
                            .grid()
                            .grid_cols(2)
                            .gap_2()
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .child(
                                        div()
                                            .text_lg()
                                            .font_weight(FontWeight::BOLD)
                                            .child(fmt_tokens(cache.cached_tokens)),
                                    )
                                    .child(
                                        div()
                                            .text_sm()
                                            .text_color(rgb(0x9a9aad))
                                            .child("Tokens réutilisés"),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .child(
                                        div()
                                            .text_lg()
                                            .font_weight(FontWeight::BOLD)
                                            .child(prompt_cache_rate(cache)),
                                    )
                                    .child(
                                        div()
                                            .text_sm()
                                            .text_color(rgb(0x9a9aad))
                                            .child("Part réutilisée"),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .w_full()
                            .h(px(8.0))
                            .bg(rgb(0x2a2a35))
                            .rounded_full()
                            .overflow_hidden()
                            .child(
                                div()
                                    .h(px(8.0))
                                    .w(relative(cache_frac))
                                    .bg(rgb(0xb49cff))
                                    .rounded_full(),
                            ),
                    )
                    .child(div().text_sm().text_color(rgb(0x9a9aad)).child(format!(
                        "Données disponibles pour {} requêtes sur {}.",
                        cache.eligible_requests, cache.reported_requests
                    )));
                let cache_models = sorted_prompt_cache_models(&activity.per_model);
                if !cache_models.is_empty() {
                    let mut rows = div().flex().flex_col();
                    rows = rows.child(
                        div()
                            .flex()
                            .gap_2()
                            .text_sm()
                            .text_color(rgb(0x9a9aad))
                            .child(Self::table_cell("Modèle", None, None))
                            .child(Self::table_cell("Réutilisés", Some(80.0), None))
                            .child(Self::table_cell("Part", Some(48.0), None))
                            .child(Self::table_cell("Requêtes renseignées", Some(64.0), None)),
                    );
                    for (i, model) in cache_models.iter().enumerate() {
                        if i > 0 {
                            rows = rows.child(div().h(px(1.0)).w_full().bg(rgba(0xffffff14)));
                        }
                        rows = rows.child(
                            div()
                                .flex()
                                .gap_2()
                                .child(Self::table_cell(&model.model, None, None))
                                .child(Self::table_cell(
                                    &fmt_tokens(model.prompt_cache.cached_tokens),
                                    Some(80.0),
                                    None,
                                ))
                                .child(Self::table_cell(
                                    &prompt_cache_rate(&model.prompt_cache),
                                    Some(48.0),
                                    None,
                                ))
                                .child(Self::table_cell(
                                    &model.prompt_cache.eligible_requests.to_string(),
                                    Some(64.0),
                                    None,
                                )),
                        );
                    }
                    cache_card = cache_card.child(rows);
                }
                cache_card = cache_card.child(div().text_sm().text_color(rgb(0x9a9aad)).child(
                    "Seuls les modèles qui prennent en charge le cache de prompts \
                             sont comptés ; les requêtes sans données de cache sont exclues.",
                ));
                content = content.child(cache_card);
                // « Par modèle » : tableau, pas des lignes simples.
                let mut model_rows = div().flex().flex_col();
                model_rows = model_rows.child(
                    div()
                        .flex()
                        .gap_2()
                        .text_sm()
                        .text_color(rgb(0x9a9aad))
                        .child(Self::table_cell("Modèle", None, None))
                        .child(Self::table_cell("req", Some(44.0), None))
                        .child(Self::table_cell("$/req", Some(64.0), None))
                        .child(Self::table_cell("p50", Some(56.0), None))
                        .child(Self::table_cell("p95", Some(56.0), None))
                        .child(Self::table_cell("err", Some(32.0), None)),
                );
                for (i, model) in activity.per_model.iter().enumerate() {
                    if i > 0 {
                        model_rows =
                            model_rows.child(div().h(px(1.0)).w_full().bg(rgba(0xffffff14)));
                    }
                    model_rows = model_rows.child(
                        div()
                            .flex()
                            .gap_2()
                            .child(Self::table_cell(&model.model, None, None))
                            .child(Self::table_cell(
                                &model.requests.to_string(),
                                Some(44.0),
                                None,
                            ))
                            .child(Self::table_cell(
                                &fmt_cost(model.avg_cost),
                                Some(64.0),
                                None,
                            ))
                            .child(Self::table_cell(
                                &fmt_ms(model.latency_p50_ms),
                                Some(56.0),
                                None,
                            ))
                            .child(Self::table_cell(
                                &fmt_ms(model.latency_p95_ms),
                                Some(56.0),
                                None,
                            ))
                            .child(Self::table_cell(
                                &model.errors.to_string(),
                                Some(32.0),
                                if model.errors > 0 {
                                    Some(0xff6961)
                                } else {
                                    None
                                },
                            )),
                    );
                }
                content = content.child(
                    Self::card()
                        .child(Self::section_title("Par modèle"))
                        .child(model_rows),
                );
                // « Rythme horaire (requêtes) » : histogramme `Columns`
                // compact (24 barres). Le survol de l'original (détail au
                // passage de la souris) n'est pas porté : les barres, oui.
                let max_hourly = activity
                    .hourly
                    .iter()
                    .map(|b| b.requests)
                    .max()
                    .unwrap_or(0) as f64;
                let mut cols = div().flex().items_end().gap_1().h(px(90.0)).w_full();
                for (i, bucket) in activity.hourly.iter().enumerate() {
                    let height = column_height_pct(bucket.requests as f64, max_hourly);
                    cols = cols.child(
                        div()
                            .flex_1()
                            .h(relative(height as f32))
                            .bg(rgb(if i + 1 == activity.hourly.len() {
                                COLUMN_TODAY_COLOR
                            } else {
                                COLUMN_COLOR
                            }))
                            .rounded_tl(px(3.0))
                            .rounded_tr(px(3.0)),
                    );
                }
                let mut labels = div().flex().text_sm().text_color(rgb(0x9a9aad));
                for hour in [0, 6, 12, 18] {
                    labels = labels.child(div().w(relative(0.25)).child(format!("{hour}h")));
                }
                content = content.child(
                    Self::card()
                        .child(Self::section_title("Rythme horaire (requêtes)"))
                        .child(cols)
                        .child(labels)
                        .child(
                            div()
                                .text_sm()
                                .text_color(rgb(0x9a9aad))
                                .child("Heure locale."),
                        ),
                );
                // « Requête la plus chère », si elle existe.
                if let Some(top) = &activity.top_request {
                    content = content.child(
                        Self::card()
                            .child(Self::section_title("Requête la plus chère"))
                            .child(
                                div()
                                    .text_2xl()
                                    .font_weight(FontWeight::BOLD)
                                    .child(fmt_cost(top.spend)),
                            )
                            .child(div().text_sm().text_color(rgb(0x9a9aad)).child(format!(
                                "{} · {} tokens · à {}",
                                top.model,
                                fmt_tokens(top.total_tokens),
                                top.time
                            ))),
                    );
                }
            }
        }
        content.into_any_element()
    }

    /// Champ du formulaire : libellé groupé avec son champ (le libellé
    /// ne flotte plus entre deux champs).
    fn settings_field(label: &str, input: Input, disabled: bool) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(div().child(label.to_string()))
            .child(if disabled {
                input.disabled(true)
            } else {
                input
            })
    }

    /// Ligne à deux colonnes du formulaire (seuils, hausse).
    fn two_col(left: impl IntoElement, right: impl IntoElement) -> impl IntoElement {
        div()
            .flex()
            .gap_2()
            .child(div().flex_1().child(left))
            .child(div().flex_1().child(right))
    }

    fn render_settings(&self, cx: &mut Context<Self>) -> AnyElement {
        let view = self.shared.store.view();
        let settings_msg = self
            .shared
            .settings_msg
            .lock()
            .expect("message empoisonné")
            .clone();
        let key_hint = match view.key_source {
            KeySource::Keychain => {
                "Clé enregistrée dans le Trousseau macOS. Laissez vide pour la conserver."
            }
            KeySource::Missing => "Aucune clé enregistrée : saisissez-la ci-dessus.",
        };
        let notif_enabled = self.notif_enabled;
        let increase_enabled = self.increase_enabled;
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(Self::section_title("Paramètres"))
            .child(
                Self::card()
                    .child(Self::settings_field(
                        "Endpoint LiteLLM",
                        Input::new(&self.base_url_input),
                        false,
                    ))
                    .child(Self::settings_field(
                        "Clé API LiteLLM",
                        Input::new(&self.api_key_input),
                        false,
                    ))
                    .child(div().text_sm().text_color(rgb(0x9a9aad)).child(key_hint))
                    .child(Self::settings_field(
                        "Rafraîchissement (secondes, 5–3600)",
                        Input::new(&self.refresh_input),
                        false,
                    )),
            )
            .child(
                Self::card()
                    .child(Self::section_title("Notifications"))
                    .child(self.check_row(
                        "notif-enabled",
                        "Prévenir quand le budget atteint un seuil",
                        notif_enabled,
                        cx,
                        |this, cx| {
                            this.notif_enabled = !this.notif_enabled;
                            cx.notify();
                        },
                    ))
                    .child(Self::two_col(
                        Self::settings_field(
                            "Information (% consommé)",
                            Input::new(&self.notify_info_input),
                            !notif_enabled,
                        ),
                        Self::settings_field(
                            "Critique (% consommé)",
                            Input::new(&self.notify_critical_input),
                            !notif_enabled,
                        ),
                    ))
                    .child(div().text_sm().text_color(rgb(0x9a9aad)).child(
                        "Par défaut : 💸 à 50 % et ⚠️ à 75 % du budget. \
                                 Une seule notification par seuil et par période.",
                    )),
            )
            .child(
                Self::card()
                    .child(Self::section_title("Hausse inhabituelle des dépenses"))
                    .child(self.check_row(
                        "increase-enabled",
                        "Prévenir en cas de hausse inhabituelle des dépenses",
                        increase_enabled,
                        cx,
                        |this, cx| {
                            this.increase_enabled = !this.increase_enabled;
                            cx.notify();
                        },
                    ))
                    .child(Self::two_col(
                        Self::settings_field(
                            "Hausse minimum (%)",
                            Input::new(&self.increase_percent_input),
                            !increase_enabled,
                        ),
                        Self::settings_field(
                            "Surcoût minimum ($)",
                            Input::new(&self.increase_min_input),
                            !increase_enabled,
                        ),
                    ))
                    .child(div().text_sm().text_color(rgb(0x9a9aad)).child(
                        "Compare les dépenses des 7 derniers jours à la moyenne \
                                 des 14 jours précédents. Il faut au moins 21 jours \
                                 d'historique pour que l'alerte se déclenche.",
                    )),
            )
            .child(div().text_sm().text_color(rgb(0x9a9aad)).child(
                "Notifications macOS et mises à jour intégrées : non portées \
                         dans cette version GPUI (les seuils sont enregistrés mais \
                         n'envoient rien pour l'instant — il n'y a donc pas de bouton \
                         « Envoyer une notification de test »). Agents locaux : non portés.",
            ))
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(
                        Button::new("save-settings")
                            .primary()
                            .label("Enregistrer")
                            .on_click(
                                cx.listener(|this, _, window, cx| this.save_settings(window, cx)),
                            ),
                    )
                    .child(
                        self.dark_button("reset-settings", "Annuler", cx, |this, window, cx| {
                            this.reset_settings(window, cx)
                        }),
                    )
                    .child(match view.key_source {
                        KeySource::Keychain => self
                            .dark_button("clear-key", "Supprimer la clé", cx, |this, _, cx| {
                                this.clear_key(cx)
                            })
                            .into_any_element(),
                        KeySource::Missing => {
                            Self::dark_button_disabled("clear-key", "Supprimer la clé")
                                .into_any_element()
                        }
                    }),
            )
            .child(
                settings_msg
                    .map(|m| div().text_color(rgb(0x9a9aad)).child(m))
                    .unwrap_or_else(|| div()),
            )
            .into_any_element()
    }
}

impl Render for EmberView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Mémorise le facteur d'échelle pour le placement du panneau.
        *self.shared.last_scale.lock().expect("échelle empoisonnée") = window.scale_factor();
        let stats = self.shared.stats_snapshot();
        let refreshing = *self
            .shared
            .refreshing
            .lock()
            .expect("refreshing empoisonné");
        let tab = *self.shared.tab.lock().expect("onglet empoisonné");
        let pct = stats
            .max_budget
            .filter(|b| *b > 0.0)
            .map(|max| stats.period_spend / max * 100.0);
        let budget_bar = match (pct, stats.max_budget) {
            (Some(pct), Some(max)) => {
                let [r, g, b] = budget_color(pct);
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(Self::row(
                        &format!("${:.2} / ${:.0}", stats.period_spend, max),
                        format!("{:.0} %", pct),
                    ))
                    .child(
                        div()
                            .w_full()
                            .h(px(8.0))
                            .bg(rgb(0x2a2a35))
                            .rounded_full()
                            .overflow_hidden()
                            .child(
                                div()
                                    .h(px(8.0))
                                    .w(relative((pct.clamp(0.0, 100.0) / 100.0) as f32))
                                    .bg(rgb(((r as u32) << 16) | ((g as u32) << 8) | (b as u32)))
                                    .rounded_full(),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .justify_between()
                            .text_sm()
                            .text_color(rgb(0x9a9aad))
                            .child(format!(
                                "depuis le {}",
                                stats
                                    .period_start
                                    .as_deref()
                                    .map(|d| d.get(..10).unwrap_or(d))
                                    .unwrap_or("—")
                            ))
                            .child(format!(
                                "reset le {}",
                                stats
                                    .budget_reset_at
                                    .as_deref()
                                    .map(|d| d.get(..10).unwrap_or(d))
                                    .unwrap_or("—")
                            )),
                    )
            }
            _ => div()
                .text_color(rgb(0x9a9aad))
                .child(format!("Budget ${:.2} (aucun plafond)", stats.period_spend)),
        };

        div()
            .size_full()
            .bg(rgb(0x14141c))
            .text_color(rgb(0xf2f2f5))
            .flex()
            .flex_col()
            .gap_3()
            .p_4()
            .child(
                div()
                    .flex()
                    .justify_between()
                    .items_start()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(rgb(0x9a9aad))
                                    .child("Ember — Coût LiteLLM de la période"),
                            )
                            .child(
                                div()
                                    .text_3xl()
                                    .font_weight(FontWeight::BOLD)
                                    .child(format!("${:.2}", stats.total_spend)),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .items_end()
                            .gap_1()
                            .child(self.dark_button(
                                "refresh",
                                if refreshing { "…" } else { "Rafraîchir" },
                                cx,
                                |this, _, cx| this.refresh_now(cx),
                            ))
                            .child(
                                div().text_sm().text_color(rgb(0x9a9aad)).child(
                                    stats
                                        .updated_at
                                        .clone()
                                        .map(|t| format!("maj {t}"))
                                        .unwrap_or_default(),
                                ),
                            ),
                    ),
            )
            .child(
                stats
                    .error
                    .clone()
                    .map(|e| div().text_color(rgb(0xff6b6b)).child(e))
                    .unwrap_or_else(|| div()),
            )
            .child(budget_bar)
            .child(
                // Contrôle segmenté, comme `.tabs` dans `ui/style.css` :
                // fond unique, onglet actif en surbrillance, inactifs discrets.
                div()
                    .flex()
                    .gap(px(2.0))
                    .w_full()
                    .p(px(3.0))
                    .rounded(px(11.0))
                    .bg(rgba(0xffffff12))
                    .border_1()
                    .border_color(rgba(0xffffff1a))
                    .child(self.tab_button(Tab::Usage, "Consommation", cx))
                    .child(self.tab_button(Tab::History, "Historique", cx))
                    .child(self.tab_button(Tab::Activity, "Activité", cx))
                    .child(self.tab_button(Tab::Settings, "Paramètres", cx)),
            )
            .child(
                // Le contenu défile : les cartes ajoutent de la hauteur, le
                // bas d'un onglet ne doit plus être coupé (comme `.scroller`
                // dans `ui/style.css`).
                div()
                    .id("tab-content")
                    .flex_1()
                    .overflow_y_scroll()
                    .child(match tab {
                        Tab::Usage => self.render_usage(cx),
                        Tab::History => self.render_history(cx),
                        Tab::Activity => self.render_activity(),
                        Tab::Settings => self.render_settings(cx),
                    }),
            )
    }
}
