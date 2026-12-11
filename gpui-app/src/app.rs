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
//! l'en-tête (voir `render()`), barres de dépenses par modèle et
//! répartition prompt / completion dans Consommation (`chart.rs`), calendrier
//! façon GitHub des 30 derniers jours, comparaison aujourd'hui / hier et
//! colonnes d'évolution dans Historique (`history.rs`, `details.rs`).
//! Le donut SVG des tokens par modèle n'est pas reproduit (pas de SVG dans
//! gpui-kit) : les mêmes données sont montrées en barres.
//!
//! La vue est un simple rendu de `SharedState` : la fenêtre peut être
//! fermée et rouverte par la bascule du tray sans perdre l'état.
//!
//! Règles de mise en page (décembre 2026, retouche après la capture de
//! Clément : montants tronqués, onglets incohérents, sections tassées) :
//! les montants sont toujours dans une colonne fixe alignée à droite
//! (`row`, `model_row`), les libellés se tronquent avec une ellipse, les
//! barres utilisent des largeurs relatives (`relative`, jamais de pixels
//! codés en dur), les sections sont des cartes (`.card` Tauri) avec un
//! titre en petites majuscules, les onglets forment un contrôle segmenté
//! sombre et les boutons secondaires sont sombres (`dark_button`) — le
//! `Button` gpui-kit par défaut rend une pastille claire, incohérente
//! avec le thème sombre. Le contenu des onglets défile verticalement.

use std::sync::Arc;

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::*;
use shared::SettingsInput;

use crate::{
    budget::{budget_color, fmt_tokens},
    history::{
        calendar_cells, calendar_total, cell_color, column_height_pct, day_label,
        today_vs_yesterday, weekday_offset, BAR_COLORS, COLUMN_COLOR, COLUMN_TODAY_COLOR,
        COMPLETION_COLOR, PROMPT_COLOR,
    },
    layout::{bar_fill_fraction, split_fractions},
    state::{SharedState, Tab},
};

pub struct EmberView {
    shared: Arc<SharedState>,
    base_url_input: Entity<InputState>,
    api_key_input: Entity<InputState>,
    refresh_input: Entity<InputState>,
    notify_info_input: Entity<InputState>,
    notify_critical_input: Entity<InputState>,
}

