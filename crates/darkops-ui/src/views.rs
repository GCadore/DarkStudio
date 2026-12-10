use darkops_core::config::MAX_PITFALL_RULES;
use gpui::prelude::*;
use gpui::{div, px, Context, ElementId, FontWeight, SharedString};

use crate::state::{
    BannerTone, CitationTag, JobCardItem, KanbanColumn, MediaCandidate, Screen, TaggedLine,
    NEW_JOB_TOPIC_PRESETS, PITFALL_PRESETS,
};
use crate::theme;
use crate::DarkOpsApp;

/// Root shell layout: floating left sidebar + main workspace + overlay modals.
pub fn render_app(app: &DarkOpsApp, cx: &mut Context<DarkOpsApp>) -> impl IntoElement {
    let show_pitfall_modal = app.state.show_pitfall_modal;
    let show_new_job_modal = app.state.show_new_job_modal;

    div()
        .relative()
        .size_full()
        .bg(theme::bg_canvas())
        .text_color(theme::text_primary())
        .flex()
        .flex_row()
        .p(px(16.0))
        .gap(px(16.0))
        .child(render_sidebar(app, cx))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .min_h_0()
                .flex()
                .flex_col()
                .gap(px(12.0))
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
                            Screen::Kanban => render_kanban_screen(app, cx).into_any_element(),
                            Screen::TextCheckpoint => {
                                render_text_checkpoint_screen(app, cx).into_any_element()
                            }
                            Screen::MediaCheckpoint => {
                                render_media_checkpoint_screen(app, cx).into_any_element()
                            }
                        }),
                ),
        )
        .when(show_pitfall_modal, |root| {
            root.child(render_pitfall_modal(app, cx))
        })
        .when(show_new_job_modal, |root| {
            root.child(render_new_job_modal(app, cx))
        })
}

/// Floating left dark sidebar (`w(px(236.0))`, `rounded(px(20.0))`).
fn render_sidebar(app: &DarkOpsApp, cx: &mut Context<DarkOpsApp>) -> impl IntoElement {
    let active_screen = app.state.screen;
    let selected_channel = app.state.selected_channel.clone();

    let nav_items: &[(Screen, &str, &str)] = &[
        (Screen::Kanban, "Kanban por Canal", "5 colunas • DAG"),
        (
            Screen::TextCheckpoint,
            "Checkpoint de Texto",
            "Dossiê [A]/[I] & Roteiro",
        ),
        (
            Screen::MediaCheckpoint,
            "Checkpoint de Mídia",
            "Áudio • Thumbs • Stills",
        ),
    ];

    div()
        .w(px(236.0))
        .h_full()
        .rounded(px(20.0))
        .bg(theme::bg_panel())
        .border_1()
        .border_color(theme::border())
        .p(px(14.0))
        .flex()
        .flex_col()
        .justify_between()
        .gap(px(14.0))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(16.0))
                // Brand badge
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .px(px(10.0))
                                        .py(px(5.0))
                                        .rounded(px(10.0))
                                        .bg(theme::accent_lime())
                                        .text_color(theme::accent_lime_text())
                                        .font_weight(FontWeight::BOLD)
                                        .text_sm()
                                        .child("DarkOps"),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme::text_muted())
                                        .child("Studio"),
                                ),
                        )
                        .when(app.state.dry_run, |el| {
                            el.child(
                                div()
                                    .px(px(7.0))
                                    .py(px(2.0))
                                    .rounded(px(999.0))
                                    .bg(theme::bubble_olive())
                                    .text_color(theme::accent_lime())
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child("DRY"),
                            )
                        }),
                )
                // Navigation tabs
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme::text_muted())
                                .px(px(6.0))
                                .child("PAINEL"),
                        )
                        .children(nav_items.iter().enumerate().map(|(idx, &(scr, label, sub))| {
                            let is_active = active_screen == scr;
                            div()
                                .id(("nav-tab", idx))
                                .cursor_pointer()
                                .rounded(px(12.0))
                                .px(px(10.0))
                                .py(px(9.0))
                                .bg(if is_active {
                                    theme::bg_elevated()
                                } else {
                                    theme::bg_panel()
                                })
                                .border_1()
                                .border_color(if is_active {
                                    theme::accent_lime()
                                } else {
                                    theme::border()
                                })
                                .hover(|s| s.bg(theme::bg_surface()))
                                .flex()
                                .flex_col()
                                .gap(px(2.0))
                                .on_click(cx.listener(move |this, _ev, _win, cx| {
                                    this.state.screen = scr;
                                    cx.notify();
                                }))
                                .child(
                                    div()
                                        .text_sm()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(if is_active {
                                            theme::accent_lime()
                                        } else {
                                            theme::text_primary()
                                        })
                                        .child(label),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme::text_muted())
                                        .child(sub),
                                )
                        })),
                )
                // Channel selector
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme::text_muted())
                                .px(px(6.0))
                                .child("CANAIS"),
                        )
                        .child({
                            let all_selected = selected_channel.is_none();
                            div()
                                .id("channel-all")
                                .cursor_pointer()
                                .rounded(px(10.0))
                                .px(px(10.0))
                                .py(px(7.0))
                                .bg(if all_selected {
                                    theme::bubble_olive()
                                } else {
                                    theme::bg_surface()
                                })
                                .border_1()
                                .border_color(if all_selected {
                                    theme::accent_lime()
                                } else {
                                    theme::border()
                                })
                                .flex()
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                    this.state.selected_channel = None;
                                    cx.notify();
                                }))
                                .child(
                                    div()
                                        .text_sm()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(if all_selected {
                                            theme::accent_lime()
                                        } else {
                                            theme::text_primary()
                                        })
                                        .child("Todos"),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme::text_muted())
                                        .child(SharedString::from(format!(
                                            "{} jobs",
                                            app.state.jobs.len()
                                        ))),
                                )
                        })
                        .children(app.state.channels.iter().enumerate().map(|(idx, ch)| {
                            let slug = ch.slug.clone();
                            let is_selected = selected_channel.as_deref() == Some(ch.slug.as_str());
                            let over_budget = ch.daily_spent_usd >= ch.daily_budget_usd;
                            div()
                                .id(("channel-row", idx))
                                .cursor_pointer()
                                .rounded(px(10.0))
                                .px(px(10.0))
                                .py(px(7.0))
                                .bg(if is_selected {
                                    theme::bubble_olive()
                                } else {
                                    theme::bg_surface()
                                })
                                .border_1()
                                .border_color(if is_selected {
                                    theme::accent_lime()
                                } else {
                                    theme::border()
                                })
                                .flex()
                                .flex_col()
                                .gap(px(2.0))
                                .on_click(cx.listener(move |this, _ev, _win, cx| {
                                    this.state.selected_channel = Some(slug.clone());
                                    cx.notify();
                                }))
                                .child(
                                    div()
                                        .text_sm()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(if is_selected {
                                            theme::accent_lime()
                                        } else {
                                            theme::text_primary()
                                        })
                                        .child(SharedString::from(ch.name.clone())),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_row()
                                        .justify_between()
                                        .text_xs()
                                        .child(
                                            div()
                                                .text_color(theme::text_muted())
                                                .child(SharedString::from(ch.slug.clone())),
                                        )
                                        .child(
                                            div()
                                                .text_color(if over_budget {
                                                    theme::accent_rose()
                                                } else {
                                                    theme::accent_lime()
                                                })
                                                .child(SharedString::from(format!(
                                                    "${:.2} / ${:.0}",
                                                    ch.daily_spent_usd, ch.daily_budget_usd
                                                ))),
                                        ),
                                )
                        })),
                ),
        )
        // Bottom quick trigger for "Virou Regra"
        .child(
            div()
                .id("sidebar-pitfall-btn")
                .cursor_pointer()
                .rounded(px(12.0))
                .px(px(12.0))
                .py(px(10.0))
                .bg(theme::bubble_olive())
                .border_1()
                .border_color(theme::accent_lime())
                .hover(|s| s.bg(theme::bg_elevated()))
                .flex()
                .flex_col()
                .gap(px(2.0))
                .on_click(cx.listener(|this, _ev, _win, cx| {
                    this.state.open_pitfall_modal();
                    cx.notify();
                }))
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::BOLD)
                        .text_color(theme::accent_lime())
                        .child("+ Virou Regra"),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme::text_muted())
                        .child("Consolidar em pitfalls.md"),
                ),
        )
}

