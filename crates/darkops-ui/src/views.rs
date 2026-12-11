use darkops_core::config::MAX_PITFALL_RULES;
use gpui::prelude::*;
use gpui::{
    div, px, relative, Context, FontWeight, KeyDownEvent, MouseButton, SharedString, Window,
};

use crate::state::{ActiveInput, BannerTone, Screen, GENERIC_RULE_PRESETS};
use crate::theme;
use crate::views_agents;
use crate::views_integrations;
use crate::views_productions;
use crate::views_skills;
use crate::views_system;
use crate::DarkOpsApp;

/// Shell principal simplificado com 5 telas intuitivas + barra lateral de canais + 3 modais.
pub fn render_app(
    app: &DarkOpsApp,
    _window: &mut Window,
    cx: &mut Context<DarkOpsApp>,
) -> impl IntoElement {
    let show_pitfall_modal = app.state.show_pitfall_modal;
    let show_new_job_modal = app.state.show_new_job_modal;
    let show_new_channel_modal = app.state.show_new_channel_modal;

    div()
        .id("darkstudio-root")
        .track_focus(&app.focus_handle)
        .on_key_down(cx.listener(|this, ev: &KeyDownEvent, _win, cx| {
            let key = ev.keystroke.key.as_str();
            let mods = ev.keystroke.modifiers;
            let ctrl = mods.control || mods.platform;

            if ctrl && key.eq_ignore_ascii_case("v") {
                if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                    if this.state.paste_into_active_input(&text) {
                        cx.notify();
                    }
                }
                return;
            }
            if ctrl && (key == "backspace" || key.eq_ignore_ascii_case("u")) {
                if this.state.clear_active_input() {
                    cx.notify();
                }
                return;
            }
            if this.state.handle_global_shortcut(key, ctrl) {
                cx.notify();
                return;
            }
            let key_char = ev.keystroke.key_char.as_deref();
            if this.state.handle_key_input(key, key_char) {
                cx.notify();
            }
        }))
        .relative()
        .size_full()
        .bg(theme::bg_canvas())
        .text_color(theme::text_primary())
        .flex()
        .flex_col()
        .child(
            div()
                .flex_1()
                .min_w_0()
                .min_h_0()
                .flex()
                .flex_row()
                .p(px(12.0))
                .gap(px(12.0))
                .child(render_sidebar(app, cx))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .min_h_0()
                        .flex()
                        .flex_col()
                        .gap(px(10.0))
                        .child(render_top_bar(app, cx))
                        .children(render_status_banner(app, cx))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .min_h_0()
                                .flex()
                                .flex_col()
                                .child(match app.state.screen {
                                    Screen::Productions => {
                                        views_productions::render_productions_screen(app, cx)
                                            .into_any_element()
                                    }
                                    Screen::Agents => views_agents::render_agents_screen(app, cx)
                                        .into_any_element(),
                                    Screen::Skills => views_skills::render_skills_screen(app, cx)
                                        .into_any_element(),
                                    Screen::Integrations => {
                                        views_integrations::render_integrations_screen(app, cx)
                                            .into_any_element()
                                    }
                                    Screen::Settings => {
                                        views_system::render_system_screen(app, cx)
                                            .into_any_element()
                                    }
                                }),
                        ),
                ),
        )
        .child(render_status_footer(app, cx))
        .when(show_pitfall_modal, |root| {
            root.child(render_pitfall_modal(app, cx))
        })
        .when(show_new_job_modal, |root| {
            root.child(render_new_job_modal(app, cx))
        })
        .when(show_new_channel_modal, |root| {
            root.child(render_new_channel_modal(app, cx))
        })
}

// =============================================================================
// Sidebar: 5 Telas + Canais (+ Novo Canal) + Regras do Canal
// =============================================================================