impl EmberView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>, shared: Arc<SharedState>) -> Self {
        let settings = shared.store.get();
        let base_url_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("https://litellm.example.com")
                .default_value(&settings.base_url)
        });
        let api_key_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Clé API (Trousseau macOS)")
                .masked(true)
        });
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
        Self {
            shared,
            base_url_input,
            api_key_input,
            refresh_input,
            notify_info_input,
            notify_critical_input,
        }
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

    fn save_settings(&mut self, cx: &mut Context<Self>) {
        let current = self.shared.store.get();
        let parse_u32 = |s: &str, fallback: u32| s.trim().parse().unwrap_or(fallback);
        let input = SettingsInput {
            spend_increase: current.spend_increase,
            base_url: self.base_url_input.read(cx).value().to_string(),
            refresh_secs: parse_u32(&self.refresh_input.read(cx).value(), current.refresh_secs),
            api_key: {
                let v = self.api_key_input.read(cx).value().to_string();
                if v.trim().is_empty() {
                    None
                } else {
                    Some(v)
                }
            },
            clear_key: false,
            notifications_enabled: current.notifications_enabled,
            notify_info_percent: parse_u32(
                &self.notify_info_input.read(cx).value(),
                current.notify_info_percent,
            ),
            notify_critical_percent: parse_u32(
                &self.notify_critical_input.read(cx).value(),
                current.notify_critical_percent,
            ),
        };
        match self.shared.store.save(input) {
            Ok(changed) => {
                if changed {
                    self.shared.set_client_from_settings();
                    self.shared.reset_tab_data();
                }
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
        on_click: impl Fn(&mut Self, &mut Context<Self>) + 'static,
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
            .on_click(cx.listener(move |this, _, _, cx| on_click(this, cx)))
    }

    /// Ligne de consommation d'un modèle sur la journée : nom du modèle
    /// (tronqué) et montant aligné à droite sur la première ligne, détail
    /// « N req. · X in / Y out » en secondaire dessous. Aucune
    /// information n'est perdue : le nom complet reste sur sa propre
    /// ligne, les statistiques sur la seconde.
    fn model_row(name: &str, detail: &str, value: String) -> impl IntoElement {
        div().flex().flex_col().child(Self::row(name, value)).child(
            div()
                .text_sm()
                .text_color(rgb(0x9a9aad))
                .truncate()
                .child(detail.to_string()),
        )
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

    /// Barre horizontale de dépense par modèle, comme `Bars` dans
    /// `ui/src/chart.rs` : largeur relative au modèle le plus dépensier,
    /// donc relative à la piste — jamais une largeur fixe en pixels.
    fn spend_bar(name: &str, value: f64, max: f64, color: u32) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(Self::row(name, format!("${:.2}", value)))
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

    fn render_usage(&self, cx: &mut Context<Self>) -> AnyElement {
        let stats = self.shared.stats_snapshot();
        let refreshing = *self
            .shared
            .refreshing
            .lock()
            .expect("refreshing empoisonné");
        let mut rows = div().flex().flex_col().gap_2();
        if stats.today.is_empty() {
            // Données chargées mais journée vide = vraiment $0 aujourd'hui ;
            // jamais chargées = configuration ou réseau à vérifier.
            let message = if stats.updated_at.is_some() {
                "Aucune consommation aujourd’hui."
            } else {
                "Données non chargées — vérifiez l’endpoint et la clé API dans Paramètres."
            };
            rows = rows.child(div().text_color(rgb(0x9a9aad)).child(message));
        }
        for model in &stats.today {
            rows = rows.child(Self::model_row(
                &model.model,
                &format!(
                    "{} req. · {} in / {} out",
                    model.requests,
                    fmt_tokens(model.prompt_tokens),
                    fmt_tokens(model.completion_tokens)
                ),
                format!("${:.2}", model.spend),
            ));
        }
        // Répartition prompt / completion du jour (`TokenSplit`).
        let prompt: u64 = stats.today.iter().map(|m| m.prompt_tokens).sum();
        let completion: u64 = stats.today.iter().map(|m| m.completion_tokens).sum();
        let (prompt_frac, completion_frac) = split_fractions(prompt, completion);
        let split = div()
            .flex()
            .flex_col()
            .gap_1()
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
                    )
                    .child(format!("{} tokens", fmt_tokens(prompt + completion))),
            );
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
            .child(
                Self::card()
                    .child(Self::section_title("Aujourd'hui"))
                    .child(rows)
                    .child(split),
            )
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
                |this, cx| this.refresh_now(cx),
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
                                        *this
                                            .shared
                                            .selected_day
                                            .lock()
                                            .expect("jour empoisonné") = Some(date.clone());
                                        cx.notify();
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
                let mut stats_rows = div().flex().flex_col().gap_1();
                stats_rows = stats_rows
                    .child(Self::row("Requêtes", activity.requests.to_string()))
                    .child(Self::row("Erreurs", activity.errors.to_string()))
                    .child(Self::row(
                        "Coût moyen / requête",
                        format!("${:.4}", activity.avg_cost),
                    ))
                    .child(Self::row(
                        "Tokens moyens / requête",
                        format!("{:.0}", activity.avg_tokens),
                    ));
                if let Some(rate) = activity.cache_rate {
                    stats_rows = stats_rows.child(Self::row(
                        "Taux de cache (réponses)",
                        format!("{:.0} %", rate * 100.0),
                    ));
                }
                if let Some(cache) = activity.prompt_cache.rate() {
                    stats_rows = stats_rows.child(Self::row(
                        "Cache de prompts réutilisé",
                        format!("{:.0} %", cache * 100.0),
                    ));
                }
                if let Some(p50) = activity.latency_p50_ms {
                    stats_rows =
                        stats_rows.child(Self::row("Latence p50", format!("{:.0} ms", p50)));
                }
                if let Some(p95) = activity.latency_p95_ms {
                    stats_rows =
                        stats_rows.child(Self::row("Latence p95", format!("{:.0} ms", p95)));
                }
                content = content.child(
                    Self::card()
                        .child(Self::section_title("Synthèse"))
                        .child(stats_rows),
                );
                let mut rows = div().flex().flex_col().gap_1();
                for model in &activity.per_model {
                    rows = rows.child(Self::row(
                        &format!("{} · {} req.", model.model, model.requests),
                        format!("${:.2}", model.spend),
                    ));
                }
                content = content.child(
                    Self::card()
                        .child(Self::section_title("Par modèle"))
                        .child(rows),
                );
                let mut hourly = div().flex().flex_col().gap_1();
                for (hour, bucket) in activity.hourly.iter().enumerate() {
                    if bucket.requests > 0 {
                        hourly = hourly.child(Self::row(
                            &format!("{:02}h", hour),
                            format!("{} req. · ${:.2}", bucket.requests, bucket.spend),
                        ));
                    }
                }
                content = content.child(
                    Self::card()
                        .child(Self::section_title("Activité horaire"))
                        .child(hourly),
                );
            }
        }
        content.into_any_element()
    }

    fn render_settings(&self, cx: &mut Context<Self>) -> AnyElement {
        let view = self.shared.store.view();
        let settings_msg = self
            .shared
            .settings_msg
            .lock()
            .expect("message empoisonné")
            .clone();
        // Chaque libellé est groupé avec son champ : le libellé ne flotte
        // plus entre deux champs.
        let field = |label: &str, input: Input| {
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(div().child(label.to_string()))
                .child(input)
        };
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(Self::section_title("Paramètres"))
            .child(
                Self::card()
                    .child(field("Endpoint LiteLLM", Input::new(&self.base_url_input)))
                    .child(field(
                        "Clé API (vide = conserver la clé actuelle)",
                        Input::new(&self.api_key_input),
                    ))
                    .child(field(
                        "Intervalle de rafraîchissement (secondes, 5–3600)",
                        Input::new(&self.refresh_input),
                    ))
                    .child(field(
                        "Seuil de notification « information » (%)",
                        Input::new(&self.notify_info_input),
                    ))
                    .child(field(
                        "Seuil de notification « critique » (%)",
                        Input::new(&self.notify_critical_input),
                    )),
            )
            .child(
                div()
                    .text_sm()
                    .text_color(rgb(0x9a9aad))
                    .child(format!(
                        "Clé API : {} · Notifications macOS et mises à jour intégrées : non portées dans cette version GPUI (les seuils sont enregistrés). Agents locaux : non portés.",
                        match view.key_source {
                            shared::KeySource::Keychain => "enregistrée dans le Trousseau",
                            shared::KeySource::Missing => "absente",
                        }
                    )),
            )
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(
                        Button::new("save-settings")
                            .primary()
                            .label("Enregistrer")
                            .on_click(cx.listener(|this, _, _, cx| this.save_settings(cx))),
                    )
                    .child(self.dark_button("clear-key", "Supprimer la clé", cx, |this, cx| {
                        this.clear_key(cx)
                    }))
                    .child(self.dark_button("close-settings", "Retour", cx, |this, cx| {
                        this.set_tab(Tab::Usage, cx)
                    })),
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
                                |this, cx| this.refresh_now(cx),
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