/// Top header bar with Monid wallet balance, daily spend, "+ Virou Regra", and "+ Novo Vídeo".
fn render_top_bar(app: &DarkOpsApp, cx: &mut Context<DarkOpsApp>) -> impl IntoElement {
    let title = match app.state.screen {
        Screen::Kanban => "Dashboard & Kanban por Canal",
        Screen::TextCheckpoint => "Checkpoint de Texto — Dossiê & Roteiro",
        Screen::MediaCheckpoint => "Checkpoint de Mídia — Áudio, Thumbs & Stills",
    };

    let wallet_text = match app.state.monid_wallet_usd {
        Some(bal) => format!("Monid: ${bal:.2}"),
        None if app.state.dry_run => "Monid: Dry-Run".to_string(),
        None => "Monid: --".to_string(),
    };

    let daily_text = format!("Gasto Hoje: ${:.4}", app.state.total_daily_spent_usd);

    div()
        .w_full()
        .rounded(px(16.0))
        .bg(theme::bg_panel())
        .border_1()
        .border_color(theme::border())
        .px(px(16.0))
        .py(px(12.0))
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(12.0))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(
                    div()
                        .text_lg()
                        .font_weight(FontWeight::BOLD)
                        .text_color(theme::text_primary())
                        .child(title),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme::text_muted())
                        .child(SharedString::from(match &app.state.selected_channel {
                            Some(slug) => format!("Filtro ativo: canal '{slug}'"),
                            None => format!(
                                "Exibindo todos os canais ({} ativos • {} jobs)",
                                app.state.channels.len(),
                                app.state.jobs.len()
                            ),
                        })),
                ),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                // Monid wallet badge
                .child(
                    div()
                        .px(px(10.0))
                        .py(px(6.0))
                        .rounded(px(10.0))
                        .bg(theme::bg_surface())
                        .border_1()
                        .border_color(theme::border_strong())
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme::text_primary())
                        .child(SharedString::from(wallet_text)),
                )
                // Daily spend badge
                .child(
                    div()
                        .px(px(10.0))
                        .py(px(6.0))
                        .rounded(px(10.0))
                        .bg(theme::bg_surface())
                        .border_1()
                        .border_color(theme::border_strong())
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme::accent_lime())
                        .child(SharedString::from(daily_text)),
                )
                // Refresh button
                .child(
                    div()
                        .id("btn-refresh")
                        .cursor_pointer()
                        .px(px(10.0))
                        .py(px(6.0))
                        .rounded(px(10.0))
                        .bg(theme::bg_elevated())
                        .border_1()
                        .border_color(theme::border_strong())
                        .hover(|s| s.bg(theme::bg_surface()))
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme::text_primary())
                        .on_click(cx.listener(|this, _ev, _win, cx| {
                            this.state.refresh_all();
                            cx.notify();
                        }))
                        .child("Atualizar"),
                )
                // "+ Virou Regra" button
                .child(
                    div()
                        .id("btn-top-pitfall")
                        .cursor_pointer()
                        .px(px(12.0))
                        .py(px(7.0))
                        .rounded(px(10.0))
                        .bg(theme::bubble_olive())
                        .border_1()
                        .border_color(theme::accent_lime())
                        .hover(|s| s.bg(theme::bg_elevated()))
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .text_color(theme::accent_lime())
                        .on_click(cx.listener(|this, _ev, _win, cx| {
                            this.state.open_pitfall_modal();
                            cx.notify();
                        }))
                        .child("+ Virou Regra"),
                )
                // Electric lime "+ Novo Vídeo" button
                .child(
                    div()
                        .id("btn-new-video")
                        .cursor_pointer()
                        .px(px(14.0))
                        .py(px(7.0))
                        .rounded(px(10.0))
                        .bg(theme::accent_lime())
                        .text_color(theme::accent_lime_text())
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .on_click(cx.listener(|this, _ev, _win, cx| {
                            this.state.show_new_job_modal = true;
                            cx.notify();
                        }))
                        .child("+ Novo Vídeo"),
                ),
        )
}