fn render_sidebar(app: &DarkOpsApp, cx: &mut Context<DarkOpsApp>) -> impl IntoElement {
    let active_screen = app.state.screen;
    let selected_channel = app.state.selected_channel.clone();
    let wait_count = app.state.waiting_approval_count();
    let tools_ok = app.state.env_report.ffmpeg.installed && app.state.env_report.ffprobe.installed;

    let nav_items: &[(Screen, &str, &str, Option<usize>, bool)] = &[
        (
            Screen::Productions,
            "Produções",
            "1",
            (wait_count > 0).then_some(wait_count),
            wait_count > 0,
        ),
        (
            Screen::Agents,
            "Agentes",
            "2",
            Some(app.state.agents_editor.agents.len()),
            false,
        ),
        (
            Screen::Skills,
            "Skills",
            "3",
            Some(app.state.skills_editor.skills.len()),
            false,
        ),
        (Screen::Integrations, "Integrações", "4", None, false),
        (
            Screen::Settings,
            "Sistema",
            "5",
            (!tools_ok).then_some(1),
            !tools_ok,
        ),
    ];

    div()
        .w(px(236.0))
        .h_full()
        .rounded(px(16.0))
        .bg(theme::bg_sidebar())
        .border_1()
        .border_color(theme::border())
        .p(px(12.0))
        .flex()
        .flex_col()
        .justify_between()
        .gap(px(10.0))
        .child(
            div()
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .gap(px(12.0))
                // Marca
                .child(
                    div()
                        .px(px(4.0))
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            div()
                                .w(px(28.0))
                                .h(px(28.0))
                                .rounded(px(8.0))
                                .bg(theme::accent_lime())
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_color(theme::accent_lime_text())
                                .font_weight(FontWeight::BOLD)
                                .text_xs()
                                .child("DS"),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .text_sm()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(theme::text_primary())
                                        .child("DarkStudio"),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme::text_muted())
                                        .child("Agentes & FileBus"),
                                ),
                        ),
                )
                // Navegação principal (5 telas)
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(4.0))
                        .children(nav_items.iter().enumerate().map(
                            |(idx, &(scr, label, shortcut, badge, amber))| {
                                let active = active_screen == scr;
                                div()
                                    .id(("nav-main", idx))
                                    .cursor_pointer()
                                    .rounded(px(9.0))
                                    .px(px(9.0))
                                    .py(px(7.0))
                                    .bg(if active {
                                        theme::bg_elevated()
                                    } else {
                                        theme::bg_sidebar()
                                    })
                                    .border_1()
                                    .border_color(if active {
                                        theme::accent_lime()
                                    } else {
                                        theme::bg_sidebar()
                                    })
                                    .hover(|s| s.bg(theme::bg_surface()))
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .justify_between()
                                    .on_click(cx.listener(move |this, _ev, _win, cx| {
                                        this.state.screen = scr;
                                        cx.notify();
                                    }))
                                    .child(
                                        div()
                                            .flex()
                                            .flex_row()
                                            .items_center()
                                            .gap(px(7.0))
                                            .child(
                                                div()
                                                    .w(px(5.0))
                                                    .h(px(5.0))
                                                    .rounded(px(99.0))
                                                    .bg(if active {
                                                        theme::accent_lime()
                                                    } else if amber {
                                                        theme::accent_amber()
                                                    } else {
                                                        theme::border_strong()
                                                    }),
                                            )
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .font_weight(if active {
                                                        FontWeight::BOLD
                                                    } else {
                                                        FontWeight::MEDIUM
                                                    })
                                                    .text_color(if active {
                                                        theme::text_primary()
                                                    } else {
                                                        theme::text_secondary()
                                                    })
                                                    .child(label),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .flex_row()
                                            .items_center()
                                            .gap(px(5.0))
                                            .children(badge.map(|cnt| {
                                                div()
                                                    .px(px(6.0))
                                                    .py(px(1.0))
                                                    .rounded(px(99.0))
                                                    .bg(if amber {
                                                        theme::tint_amber()
                                                    } else {
                                                        theme::bg_surface()
                                                    })
                                                    .text_xs()
                                                    .font_weight(FontWeight::BOLD)
                                                    .text_color(if amber {
                                                        theme::accent_amber()
                                                    } else {
                                                        theme::text_secondary()
                                                    })
                                                    .child(SharedString::from(cnt.to_string()))
                                            }))
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .text_color(theme::text_muted())
                                                    .child(shortcut),
                                            ),
                                    )
                            },
                        )),
                )
                .child(div().h(px(1.0)).w_full().bg(theme::border_subtle()))
                // Lista de Canais + Botão "+ Canal"
                .child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .child(
                            div()
                                .px(px(4.0))
                                .flex()
                                .flex_row()
                                .justify_between()
                                .items_center()
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(theme::text_muted())
                                        .child(SharedString::from(format!(
                                            "CANAIS ({})",
                                            app.state.channels.len()
                                        ))),
                                )
                                .child(
                                    div()
                                        .id("sidebar-new-channel-btn")
                                        .cursor_pointer()
                                        .px(px(7.0))
                                        .py(px(2.0))
                                        .rounded(px(6.0))
                                        .bg(theme::tint_lime())
                                        .text_xs()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(theme::accent_lime())
                                        .on_click(cx.listener(|this, _ev, win, cx| {
                                            this.state.open_new_channel_modal();
                                            win.focus(&this.focus_handle);
                                            cx.notify();
                                        }))
                                        .child("+ Canal"),
                                ),
                        )
                        .child(
                            div()
                                .id("sidebar-channels-scroll")
                                .flex_1()
                                .min_h_0()
                                .overflow_y_scroll()
                                .flex()
                                .flex_col()
                                .gap(px(4.0))
                                .child({
                                    let all_sel = selected_channel.is_none();
                                    div()
                                        .id("channel-all")
                                        .cursor_pointer()
                                        .rounded(px(9.0))
                                        .px(px(9.0))
                                        .py(px(6.0))
                                        .bg(if all_sel {
                                            theme::tint_lime()
                                        } else {
                                            theme::bg_sidebar()
                                        })
                                        .border_1()
                                        .border_color(if all_sel {
                                            theme::accent_lime()
                                        } else {
                                            theme::border_subtle()
                                        })
                                        .flex()
                                        .flex_row()
                                        .justify_between()
                                        .on_click(cx.listener(|this, _ev, _win, cx| {
                                            this.state.select_channel_filter(None);
                                            cx.notify();
                                        }))
                                        .child(
                                            div()
                                                .text_xs()
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(if all_sel {
                                                    theme::accent_lime()
                                                } else {
                                                    theme::text_secondary()
                                                })
                                                .child("Todos os Canais"),
                                        )
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(theme::text_muted())
                                                .child(SharedString::from(
                                                    app.state.jobs.len().to_string(),
                                                )),
                                        )
                                })
                                .children(app.state.channels.iter().enumerate().map(|(idx, ch)| {
                                    let slug = ch.slug.clone();
                                    let is_sel = selected_channel.as_deref() == Some(slug.as_str());
                                    let ratio = if ch.daily_budget_usd > 0.0 {
                                        (ch.daily_spent_usd / ch.daily_budget_usd).clamp(0.0, 1.0)
                                            as f32
                                    } else {
                                        0.0
                                    };
                                    let ch_jobs = app
                                        .state
                                        .jobs
                                        .iter()
                                        .filter(|j| j.job.channel_slug == ch.slug)
                                        .count();

                                    div()
                                        .id(("sidebar-ch", idx))
                                        .cursor_pointer()
                                        .rounded(px(9.0))
                                        .px(px(9.0))
                                        .py(px(7.0))
                                        .bg(if is_sel {
                                            theme::tint_lime()
                                        } else {
                                            theme::bg_panel()
                                        })
                                        .border_1()
                                        .border_color(if is_sel {
                                            theme::accent_lime()
                                        } else {
                                            theme::border_subtle()
                                        })
                                        .hover(|s| s.bg(theme::bg_surface()))
                                        .flex()
                                        .flex_col()
                                        .gap(px(4.0))
                                        .on_click(cx.listener(move |this, _ev, _win, cx| {
                                            this.state.select_channel_filter(Some(slug.clone()));
                                            cx.notify();
                                        }))
                                        .child(
                                            div()
                                                .flex()
                                                .flex_row()
                                                .justify_between()
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .font_weight(FontWeight::BOLD)
                                                        .text_color(if is_sel {
                                                            theme::accent_lime()
                                                        } else {
                                                            theme::text_primary()
                                                        })
                                                        .child(SharedString::from(ch.name.clone())),
                                                )
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .text_color(theme::text_muted())
                                                        .child(SharedString::from(format!(
                                                            "{ch_jobs}"
                                                        ))),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .h(px(3.0))
                                                .w_full()
                                                .rounded(px(99.0))
                                                .bg(theme::bg_elevated())
                                                .overflow_hidden()
                                                .child(
                                                    div()
                                                        .h_full()
                                                        .w(relative(ratio.max(0.03)))
                                                        .bg(theme::accent_lime()),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .flex()
                                                .flex_row()
                                                .justify_between()
                                                .text_xs()
                                                .text_color(theme::text_muted())
                                                .child(SharedString::from(format!(
                                                    "{} ag.",
                                                    ch.agent_count
                                                )))
                                                .child(SharedString::from(format!(
                                                    "${:.2}/${:.0}",
                                                    ch.daily_spent_usd, ch.daily_budget_usd
                                                ))),
                                        )
                                })),
                        ),
                ),
        )
        // Botão rápido de Regras do Canal
        .child(
            div()
                .id("sidebar-pitfall-btn")
                .cursor_pointer()
                .rounded(px(10.0))
                .px(px(10.0))
                .py(px(8.0))
                .bg(theme::bg_surface())
                .border_1()
                .border_color(theme::border_strong())
                .hover(|s| s.border_color(theme::accent_lime()))
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .on_click(cx.listener(|this, _ev, _win, cx| {
                    this.state.open_pitfall_modal();
                    cx.notify();
                }))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(theme::accent_lime())
                                .child("+ Regra do Canal"),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme::text_muted())
                                .child("Diretrizes permanentes"),
                        ),
                )
                .child(
                    div()
                        .px(px(6.0))
                        .py(px(2.0))
                        .rounded(px(5.0))
                        .bg(theme::bg_elevated())
                        .text_xs()
                        .text_color(theme::text_muted())
                        .child("P"),
                ),
        )
}

