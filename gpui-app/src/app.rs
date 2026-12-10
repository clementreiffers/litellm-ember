//! Panneau Ember en GPUI / gpui-kit.
//!
//! Onglets portés : Consommation, Historique, Activité, Paramètres.
//! L'onglet Agents (harnais locaux Codex / Claude Code / OpenCode) n'est
//! pas porté dans cette première version : voir `docs/gpui-interface.md`.
//! Les notifications macOS et le metteur à jour intégré ne sont pas portés
//! non plus ; les seuils sont enregistrés mais n'envoient rien pour
//! l'instant.
//!
//! La vue est un simple rendu de `SharedState` : la fenêtre peut être
//! fermée et rouverte par la bascule du tray sans perdre l'état.

use std::sync::Arc;

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::*;
use shared::SettingsInput;

use crate::{
    budget::{budget_color, fmt_tokens},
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

    fn row(label: &str, value: String) -> impl IntoElement {
        div()
            .flex()
            .justify_between()
            .w_full()
            .child(div().child(label.to_string()))
            .child(div().child(value).font_weight(FontWeight::SEMIBOLD))
    }

    fn tab_button(&self, tab: Tab, label: &'static str, cx: &mut Context<Self>) -> Button {
        let active = *self.shared.tab.lock().expect("onglet empoisonné") == tab;
        let button = Button::new(label).label(label);
        let button = if active { button.primary() } else { button };
        button.on_click(cx.listener(move |this, _, _, cx| this.set_tab(tab, cx)))
    }

    fn render_usage(&self, cx: &mut Context<Self>) -> AnyElement {
        let stats = self.shared.stats_snapshot();
        let refreshing = *self
            .shared
            .refreshing
            .lock()
            .expect("refreshing empoisonné");
        let mut rows = div().flex().flex_col().gap_1();
        if stats.today.is_empty() {
            rows = rows.child(
                div()
                    .text_color(rgb(0x9a9aad))
                    .child("Aucune consommation aujourd’hui (ou données non chargées)."),
            );
        }
        for model in &stats.today {
            rows = rows.child(Self::row(
                &format!(
                    "{} · {} req. · {} in / {} out",
                    model.model,
                    model.requests,
                    fmt_tokens(model.prompt_tokens),
                    fmt_tokens(model.completion_tokens)
                ),
                format!("${:.2}", model.spend),
            ));
        }
        let mut totals = div().flex().flex_col().gap_1();
        for model in stats.models_total.iter().filter(|m| m.spend > 0.0) {
            totals = totals.child(Self::row(&model.model, format!("${:.2}", model.spend)));
        }
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(div().text_lg().child("Aujourd’hui"))
                    .child(rows),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(div().text_lg().child("Coût de la période par modèle"))
                    .child(totals)
                    .child(div().text_color(rgb(0x9a9aad)).text_sm().child(
                        "Les modèles sans prix dans LiteLLM apparaissent à $0 et sont masqués.",
                    )),
            )
            .child(
                div().child(
                    Button::new("refresh-usage")
                        .label(if refreshing {
                            "Actualisation…"
                        } else {
                            "Rafraîchir"
                        })
                        .on_click(cx.listener(|this, _, _, cx| this.refresh_now(cx))),
                ),
            )
            .into_any_element()
    }

    fn render_history(&self) -> AnyElement {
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
        let mut content = div().flex().flex_col().gap_3();
        if let Some(error) = history_error {
            content = content.child(div().text_color(rgb(0xff6b6b)).child(error));
        }
        match history {
            None => {
                content = content.child(div().child("Chargement de l’historique…"));
            }
            Some(days) => {
                let mut rows = div().flex().flex_col().gap_1();
                for day in days.iter().rev() {
                    let spend = day.spend.unwrap_or(0.0);
                    rows = rows.child(Self::row(&day.date, format!("${:.2}", spend)));
                }
                content = content.child(rows);
            }
        }
        if let Some(week) = week {
            let mut rows = div().flex().flex_col().gap_1();
            for day in &week.days {
                rows = rows.child(Self::row(&day.date, format!("${:.2}", day.spend)));
            }
            content = content
                .child(div().text_lg().child("Semaine (période en cours)"))
                .child(rows);
            if let Some(projection) = week.projection {
                content = content
                    .child(div().child(format!("Projection fin de période : ${:.2}", projection)));
            }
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
                content = content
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
                    content = content.child(Self::row(
                        "Taux de cache (réponses)",
                        format!("{:.0} %", rate * 100.0),
                    ));
                }
                if let Some(cache) = activity.prompt_cache.rate() {
                    content = content.child(Self::row(
                        "Cache de prompts réutilisé",
                        format!("{:.0} %", cache * 100.0),
                    ));
                }
                if let Some(p50) = activity.latency_p50_ms {
                    content = content.child(Self::row("Latence p50", format!("{:.0} ms", p50)));
                }
                if let Some(p95) = activity.latency_p95_ms {
                    content = content.child(Self::row("Latence p95", format!("{:.0} ms", p95)));
                }
                let mut rows = div().flex().flex_col().gap_1();
                for model in &activity.per_model {
                    rows = rows.child(Self::row(
                        &format!("{} · {} req.", model.model, model.requests),
                        format!("${:.2}", model.spend),
                    ));
                }
                content = content
                    .child(div().text_lg().child("Par modèle"))
                    .child(rows);
                let mut hourly = div().flex().flex_col().gap_1();
                for (hour, bucket) in activity.hourly.iter().enumerate() {
                    if bucket.requests > 0 {
                        hourly = hourly.child(Self::row(
                            &format!("{:02}h", hour),
                            format!("{} req. · ${:.2}", bucket.requests, bucket.spend),
                        ));
                    }
                }
                content = content
                    .child(div().text_lg().child("Activité horaire"))
                    .child(hourly);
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
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(div().text_lg().child("Paramètres"))
            .child(div().child("Endpoint LiteLLM"))
            .child(Input::new(&self.base_url_input))
            .child(div().child("Clé API (vide = conserver la clé actuelle)"))
            .child(Input::new(&self.api_key_input))
            .child(div().child("Intervalle de rafraîchissement (secondes, 5–3600)"))
            .child(Input::new(&self.refresh_input))
            .child(div().child("Seuil de notification « information » (%)"))
            .child(Input::new(&self.notify_info_input))
            .child(div().child("Seuil de notification « critique » (%)"))
            .child(Input::new(&self.notify_critical_input))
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
                    .child(
                        Button::new("clear-key")
                            .label("Supprimer la clé")
                            .on_click(cx.listener(|this, _, _, cx| this.clear_key(cx))),
                    )
                    .child(
                        Button::new("close-settings")
                            .label("Retour")
                            .on_click(cx.listener(|this, _, _, cx| this.set_tab(Tab::Usage, cx))),
                    ),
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
                let width = (428.0 * (pct.clamp(0.0, 100.0) / 100.0)) as f32;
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
                            .child(
                                div()
                                    .h(px(8.0))
                                    .w(px(width))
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
                            .child(
                                Button::new("refresh")
                                    .label(if refreshing { "…" } else { "Rafraîchir" })
                                    .on_click(cx.listener(|this, _, _, cx| this.refresh_now(cx))),
                            )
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
                div()
                    .flex()
                    .gap_2()
                    .child(self.tab_button(Tab::Usage, "Consommation", cx))
                    .child(self.tab_button(Tab::History, "Historique", cx))
                    .child(self.tab_button(Tab::Activity, "Activité", cx))
                    .child(self.tab_button(Tab::Settings, "Paramètres", cx)),
            )
            .child(match tab {
                Tab::Usage => self.render_usage(cx),
                Tab::History => self.render_history(),
                Tab::Activity => self.render_activity(),
                Tab::Settings => self.render_settings(cx),
            })
    }
}