fn render_status_banner(
    app: &DarkOpsApp,
    cx: &mut Context<DarkOpsApp>,
) -> Option<impl IntoElement> {
    let banner = app.state.status_banner.as_ref()?;
    let accent = match banner.tone {
        BannerTone::Info => theme::border_strong(),
        BannerTone::Success => theme::accent_lime(),
        BannerTone::Warning => theme::accent_amber(),
        BannerTone::Error => theme::accent_rose(),
    };

    Some(
        div()
            .w_full()
            .rounded(px(12.0))
            .bg(theme::bg_surface())
            .border_1()
            .border_color(accent)
            .px(px(14.0))
            .py(px(8.0))
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(12.0))
            .child(
                div()
                    .text_xs()
                    .text_color(theme::text_primary())
                    .child(SharedString::from(banner.message.clone())),
            )
            .child(
                div()
                    .id("btn-dismiss-banner")
                    .cursor_pointer()
                    .text_xs()
                    .text_color(theme::text_muted())
                    .on_click(cx.listener(|this, _ev, _win, cx| {
                        this.state.status_banner = None;
                        cx.notify();
                    }))
                    .child("Fechar"),
            ),
    )
}

// =============================================================================
// Screen 1: Dashboard / Kanban por Canal (5 columns)
// =============================================================================

fn render_kanban_screen(app: &DarkOpsApp, cx: &mut Context<DarkOpsApp>) -> impl IntoElement {
    div()
        .flex_1()
        .min_w_0()
        .min_h_0()
        .flex()
        .flex_row()
        .gap(px(12.0))
        .children(KanbanColumn::ALL.iter().enumerate().map(|(col_idx, &col)| {
            let cards = app.state.jobs_in_column(col);
            render_kanban_column(col_idx, col, &cards, app.state.selected_job_id.as_deref(), cx)
        }))
}

fn render_kanban_column(
    col_idx: usize,
    column: KanbanColumn,
    cards: &[&JobCardItem],
    selected_job_id: Option<&str>,
    cx: &mut Context<DarkOpsApp>,
) -> impl IntoElement {
    div()
        .flex_1()
        .min_w_0()
        .h_full()
        .rounded(px(16.0))
        .bg(theme::bg_panel())
        .border_1()
        .border_color(theme::border())
        .p(px(12.0))
        .flex()
        .flex_col()
        .gap(px(10.0))
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(1.0))
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::BOLD)
                                .text_color(theme::text_primary())
                                .child(column.title()),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme::text_muted())
                                .child(column.subtitle()),
                        ),
                )
                .child(
                    div()
                        .px(px(8.0))
                        .py(px(2.0))
                        .rounded(px(999.0))
                        .bg(theme::bg_elevated())
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme::accent_lime())
                        .child(SharedString::from(cards.len().to_string())),
                ),
        )
        .child(
            div()
                .id(("kanban-col-scroll", col_idx))
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .when(cards.is_empty(), |el| {
                    el.child(
                        div()
                            .rounded(px(12.0))
                            .border_1()
                            .border_color(theme::border())
                            .bg(theme::bg_surface())
                            .p(px(12.0))
                            .text_xs()
                            .text_color(theme::text_muted())
                            .child("Nenhum vídeo nesta etapa."),
                    )
                })
                .children(cards.iter().enumerate().map(|(card_idx, item)| {
                    render_kanban_card(col_idx, card_idx, item, selected_job_id, cx)
                })),
        )
}

fn render_kanban_card(
    col_idx: usize,
    card_idx: usize,
    item: &JobCardItem,
    selected_job_id: Option<&str>,
    cx: &mut Context<DarkOpsApp>,
) -> impl IntoElement {
    let job_id = item.job.id.clone();
    let is_selected = selected_job_id == Some(item.job.id.as_str());
    let topic_display = if item.job.topic.trim().is_empty() {
        "Descoberta de Ideias".to_string()
    } else {
        item.job.topic.clone()
    };
    let status_color = theme::status_color(&item.job.status);
    let cost_badge = format!("${:.4}", item.job.total_cost_usd);
    let stage_pill = item.active_stage.as_str().to_string();

    div()
        .id(ElementId::Name(SharedString::from(format!(
            "kanban-card-{col_idx}-{card_idx}-{}",
            item.job.id
        ))))
        .cursor_pointer()
        .rounded(px(14.0))
        .bg(if is_selected {
            theme::bg_elevated()
        } else {
            theme::bg_surface()
        })
        .border_1()
        .border_color(if is_selected {
            theme::accent_lime()
        } else {
            theme::border_strong()
        })
        .hover(|s| s.border_color(theme::accent_lime()))
        .p(px(11.0))
        .flex()
        .flex_col()
        .gap(px(8.0))
        .on_click(cx.listener(move |this, _ev, _win, cx| {
            this.state.select_job(&job_id, true);
            cx.notify();
        }))
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(6.0))
                .child(
                    div()
                        .px(px(7.0))
                        .py(px(2.0))
                        .rounded(px(8.0))
                        .bg(theme::bg_panel())
                        .text_xs()
                        .text_color(theme::text_muted())
                        .child(SharedString::from(item.job.channel_slug.clone())),
                )
                .child(
                    div()
                        .px(px(7.0))
                        .py(px(2.0))
                        .rounded(px(8.0))
                        .bg(theme::bubble_olive())
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .text_color(theme::accent_lime())
                        .child(SharedString::from(cost_badge)),
                ),
        )
        .child(
            div()
                .text_sm()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme::text_primary())
                .child(SharedString::from(topic_display)),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(6.0))
                .child(
                    div()
                        .px(px(7.0))
                        .py(px(2.0))
                        .rounded(px(8.0))
                        .bg(theme::bg_panel())
                        .border_1()
                        .border_color(theme::border())
                        .text_xs()
                        .text_color(theme::text_muted())
                        .child(SharedString::from(stage_pill)),
                )
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(status_color)
                        .child(theme::status_label(&item.job.status)),
                ),
        )
}