// =============================================================================
// Top Bar & Status Banner & Footer
// =============================================================================

fn render_top_bar(app: &DarkOpsApp, cx: &mut Context<DarkOpsApp>) -> impl IntoElement {
    let (breadcrumb, title) = match app.state.screen {
        Screen::Productions => ("Ciclos", "Produções & Comunicação por Arquivos (bus/)"),
        Screen::Agents => ("Orquestração", "Agentes do Canal & Controle de Skills"),
        Screen::Skills => ("Catálogo", "Biblioteca Unificada de Skills"),
        Screen::Integrations => ("Conexões", "Provedores de IA, APIs Externas & Hermes"),
        Screen::Settings => ("Admin", "Canais, Doctor & Eventos do Motor"),
    };

    div()
        .w_full()
        .rounded(px(14.0))
        .bg(theme::bg_panel())
        .border_1()
        .border_color(theme::border())
        .px(px(14.0))
        .py(px(10.0))
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(12.0))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(1.0))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(6.0))
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme::accent_lime())
                                .child(breadcrumb),
                        )
                        .child(div().text_xs().text_color(theme::text_muted()).child("/"))
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme::text_muted())
                                .child(SharedString::from(match &app.state.selected_channel {
                                    Some(slug) => format!("#{slug}"),
                                    None => "todos-os-canais".to_string(),
                                })),
                        ),
                )
                .child(
                    div()
                        .text_base()
                        .font_weight(FontWeight::BOLD)
                        .text_color(theme::text_primary())
                        .child(title),
                ),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .when(app.state.is_busy, |el| {
                    let label = app
                        .state
                        .busy_label
                        .clone()
                        .unwrap_or_else(|| "Executando...".to_string());
                    el.child(
                        div()
                            .px(px(10.0))
                            .py(px(5.0))
                            .rounded(px(8.0))
                            .bg(theme::tint_cyan())
                            .border_1()
                            .border_color(theme::accent_cyan())
                            .text_xs()
                            .font_weight(FontWeight::BOLD)
                            .text_color(theme::accent_cyan())
                            .child(SharedString::from(format!("● {label}"))),
                    )
                })
                // Busca rápida
                .child({
                    let active = app.state.active_input == ActiveInput::Search;
                    let text = if app.state.search_query.is_empty() {
                        if active {
                            "Buscar...|".to_string()
                        } else {
                            "Buscar ciclo... [/]".to_string()
                        }
                    } else if active {
                        format!("{}|", app.state.search_query)
                    } else {
                        app.state.search_query.clone()
                    };
                    div()
                        .id("topbar-search-input")
                        .cursor_pointer()
                        .w(px(180.0))
                        .px(px(10.0))
                        .py(px(6.0))
                        .rounded(px(9.0))
                        .bg(theme::bg_surface())
                        .border_1()
                        .border_color(if active {
                            theme::accent_lime()
                        } else {
                            theme::border()
                        })
                        .text_xs()
                        .text_color(if app.state.search_query.is_empty() {
                            theme::text_muted()
                        } else {
                            theme::text_primary()
                        })
                        .on_click(cx.listener(|this, _ev, win, cx| {
                            this.state.active_input = ActiveInput::Search;
                            win.focus(&this.focus_handle);
                            cx.notify();
                        }))
                        .child(SharedString::from(text))
                })
                // Toggle Dry-Run / Produção
                .child(
                    div()
                        .id("btn-toggle-dry-run")
                        .cursor_pointer()
                        .px(px(10.0))
                        .py(px(6.0))
                        .rounded(px(9.0))
                        .bg(if app.state.dry_run {
                            theme::tint_lime()
                        } else {
                            theme::tint_amber()
                        })
                        .border_1()
                        .border_color(if app.state.dry_run {
                            theme::accent_lime()
                        } else {
                            theme::accent_amber()
                        })
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .text_color(if app.state.dry_run {
                            theme::accent_lime()
                        } else {
                            theme::accent_amber()
                        })
                        .on_click(cx.listener(|this, _ev, _win, cx| {
                            this.state.toggle_dry_run();
                            cx.notify();
                        }))
                        .child(if app.state.dry_run {
                            "● DRY-RUN"
                        } else {
                            "● PRODUÇÃO"
                        }),
                )
                .child(
                    div()
                        .id("btn-refresh")
                        .cursor_pointer()
                        .px(px(10.0))
                        .py(px(6.0))
                        .rounded(px(9.0))
                        .bg(theme::bg_surface())
                        .border_1()
                        .border_color(theme::border())
                        .text_xs()
                        .text_color(theme::text_secondary())
                        .on_click(cx.listener(|this, _ev, _win, cx| {
                            this.state.refresh_all();
                            this.state.refresh_env_report();
                            cx.notify();
                        }))
                        .child("Atualizar"),
                )
                .child(
                    div()
                        .id("btn-new-video")
                        .cursor_pointer()
                        .px(px(13.0))
                        .py(px(6.0))
                        .rounded(px(9.0))
                        .bg(theme::accent_lime())
                        .hover(|s| s.bg(theme::accent_lime_hover()))
                        .text_color(theme::accent_lime_text())
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .on_click(cx.listener(|this, _ev, win, cx| {
                            this.state.open_new_job_modal();
                            win.focus(&this.focus_handle);
                            cx.notify();
                        }))
                        .child("+ Novo Vídeo  [N]"),
                ),
        )
}