// =============================================================================
// Screen 2: Checkpoint de Texto (02_dossier.md + 03_script.md / risk)
// =============================================================================

fn render_text_checkpoint_screen(app: &DarkOpsApp, cx: &mut Context<DarkOpsApp>) -> impl IntoElement {
    let Some(detail) = &app.state.selected_job_detail else {
        return render_empty_checkpoint(
            "Nenhum job selecionado",
            "Clique em um card no Kanban ou crie um novo vídeo para revisar Dossiê [A]/[I] e Roteiro.",
            cx,
        )
        .into_any_element();
    };

    let text = &app.state.text_checkpoint;
    let monetization_status = text
        .monetization_status
        .as_deref()
        .unwrap_or("pendente");
    let monetization_color = match monetization_status {
        "green" => theme::accent_lime(),
        "yellow" => theme::accent_amber(),
        "red" => theme::accent_rose(),
        _ => theme::text_muted(),
    };

    let metrics_summary = match (text.word_count, text.wpm_target, text.estimated_duration_secs) {
        (Some(words), Some(wpm), Some(secs)) => {
            format!("{words} palavras • {wpm} WPM • ~{secs:.0}s")
        }
        _ => "Métricas de roteiro ainda não calculadas".to_string(),
    };

    div()
        .flex_1()
        .min_w_0()
        .min_h_0()
        .flex()
        .flex_col()
        .gap(px(12.0))
        // Job summary & Risk alerts bar
        .child(
            div()
                .rounded(px(16.0))
                .bg(theme::bg_panel())
                .border_1()
                .border_color(theme::border())
                .p(px(14.0))
                .flex()
                .flex_col()
                .gap(px(10.0))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap(px(12.0))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(2.0))
                                .child(
                                    div()
                                        .text_base()
                                        .font_weight(FontWeight::BOLD)
                                        .child(SharedString::from(format!(
                                            "{} — {}",
                                            detail.job.channel_slug,
                                            if detail.job.topic.is_empty() {
                                                "Descoberta de Ideias"
                                            } else {
                                                &detail.job.topic
                                            }
                                        ))),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme::text_muted())
                                        .child(SharedString::from(format!(
                                            "Job {} • {} • Custo: ${:.4}",
                                            detail.job.id, metrics_summary, detail.job.total_cost_usd
                                        ))),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .px(px(9.0))
                                        .py(px(4.0))
                                        .rounded(px(8.0))
                                        .bg(theme::bubble_olive())
                                        .text_xs()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(theme::accent_lime())
                                        .child(SharedString::from(format!(
                                            "[A] Arquivo: {}",
                                            text.arquivo_count
                                        ))),
                                )
                                .child(
                                    div()
                                        .px(px(9.0))
                                        .py(px(4.0))
                                        .rounded(px(8.0))
                                        .bg(theme::bg_elevated())
                                        .border_1()
                                        .border_color(theme::accent_amber())
                                        .text_xs()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(theme::accent_amber())
                                        .child(SharedString::from(format!(
                                            "[I] Inferência: {}",
                                            text.inferencia_count
                                        ))),
                                )
                                .child(
                                    div()
                                        .px(px(9.0))
                                        .py(px(4.0))
                                        .rounded(px(8.0))
                                        .bg(theme::bg_surface())
                                        .border_1()
                                        .border_color(monetization_color)
                                        .text_xs()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(monetization_color)
                                        .child(SharedString::from(format!(
                                            "Monetização: {}",
                                            monetization_status.to_uppercase()
                                        ))),
                                ),
                        ),
                )
                // Risk / SCP-173 alerts
                .when(
                    text.scp173_alert
                        || !text.policy_flags.is_empty()
                        || text.risk_notes.is_some(),
                    |el| {
                        el.child(
                            div()
                                .rounded(px(12.0))
                                .bg(theme::bg_surface())
                                .border_1()
                                .border_color(if text.scp173_alert || !text.policy_flags.is_empty() {
                                    theme::accent_amber()
                                } else {
                                    theme::border_strong()
                                })
                                .p(px(10.0))
                                .flex()
                                .flex_col()
                                .gap(px(4.0))
                                .when(text.scp173_alert, |box_el| {
                                    box_el.child(
                                        div()
                                            .text_xs()
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(theme::accent_amber())
                                            .child("ALERTA SCP-173 / COPYRIGHT: Proibido usar a imagem original 'Untitled 2004' (Izumi Kato). Usar apenas releitura original CC BY-SA."),
                                    )
                                })
                                .when(!text.policy_flags.is_empty(), |box_el| {
                                    box_el.child(
                                        div()
                                            .text_xs()
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(theme::accent_rose())
                                            .child(SharedString::from(format!(
                                                "Alertas de Política YouTube: {}",
                                                text.policy_flags.join(" • ")
                                            ))),
                                    )
                                })
                                .children(text.risk_notes.as_ref().map(|notes| {
                                    div()
                                        .text_xs()
                                        .text_color(theme::text_muted())
                                        .child(SharedString::from(format!("Parecer Risk Check: {notes}")))
                                })),
                        )
                    },
                ),
        )
        // Two-pane artifact reader: 02_dossier.md & 03_script.md
        .child(
            div()
                .flex_1()
                .min_w_0()
                .min_h_0()
                .flex()
                .flex_row()
                .gap(px(12.0))
                .child(render_tagged_document_pane(
                    "dossier-scroll",
                    "Dossiê Factual (02_dossier.md)",
                    text.dossier_exists,
                    &text.dossier_lines,
                ))
                .child(render_tagged_document_pane(
                    "script-scroll",
                    "Roteiro POV (03_script.md)",
                    text.script_exists,
                    &text.script_lines,
                )),
        )
        // Action bar
        .child(
            div()
                .rounded(px(16.0))
                .bg(theme::bg_panel())
                .border_1()
                .border_color(theme::border())
                .px(px(14.0))
                .py(px(12.0))
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_xs()
                        .text_color(theme::text_muted())
                        .child("Aprovar avança o DAG automaticamente para a próxima etapa."),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            div()
                                .id("btn-text-pitfall")
                                .cursor_pointer()
                                .px(px(12.0))
                                .py(px(8.0))
                                .rounded(px(10.0))
                                .bg(theme::bubble_olive())
                                .border_1()
                                .border_color(theme::accent_lime())
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(theme::accent_lime())
                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                    this.state.open_pitfall_modal();
                                    cx.notify();
                                }))
                                .child("Virou Regra"),
                        )
                        .child(
                            div()
                                .id("btn-text-discard")
                                .cursor_pointer()
                                .px(px(12.0))
                                .py(px(8.0))
                                .rounded(px(10.0))
                                .bg(theme::bg_surface())
                                .border_1()
                                .border_color(theme::accent_rose())
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(theme::accent_rose())
                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                    this.state.discard_current_job(Screen::TextCheckpoint);
                                    cx.notify();
                                }))
                                .child("Descartar"),
                        )
                        .child(
                            div()
                                .id("btn-text-retry")
                                .cursor_pointer()
                                .px(px(12.0))
                                .py(px(8.0))
                                .rounded(px(10.0))
                                .bg(theme::bg_elevated())
                                .border_1()
                                .border_color(theme::border_strong())
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme::text_primary())
                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                    this.state.retry_current_checkpoint(Screen::TextCheckpoint);
                                    cx.notify();
                                }))
                                .child("Refazer (Retry)"),
                        )
                        .child(
                            div()
                                .id("btn-text-approve")
                                .cursor_pointer()
                                .px(px(16.0))
                                .py(px(8.0))
                                .rounded(px(10.0))
                                .bg(theme::accent_lime())
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(theme::accent_lime_text())
                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                    this.state.approve_current_checkpoint(Screen::TextCheckpoint);
                                    cx.notify();
                                }))
                                .child("Aprovar"),
                        ),
                ),
        )
        .into_any_element()
}

fn render_tagged_document_pane(
    scroll_id: &'static str,
    title: &'static str,
    exists: bool,
    lines: &[TaggedLine],
) -> impl IntoElement {
    div()
        .flex_1()
        .min_w_0()
        .h_full()
        .rounded(px(16.0))
        .bg(theme::bg_panel())
        .border_1()
        .border_color(theme::border())
        .p(px(14.0))
        .flex()
        .flex_col()
        .gap(px(10.0))
        .child(
            div()
                .text_sm()
                .font_weight(FontWeight::BOLD)
                .text_color(theme::text_primary())
                .child(title),
        )
        .child(
            div()
                .id(scroll_id)
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .gap(px(5.0))
                .when(!exists || lines.is_empty(), |el| {
                    el.child(
                        div()
                            .rounded(px(10.0))
                            .bg(theme::bg_surface())
                            .p(px(12.0))
                            .text_xs()
                            .text_color(theme::text_muted())
                            .child("Artefato ainda não gerado para este job."),
                    )
                })
                .children(lines.iter().map(|line| {
                    let row_bg = match line.tag {
                        CitationTag::ArquivoOficial => theme::bubble_olive(),
                        CitationTag::Inferencia => theme::bg_elevated(),
                        CitationTag::Both => theme::bubble_olive(),
                        CitationTag::None => theme::bg_panel(),
                    };

                    div()
                        .rounded(px(8.0))
                        .bg(row_bg)
                        .px(px(8.0))
                        .py(px(4.0))
                        .flex()
                        .flex_row()
                        .items_start()
                        .gap(px(8.0))
                        .when(
                            matches!(line.tag, CitationTag::ArquivoOficial | CitationTag::Both),
                            |el| {
                                el.child(
                                    div()
                                        .px(px(6.0))
                                        .py(px(1.0))
                                        .rounded(px(6.0))
                                        .bg(theme::accent_lime())
                                        .text_color(theme::accent_lime_text())
                                        .text_xs()
                                        .font_weight(FontWeight::BOLD)
                                        .child("[A]"),
                                )
                            },
                        )
                        .when(
                            matches!(line.tag, CitationTag::Inferencia | CitationTag::Both),
                            |el| {
                                el.child(
                                    div()
                                        .px(px(6.0))
                                        .py(px(1.0))
                                        .rounded(px(6.0))
                                        .bg(theme::accent_amber())
                                        .text_color(theme::accent_lime_text())
                                        .text_xs()
                                        .font_weight(FontWeight::BOLD)
                                        .child("[I]"),
                                )
                            },
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_xs()
                                .text_color(theme::text_primary())
                                .child(SharedString::from(if line.text.is_empty() {
                                    " ".to_string()
                                } else {
                                    line.text.clone()
                                })),
                        )
                })),
        )
}

// =============================================================================
// Screen 3: Checkpoint de Mídia (Audio Preview + Thumbs + Blender Stills)
// =============================================================================