fn render_status_banner(app: &DarkOpsApp, cx: &mut Context<DarkOpsApp>) -> Option<impl IntoElement> {
    let banner = app.state.status_banner.as_ref()?;
    let (bg, border_col, text_col) = match banner.tone {
        BannerTone::Info => (theme::bg_panel(), theme::border_strong(), theme::text_secondary()),
        BannerTone::Success => (theme::tint_lime(), theme::accent_lime(), theme::accent_lime()),
        BannerTone::Warning => (theme::tint_amber(), theme::accent_amber(), theme::accent_amber()),
        BannerTone::Error => (theme::tint_rose(), theme::accent_rose(), theme::accent_rose()),
    };

    Some(
        div()
            .rounded(px(10.0))
            .bg(bg)
            .border_1()
            .border_color(border_col)
            .px(px(12.0))
            .py(px(7.0))
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .child(
                div()
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(text_col)
                    .child(SharedString::from(banner.message.clone())),
            )
            .child(
                div()
                    .id("btn-dismiss-banner")
                    .cursor_pointer()
                    .px(px(6.0))
                    .text_xs()
                    .text_color(theme::text_muted())
                    .on_click(cx.listener(|this, _ev, _win, cx| {
                        this.state.status_banner = None;
                        cx.notify();
                    }))
                    .child("×"),
            ),
    )
}