fn render_media_checkpoint_screen(
    app: &DarkOpsApp,
    cx: &mut Context<DarkOpsApp>,
) -> impl IntoElement {
    let Some(detail) = &app.state.selected_job_detail else {
        return render_empty_checkpoint(
            "Nenhum job selecionado",
            "Selecione um job no Kanban para auditar prévia de áudio, thumbnails e stills Blender.",
            cx,
        )
        .into_any_element();
    };

    let media = &app.state.media_checkpoint;
    let audio_status = if !media.audio_preview_exists {
        "audio/preview.mp3 ainda não gerado".to_string()
    } else if media.audio_preview_is_dry_run {
        "Modo dry-run: placeholder local (sem áudio real)".to_string()
    } else {
        format!(
            "Pronto para reprodução • voz {} ({} chars)",
            media.audio_voice_id.as_deref().unwrap_or("padrão"),
            media.audio_characters.unwrap_or(0)
        )
    };

    div()
        .flex_1()
        .min_w_0()
        .min_h_0()
        .flex()
        .flex_col()
        .gap(px(12.0))
        // Audio preview bar
        .child(
            div()
                .rounded(px(16.0))
                .bg(theme::bg_panel())
                .border_1()
                .border_color(theme::border())
                .p(px(14.0))
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(12.0))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(3.0))
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::BOLD)
                                .child(SharedString::from(format!(
                                    "Prévia de Áudio — {}",
                                    detail.job.id
                                ))),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(if media.audio_preview_is_dry_run {
                                    theme::accent_amber()
                                } else {
                                    theme::text_muted()
                                })
                                .child(SharedString::from(audio_status)),
                        ),
                )
                .child(
                    div()
                        .id("btn-play-audio")
                        .cursor_pointer()
                        .px(px(14.0))
                        .py(px(8.0))
                        .rounded(px(10.0))
                        .bg(theme::bg_elevated())
                        .border_1()
                        .border_color(theme::accent_lime())
                        .hover(|s| s.bg(theme::bubble_olive()))
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .text_color(theme::accent_lime())
                        .on_click(cx.listener(|this, _ev, _win, cx| {
                            this.state.play_audio_preview();
                            cx.notify();
                        }))
                        .child("Tocar Prévia de Áudio"),
                ),
        )
        // Thumbs + Blender Stills visual grids
        .child(
            div()
                .flex_1()
                .min_w_0()
                .min_h_0()
                .flex()
                .flex_row()
                .gap(px(12.0))
                .child(render_media_grid_pane(
                    "thumbs-grid-scroll",
                    "Thumbnails (05b_thumbs.json / thumbs/)",
                    media.vision_reason.as_deref(),
                    &media.thumbs,
                    media.selected_thumb_idx,
                    true,
                    cx,
                ))
                .child(render_media_grid_pane(
                    "stills-grid-scroll",
                    "Blender Stills (06_stills_preview.json / renders/preview/)",
                    None,
                    &media.stills,
                    media.selected_still_idx,
                    false,
                    cx,
                )),
        )
        // Action bar
        .child(
            div()
                .rounded(px(16.0))
                .bg(theme::bg_panel())
                .border_1()
                .border_color(theme::border())
                .px(px(14.0))
                .py(px(12.0))
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_xs()
                        .text_color(theme::text_muted())
                        .child("Clique nos cards acima para selecionar a thumb e o still vencedores."),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            div()
                                .id("btn-media-pitfall")
                                .cursor_pointer()
                                .px(px(12.0))
                                .py(px(8.0))
                                .rounded(px(10.0))
                                .bg(theme::bubble_olive())
                                .border_1()
                                .border_color(theme::accent_lime())
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(theme::accent_lime())
                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                    this.state.open_pitfall_modal();
                                    cx.notify();
                                }))
                                .child("Virou Regra"),
                        )
                        .child(
                            div()
                                .id("btn-media-retry")
                                .cursor_pointer()
                                .px(px(12.0))
                                .py(px(8.0))
                                .rounded(px(10.0))
                                .bg(theme::bg_elevated())
                                .border_1()
                                .border_color(theme::border_strong())
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme::text_primary())
                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                    this.state.retry_current_checkpoint(Screen::MediaCheckpoint);
                                    cx.notify();
                                }))
                                .child("Refazer"),
                        )
                        .child(
                            div()
                                .id("btn-media-approve")
                                .cursor_pointer()
                                .px(px(16.0))
                                .py(px(8.0))
                                .rounded(px(10.0))
                                .bg(theme::accent_lime())
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(theme::accent_lime_text())
                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                    this.state.approve_current_checkpoint(Screen::MediaCheckpoint);
                                    cx.notify();
                                }))
                                .child("Aprovar Mídia"),
                        ),
                ),
        )
        .into_any_element()
}

fn render_media_grid_pane(
    scroll_id: &'static str,
    title: &'static str,
    vision_note: Option<&str>,
    items: &[MediaCandidate],
    selected_idx: Option<usize>,
    is_thumb_grid: bool,
    cx: &mut Context<DarkOpsApp>,
) -> impl IntoElement {
    div()
        .flex_1()
        .min_w_0()
        .h_full()
        .rounded(px(16.0))
        .bg(theme::bg_panel())
        .border_1()
        .border_color(theme::border())
        .p(px(14.0))
        .flex()
        .flex_col()
        .gap(px(10.0))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(3.0))
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::BOLD)
                        .text_color(theme::text_primary())
                        .child(title),
                )
                .children(vision_note.map(|note| {
                    div()
                        .text_xs()
                        .text_color(theme::accent_lime())
                        .child(SharedString::from(format!("Vision Filter: {note}")))
                })),
        )
        .child(
            div()
                .id(scroll_id)
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap(px(10.0))
                .when(items.is_empty(), |el| {
                    el.child(
                        div()
                            .w_full()
                            .rounded(px(12.0))
                            .bg(theme::bg_surface())
                            .border_1()
                            .border_color(theme::border())
                            .p(px(14.0))
                            .text_xs()
                            .text_color(theme::text_muted())
                            .child("Nenhum arquivo visual gerado ainda nesta etapa."),
                    )
                })
                .children(items.iter().enumerate().map(|(idx, cand)| {
                    let is_selected = selected_idx == Some(idx);
                    div()
                        .id(ElementId::Name(SharedString::from(format!(
                            "media-item-{}-{}",
                            if is_thumb_grid { "thumb" } else { "still" },
                            idx
                        ))))
                        .cursor_pointer()
                        .w(px(210.0))
                        .rounded(px(14.0))
                        .bg(if is_selected {
                            theme::bubble_olive()
                        } else {
                            theme::bg_surface()
                        })
                        .border_1()
                        .border_color(if is_selected {
                            theme::accent_lime()
                        } else {
                            theme::border_strong()
                        })
                        .p(px(10.0))
                        .flex()
                        .flex_col()
                        .gap(px(8.0))
                        .on_click(cx.listener(move |this, _ev, _win, cx| {
                            if is_thumb_grid {
                                this.state.media_checkpoint.selected_thumb_idx = Some(idx);
                            } else {
                                this.state.media_checkpoint.selected_still_idx = Some(idx);
                            }
                            cx.notify();
                        }))
                        // Visual frame placeholder with status
                        .child(
                            div()
                                .h(px(104.0))
                                .w_full()
                                .rounded(px(10.0))
                                .bg(theme::bg_canvas())
                                .border_1()
                                .border_color(theme::border())
                                .p(px(8.0))
                                .flex()
                                .flex_col()
                                .justify_between()
                                .child(
                                    div()
                                        .flex()
                                        .flex_row()
                                        .justify_between()
                                        .items_center()
                                        .child(
                                            div()
                                                .text_xs()
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(if cand.exists {
                                                    theme::accent_lime()
                                                } else {
                                                    theme::accent_amber()
                                                })
                                                .child(if cand.exists { "PRONTO" } else { "DRY-RUN" }),
                                        )
                                        .when(cand.is_recommended, |b| {
                                            b.child(
                                                div()
                                                    .px(px(6.0))
                                                    .py(px(1.0))
                                                    .rounded(px(6.0))
                                                    .bg(theme::accent_lime())
                                                    .text_color(theme::accent_lime_text())
                                                    .text_xs()
                                                    .font_weight(FontWeight::BOLD)
                                                    .child("VISION TOP"),
                                            )
                                        }),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme::text_muted())
                                        .child(SharedString::from(
                                            cand.dimensions
                                                .clone()
                                                .unwrap_or_else(|| "16:9 Preview".to_string()),
                                        )),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(theme::text_primary())
                                        .child(SharedString::from(cand.label.clone())),
                                )
                                .when(is_selected, |b| {
                                    b.child(
                                        div()
                                            .text_xs()
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(theme::accent_lime())
                                            .child("ATIVO"),
                                    )
                                }),
                        )
                })),
        )
}