fn render_status_footer(app: &DarkOpsApp, _cx: &mut Context<DarkOpsApp>) -> impl IntoElement {
    div()
        .w_full()
        .h(px(28.0))
        .px(px(16.0))
        .bg(theme::bg_sidebar())
        .border_t_1()
        .border_color(theme::border_subtle())
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .text_xs()
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(12.0))
                .child(
                    div()
                        .text_color(theme::accent_lime())
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("● SQLite WAL"),
                )
                .child(
                    div()
                        .text_color(theme::text_secondary())
                        .child(SharedString::from(format!(
                            "Hoje: ${:.3}",
                            app.state.total_daily_spent_usd
                        ))),
                ),
        )
        .child(
            div()
                .text_color(theme::text_muted())
                .child("[1-5] Telas  •  [N] Novo Vídeo  •  [P] Regra do Canal  •  [Ctrl+V] Colar  •  [R] Atualizar"),
        )
}

// =============================================================================
// Modal 1: + Novo Vídeo (genérico — tema, briefing e URL opcional)
// =============================================================================

fn render_new_job_modal(app: &DarkOpsApp, cx: &mut Context<DarkOpsApp>) -> impl IntoElement {
    let selected_slug = app.state.new_job_channel_slug.clone();

    div()
        .id("new-job-backdrop")
        .absolute()
        .inset_0()
        .bg(theme::modal_backdrop())
        .flex()
        .items_center()
        .justify_center()
        .p(px(24.0))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _ev, _win, cx| {
                this.state.show_new_job_modal = false;
                this.state.active_input = ActiveInput::None;
                cx.notify();
            }),
        )
        .child(
            div()
                .w(px(580.0))
                .rounded(px(18.0))
                .bg(theme::bg_panel())
                .border_1()
                .border_color(theme::border_strong())
                .p(px(20.0))
                .flex()
                .flex_col()
                .gap(px(12.0))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .justify_between()
                        .items_center()
                        .child(
                            div()
                                .text_base()
                                .font_weight(FontWeight::BOLD)
                                .text_color(theme::accent_lime())
                                .child("Novo Ciclo de Vídeo"),
                        )
                        .child(
                            div()
                                .id("btn-close-new-job")
                                .cursor_pointer()
                                .px(px(8.0))
                                .py(px(3.0))
                                .rounded(px(6.0))
                                .bg(theme::bg_surface())
                                .text_xs()
                                .text_color(theme::text_muted())
                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                    this.state.show_new_job_modal = false;
                                    this.state.active_input = ActiveInput::None;
                                    cx.notify();
                                }))
                                .child("ESC"),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .gap(px(6.0))
                        .children(app.state.channels.iter().enumerate().map(|(idx, ch)| {
                            let slug = ch.slug.clone();
                            let active = slug == selected_slug;
                            div()
                                .id(("new-job-ch", idx))
                                .cursor_pointer()
                                .px(px(10.0))
                                .py(px(5.0))
                                .rounded(px(99.0))
                                .bg(if active {
                                    theme::accent_lime()
                                } else {
                                    theme::bg_surface()
                                })
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(if active {
                                    theme::accent_lime_text()
                                } else {
                                    theme::text_secondary()
                                })
                                .on_click(cx.listener(move |this, _ev, _win, cx| {
                                    this.state.new_job_channel_slug = slug.clone();
                                    cx.notify();
                                }))
                                .child(SharedString::from(ch.name.clone()))
                        })),
                )
                .child(render_modal_input(
                    "nj-topic",
                    "Tema / Título do Vídeo",
                    &app.state.new_job_topic,
                    "Ex: Como funciona um motor elétrico",
                    app.state.active_input == ActiveInput::NewJobTopic,
                    ActiveInput::NewJobTopic,
                    false,
                    cx,
                ))
                .child(render_modal_input(
                    "nj-brief",
                    "Briefing Inicial (gravado em bus/00_brief.md — Enter = nova linha)",
                    &app.state.new_job_brief,
                    "Explique o objetivo, público-alvo, formato ou pontos que os agentes devem cobrir...",
                    app.state.active_input == ActiveInput::NewJobBrief,
                    ActiveInput::NewJobBrief,
                    true,
                    cx,
                ))
                .child(render_modal_input(
                    "nj-url",
                    "URL de Referência (opcional)",
                    &app.state.new_job_url,
                    "https://...",
                    app.state.active_input == ActiveInput::NewJobUrl,
                    ActiveInput::NewJobUrl,
                    false,
                    cx,
                ))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .justify_end()
                        .gap(px(8.0))
                        .child(
                            div()
                                .id("btn-nj-cancel")
                                .cursor_pointer()
                                .px(px(12.0))
                                .py(px(7.0))
                                .rounded(px(8.0))
                                .bg(theme::bg_elevated())
                                .text_xs()
                                .text_color(theme::text_secondary())
                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                    this.state.show_new_job_modal = false;
                                    this.state.active_input = ActiveInput::None;
                                    cx.notify();
                                }))
                                .child("Cancelar"),
                        )
                        .child(
                            div()
                                .id("btn-nj-create")
                                .cursor_pointer()
                                .px(px(16.0))
                                .py(px(7.0))
                                .rounded(px(8.0))
                                .bg(theme::accent_lime())
                                .hover(|s| s.bg(theme::accent_lime_hover()))
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(theme::accent_lime_text())
                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                    this.state.create_and_run_job();
                                    cx.notify();
                                }))
                                .child("Iniciar Ciclo"),
                        ),
                ),
        )
}

// =============================================================================
// Modal 2: + Novo Canal Genérico
// =============================================================================

fn render_new_channel_modal(app: &DarkOpsApp, cx: &mut Context<DarkOpsApp>) -> impl IntoElement {
    div()
        .id("new-ch-backdrop")
        .absolute()
        .inset_0()
        .bg(theme::modal_backdrop())
        .flex()
        .items_center()
        .justify_center()
        .p(px(24.0))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _ev, _win, cx| {
                this.state.show_new_channel_modal = false;
                this.state.active_input = ActiveInput::None;
                cx.notify();
            }),
        )
        .child(
            div()
                .w(px(520.0))
                .rounded(px(18.0))
                .bg(theme::bg_panel())
                .border_1()
                .border_color(theme::border_strong())
                .p(px(20.0))
                .flex()
                .flex_col()
                .gap(px(12.0))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .justify_between()
                        .items_center()
                        .child(
                            div()
                                .text_base()
                                .font_weight(FontWeight::BOLD)
                                .text_color(theme::accent_lime())
                                .child("Novo Canal"),
                        )
                        .child(
                            div()
                                .id("btn-close-new-ch")
                                .cursor_pointer()
                                .px(px(8.0))
                                .py(px(3.0))
                                .rounded(px(6.0))
                                .bg(theme::bg_surface())
                                .text_xs()
                                .text_color(theme::text_muted())
                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                    this.state.show_new_channel_modal = false;
                                    this.state.active_input = ActiveInput::None;
                                    cx.notify();
                                }))
                                .child("ESC"),
                        ),
                )
                .child(render_modal_input(
                    "nc-name",
                    "Nome do Canal",
                    &app.state.new_channel_name,
                    "Ex: Meu Canal de Tecnologia",
                    app.state.active_input == ActiveInput::NewChannelName,
                    ActiveInput::NewChannelName,
                    false,
                    cx,
                ))
                .child(render_modal_input(
                    "nc-slug",
                    "Slug (opcional — gerado automaticamente)",
                    &app.state.new_channel_slug,
                    "Ex: meu-canal-tech",
                    app.state.active_input == ActiveInput::NewChannelSlug,
                    ActiveInput::NewChannelSlug,
                    false,
                    cx,
                ))
                .child(render_modal_input(
                    "nc-desc",
                    "Descrição / Estilo do Canal",
                    &app.state.new_channel_desc,
                    "Sobre o que é o canal e qual o tom desejado...",
                    app.state.active_input == ActiveInput::NewChannelDesc,
                    ActiveInput::NewChannelDesc,
                    false,
                    cx,
                ))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .gap(px(10.0))
                        .child(
                            div().flex_1().child(render_modal_input(
                                "nc-budget",
                                "Orçamento Diário (USD)",
                                &app.state.new_channel_budget,
                                "15.0",
                                app.state.active_input == ActiveInput::NewChannelBudget,
                                ActiveInput::NewChannelBudget,
                                false,
                                cx,
                            )),
                        )
                        .child(
                            div().flex_1().child(render_modal_input(
                                "nc-max-job",
                                "Teto por Vídeo (USD)",
                                &app.state.new_channel_max_job,
                                "4.5",
                                app.state.active_input == ActiveInput::NewChannelMaxJob,
                                ActiveInput::NewChannelMaxJob,
                                false,
                                cx,
                            )),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .justify_end()
                        .gap(px(8.0))
                        .child(
                            div()
                                .id("btn-nc-cancel")
                                .cursor_pointer()
                                .px(px(12.0))
                                .py(px(7.0))
                                .rounded(px(8.0))
                                .bg(theme::bg_elevated())
                                .text_xs()
                                .text_color(theme::text_secondary())
                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                    this.state.show_new_channel_modal = false;
                                    this.state.active_input = ActiveInput::None;
                                    cx.notify();
                                }))
                                .child("Cancelar"),
                        )
                        .child(
                            div()
                                .id("btn-nc-create")
                                .cursor_pointer()
                                .px(px(16.0))
                                .py(px(7.0))
                                .rounded(px(8.0))
                                .bg(theme::accent_lime())
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(theme::accent_lime_text())
                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                    this.state.create_new_channel();
                                    cx.notify();
                                }))
                                .child("Criar Canal"),
                        ),
                ),
        )
}