fn render_empty_checkpoint(
    title: &'static str,
    subtitle: &'static str,
    cx: &mut Context<DarkOpsApp>,
) -> impl IntoElement {
    div()
        .flex_1()
        .rounded(px(16.0))
        .bg(theme::bg_panel())
        .border_1()
        .border_color(theme::border())
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(10.0))
        .child(
            div()
                .text_base()
                .font_weight(FontWeight::BOLD)
                .text_color(theme::text_primary())
                .child(title),
        )
        .child(
            div()
                .text_xs()
                .text_color(theme::text_muted())
                .child(subtitle),
        )
        .child(
            div()
                .id("btn-back-kanban")
                .cursor_pointer()
                .px(px(14.0))
                .py(px(8.0))
                .rounded(px(10.0))
                .bg(theme::accent_lime())
                .text_xs()
                .font_weight(FontWeight::BOLD)
                .text_color(theme::accent_lime_text())
                .on_click(cx.listener(|this, _ev, _win, cx| {
                    this.state.screen = Screen::Kanban;
                    cx.notify();
                }))
                .child("Voltar para o Kanban"),
        )
}

// =============================================================================
// Screen 4: Overlay Modal "Virou Regra" (`show_pitfall_modal: bool`)
// =============================================================================

fn render_pitfall_modal(app: &DarkOpsApp, cx: &mut Context<DarkOpsApp>) -> impl IntoElement {
    let selected_preset = app.state.pitfall_selected_preset;
    let selected_slug = app.state.pitfall_channel_slug.clone();
    let rule_count = app.state.pitfall_existing_rules.len();
    let (_, selected_feedback) = PITFALL_PRESETS
        .get(selected_preset)
        .copied()
        .unwrap_or(PITFALL_PRESETS[0]);

    div()
        .absolute()
        .inset_0()
        .bg(theme::modal_backdrop())
        .flex()
        .items_center()
        .justify_center()
        .p(px(24.0))
        .child(
            div()
                .w(px(640.0))
                .rounded(px(20.0))
                .bg(theme::bg_panel())
                .border_1()
                .border_color(theme::accent_lime())
                .p(px(20.0))
                .flex()
                .flex_col()
                .gap(px(14.0))
                // Header
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(2.0))
                                .child(
                                    div()
                                        .text_lg()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(theme::accent_lime())
                                        .child("Virou Regra — Memória Editorial"),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme::text_muted())
                                        .child(SharedString::from(format!(
                                            "Consolida diretamente em skills/pitfalls.md ({rule_count} / {MAX_PITFALL_RULES} regras)"
                                        ))),
                                ),
                        )
                        .child(
                            div()
                                .id("btn-close-pitfall-x")
                                .cursor_pointer()
                                .px(px(10.0))
                                .py(px(4.0))
                                .rounded(px(8.0))
                                .bg(theme::bg_surface())
                                .text_xs()
                                .text_color(theme::text_muted())
                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                    this.state.show_pitfall_modal = false;
                                    cx.notify();
                                }))
                                .child("Fechar"),
                        ),
                )
                // Channel chips
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .gap(px(8.0))
                        .children(app.state.channels.iter().enumerate().map(|(idx, ch)| {
                            let slug = ch.slug.clone();
                            let active = slug == selected_slug;
                            div()
                                .id(("pitfall-ch", idx))
                                .cursor_pointer()
                                .px(px(10.0))
                                .py(px(5.0))
                                .rounded(px(999.0))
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
                                    theme::text_primary()
                                })
                                .on_click(cx.listener(move |this, _ev, _win, cx| {
                                    this.state.select_pitfall_channel(slug.clone());
                                    cx.notify();
                                }))
                                .child(SharedString::from(ch.name.clone()))
                        })),
                )
                // Preset rule chips
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme::text_muted())
                                .child("Selecione uma diretriz rápida para consolidar:"),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .flex_wrap()
                                .gap(px(8.0))
                                .children(PITFALL_PRESETS.iter().enumerate().map(
                                    |(idx, &(chip_label, _))| {
                                        let is_active = idx == selected_preset;
                                        div()
                                            .id(("pitfall-preset", idx))
                                            .cursor_pointer()
                                            .px(px(10.0))
                                            .py(px(6.0))
                                            .rounded(px(10.0))
                                            .bg(if is_active {
                                                theme::bubble_olive()
                                            } else {
                                                theme::bg_surface()
                                            })
                                            .border_1()
                                            .border_color(if is_active {
                                                theme::accent_lime()
                                            } else {
                                                theme::border_strong()
                                            })
                                            .text_xs()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(if is_active {
                                                theme::accent_lime()
                                            } else {
                                                theme::text_primary()
                                            })
                                            .on_click(cx.listener(move |this, _ev, _win, cx| {
                                                this.state.pitfall_selected_preset = idx;
                                                cx.notify();
                                            }))
                                            .child(chip_label)
                                    },
                                )),
                        ),
                )
                // Preview of selected feedback
                .child(
                    div()
                        .rounded(px(12.0))
                        .bg(theme::bg_surface())
                        .border_1()
                        .border_color(theme::border_strong())
                        .p(px(12.0))
                        .text_xs()
                        .text_color(theme::text_primary())
                        .child(selected_feedback),
                )
                // Last saved confirmation
                .children(app.state.pitfall_last_result.as_ref().map(|res| {
                    div()
                        .rounded(px(12.0))
                        .bg(theme::bubble_olive())
                        .border_1()
                        .border_color(theme::accent_lime())
                        .p(px(10.0))
                        .text_xs()
                        .text_color(theme::accent_lime())
                        .child(SharedString::from(format!(
                            "Salvo ({} / {}): {}",
                            res.total_rules, MAX_PITFALL_RULES, res.consolidated_rule
                        )))
                }))
                // Footer buttons
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .justify_end()
                        .gap(px(8.0))
                        .child(
                            div()
                                .id("btn-pitfall-cancel")
                                .cursor_pointer()
                                .px(px(12.0))
                                .py(px(8.0))
                                .rounded(px(10.0))
                                .bg(theme::bg_elevated())
                                .text_xs()
                                .text_color(theme::text_primary())
                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                    this.state.show_pitfall_modal = false;
                                    cx.notify();
                                }))
                                .child("Cancelar"),
                        )
                        .child(
                            div()
                                .id("btn-pitfall-save")
                                .cursor_pointer()
                                .px(px(16.0))
                                .py(px(8.0))
                                .rounded(px(10.0))
                                .bg(theme::accent_lime())
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(theme::accent_lime_text())
                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                    this.state.submit_pitfall_rule();
                                    cx.notify();
                                }))
                                .child("Consolidar em pitfalls.md"),
                        ),
                ),
        )
}