// =============================================================================
// Modal 3: + Regra do Canal (pitfalls.md genérico)
// =============================================================================

fn render_pitfall_modal(app: &DarkOpsApp, cx: &mut Context<DarkOpsApp>) -> impl IntoElement {
    let selected_preset = app.state.pitfall_selected_preset;
    let selected_slug = app.state.pitfall_channel_slug.clone();
    let rule_count = app.state.pitfall_existing_rules.len();
    let (_, selected_feedback) = GENERIC_RULE_PRESETS
        .get(selected_preset)
        .copied()
        .unwrap_or(GENERIC_RULE_PRESETS[0]);

    div()
        .id("pitfall-backdrop")
        .absolute()
        .inset_0()
        .bg(theme::modal_backdrop())
        .flex()
        .items_center()
        .justify_center()
        .p(px(24.0))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _ev, _win, cx| {
                this.state.show_pitfall_modal = false;
                this.state.active_input = ActiveInput::None;
                cx.notify();
            }),
        )
        .child(
            div()
                .w(px(620.0))
                .rounded(px(18.0))
                .bg(theme::bg_panel())
                .border_1()
                .border_color(theme::border_strong())
                .p(px(20.0))
                .flex()
                .flex_col()
                .gap(px(12.0))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .justify_between()
                        .items_center()
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .text_base()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(theme::accent_lime())
                                        .child("Regras Permanentes do Canal"),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme::text_muted())
                                        .child(SharedString::from(format!(
                                            "{rule_count} / {MAX_PITFALL_RULES} regras ativas"
                                        ))),
                                ),
                        )
                        .child(
                            div()
                                .id("btn-close-pitfall")
                                .cursor_pointer()
                                .px(px(8.0))
                                .py(px(3.0))
                                .rounded(px(6.0))
                                .bg(theme::bg_surface())
                                .text_xs()
                                .text_color(theme::text_muted())
                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                    this.state.show_pitfall_modal = false;
                                    this.state.active_input = ActiveInput::None;
                                    cx.notify();
                                }))
                                .child("ESC"),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .gap(px(6.0))
                        .children(app.state.channels.iter().enumerate().map(|(idx, ch)| {
                            let slug = ch.slug.clone();
                            let active = slug == selected_slug;
                            div()
                                .id(("pitfall-ch", idx))
                                .cursor_pointer()
                                .px(px(10.0))
                                .py(px(5.0))
                                .rounded(px(99.0))
                                .bg(if active {
                                    theme::accent_lime()
                                } else {
                                    theme::bg_surface()
                                })
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(if active {
                                    theme::accent_lime_text()
                                } else {
                                    theme::text_secondary()
                                })
                                .on_click(cx.listener(move |this, _ev, _win, cx| {
                                    this.state.select_pitfall_channel(slug.clone());
                                    cx.notify();
                                }))
                                .child(SharedString::from(ch.name.clone()))
                        })),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .gap(px(6.0))
                        .children(GENERIC_RULE_PRESETS.iter().enumerate().map(
                            |(idx, &(lbl, _))| {
                                let active = idx == selected_preset
                                    && app.state.pitfall_custom_text.is_empty();
                                div()
                                    .id(("pitfall-preset", idx))
                                    .cursor_pointer()
                                    .px(px(9.0))
                                    .py(px(5.0))
                                    .rounded(px(8.0))
                                    .bg(if active {
                                        theme::tint_lime()
                                    } else {
                                        theme::bg_surface()
                                    })
                                    .border_1()
                                    .border_color(if active {
                                        theme::accent_lime()
                                    } else {
                                        theme::border()
                                    })
                                    .text_xs()
                                    .text_color(if active {
                                        theme::accent_lime()
                                    } else {
                                        theme::text_secondary()
                                    })
                                    .on_click(cx.listener(move |this, _ev, _win, cx| {
                                        this.state.pitfall_selected_preset = idx;
                                        this.state.pitfall_custom_text.clear();
                                        cx.notify();
                                    }))
                                    .child(lbl)
                            },
                        )),
                )
                .child(render_modal_input(
                    "pitfall-custom",
                    "Nova Regra (ou deixe vazio para usar o atalho selecionado)",
                    &app.state.pitfall_custom_text,
                    selected_feedback,
                    app.state.active_input == ActiveInput::PitfallCustom,
                    ActiveInput::PitfallCustom,
                    false,
                    cx,
                ))
                .when(!app.state.pitfall_existing_rules.is_empty(), |el| {
                    el.child(
                        div()
                            .id("pitfall-existing-scroll")
                            .max_h(px(110.0))
                            .overflow_y_scroll()
                            .rounded(px(9.0))
                            .bg(theme::bg_sidebar())
                            .p(px(9.0))
                            .flex()
                            .flex_col()
                            .gap(px(3.0))
                            .children(app.state.pitfall_existing_rules.iter().map(|r| {
                                div()
                                    .text_xs()
                                    .text_color(theme::text_secondary())
                                    .child(SharedString::from(format!("• {r}")))
                            })),
                    )
                })
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .justify_end()
                        .gap(px(8.0))
                        .child(
                            div()
                                .id("btn-pitfall-close")
                                .cursor_pointer()
                                .px(px(12.0))
                                .py(px(7.0))
                                .rounded(px(8.0))
                                .bg(theme::bg_elevated())
                                .text_xs()
                                .text_color(theme::text_secondary())
                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                    this.state.show_pitfall_modal = false;
                                    this.state.active_input = ActiveInput::None;
                                    cx.notify();
                                }))
                                .child("Fechar"),
                        )
                        .child(
                            div()
                                .id("btn-pitfall-save")
                                .cursor_pointer()
                                .px(px(15.0))
                                .py(px(7.0))
                                .rounded(px(8.0))
                                .bg(theme::accent_lime())
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(theme::accent_lime_text())
                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                    this.state.submit_pitfall_rule();
                                    cx.notify();
                                }))
                                .child("Salvar Regra"),
                        ),
                ),
        )
}

#[allow(clippy::too_many_arguments)]
fn render_modal_input(
    id: &'static str,
    label: &'static str,
    value: &str,
    placeholder: &str,
    active: bool,
    target: ActiveInput,
    multiline: bool,
    cx: &mut Context<DarkOpsApp>,
) -> impl IntoElement {
    let display = if value.is_empty() {
        if active {
            format!("{placeholder}|")
        } else {
            placeholder.to_string()
        }
    } else if active {
        format!("{value}|")
    } else {
        value.to_string()
    };

    div()
        .flex()
        .flex_col()
        .gap(px(4.0))
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme::text_secondary())
                .child(label),
        )
        .child(
            div()
                .id(id)
                .cursor_pointer()
                .when(multiline, |el| el.min_h(px(78.0)))
                .rounded(px(9.0))
                .bg(theme::bg_surface())
                .border_1()
                .border_color(if active {
                    theme::accent_lime()
                } else {
                    theme::border_strong()
                })
                .px(px(10.0))
                .py(px(8.0))
                .text_xs()
                .text_color(if value.is_empty() {
                    theme::text_muted()
                } else {
                    theme::text_primary()
                })
                .on_click(cx.listener(move |this, _ev, win, cx| {
                    this.state.active_input = target;
                    win.focus(&this.focus_handle);
                    cx.notify();
                }))
                .child(SharedString::from(display)),
        )
}