// =============================================================================
// Overlay Modal "+ Novo Vídeo" (`show_new_job_modal: bool`)
// =============================================================================

fn render_new_job_modal(app: &DarkOpsApp, cx: &mut Context<DarkOpsApp>) -> impl IntoElement {
    let selected_slug = app.state.new_job_channel_slug.clone();
    let selected_topic = app.state.new_job_topic_preset_idx;

    div()
        .absolute()
        .inset_0()
        .bg(theme::modal_backdrop())
        .flex()
        .items_center()
        .justify_center()
        .p(px(24.0))
        .child(
            div()
                .w(px(560.0))
                .rounded(px(20.0))
                .bg(theme::bg_panel())
                .border_1()
                .border_color(theme::accent_lime())
                .p(px(20.0))
                .flex()
                .flex_col()
                .gap(px(14.0))
                .child(
                    div()
                        .text_lg()
                        .font_weight(FontWeight::BOLD)
                        .text_color(theme::accent_lime())
                        .child("Novo Vídeo — Iniciar Pipeline DAG"),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme::text_muted())
                                .child("Canal:"),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .flex_wrap()
                                .gap(px(8.0))
                                .children(app.state.channels.iter().enumerate().map(|(idx, ch)| {
                                    let slug = ch.slug.clone();
                                    let active = slug == selected_slug;
                                    div()
                                        .id(("new-job-ch", idx))
                                        .cursor_pointer()
                                        .px(px(10.0))
                                        .py(px(6.0))
                                        .rounded(px(999.0))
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
                                            theme::text_primary()
                                        })
                                        .on_click(cx.listener(move |this, _ev, _win, cx| {
                                            this.state.new_job_channel_slug = slug.clone();
                                            cx.notify();
                                        }))
                                        .child(SharedString::from(ch.name.clone()))
                                })),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme::text_muted())
                                .child("Tema inicial:"),
                        )
                        .children(NEW_JOB_TOPIC_PRESETS.iter().enumerate().map(
                            |(idx, &(label, _, _))| {
                                let active = idx == selected_topic;
                                div()
                                    .id(("new-job-topic", idx))
                                    .cursor_pointer()
                                    .rounded(px(10.0))
                                    .px(px(10.0))
                                    .py(px(8.0))
                                    .bg(if active {
                                        theme::bubble_olive()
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
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(if active {
                                        theme::accent_lime()
                                    } else {
                                        theme::text_primary()
                                    })
                                    .on_click(cx.listener(move |this, _ev, _win, cx| {
                                        this.state.new_job_topic_preset_idx = idx;
                                        cx.notify();
                                    }))
                                    .child(label)
                            },
                        )),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .justify_end()
                        .gap(px(8.0))
                        .child(
                            div()
                                .id("btn-new-job-cancel")
                                .cursor_pointer()
                                .px(px(12.0))
                                .py(px(8.0))
                                .rounded(px(10.0))
                                .bg(theme::bg_elevated())
                                .text_xs()
                                .text_color(theme::text_primary())
                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                    this.state.show_new_job_modal = false;
                                    cx.notify();
                                }))
                                .child("Cancelar"),
                        )
                        .child(
                            div()
                                .id("btn-new-job-create")
                                .cursor_pointer()
                                .px(px(16.0))
                                .py(px(8.0))
                                .rounded(px(10.0))
                                .bg(theme::accent_lime())
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(theme::accent_lime_text())
                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                    this.state.create_and_run_preset_job();
                                    cx.notify();
                                }))
                                .child("Criar & Rodar"),
                        ),
                ),
        )
}
