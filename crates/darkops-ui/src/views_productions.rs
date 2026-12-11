use std::path::PathBuf;

use gpui::prelude::*;
use gpui::{div, img, px, relative, Context, FontWeight, ObjectFit, SharedString};

use crate::state::ActiveInput;
use crate::theme;
use crate::DarkOpsApp;

/// Tela 1: Produções — Lista de ciclos de vídeo, stepper dinâmico dos agentes,
/// inspetor/editor do barramento de arquivos (`bus/`) e auditoria de limpeza de contexto.
pub fn render_productions_screen(
    app: &DarkOpsApp,
    cx: &mut Context<DarkOpsApp>,
) -> impl IntoElement {
    let jobs = app.state.filtered_jobs();
    let selected_id = app.state.selected_job_id.clone();

    div()
        .flex_1()
        .min_w_0()
        .min_h_0()
        .flex()
        .flex_row()
        .gap(px(10.0))
        // Coluna esquerda: lista de ciclos
        .child(
            div()
                .w(px(300.0))
                .h_full()
                .rounded(px(14.0))
                .bg(theme::bg_panel())
                .border_1()
                .border_color(theme::border())
                .p(px(12.0))
                .flex()
                .flex_col()
                .gap(px(8.0))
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
                                .text_color(theme::text_muted())
                                .child(SharedString::from(format!(
                                    "CICLOS DE VÍDEO ({})",
                                    jobs.len()
                                ))),
                        )
                        .child(
                            div()
                                .id("prod-quick-new-btn")
                                .cursor_pointer()
                                .px(px(8.0))
                                .py(px(3.0))
                                .rounded(px(6.0))
                                .bg(theme::tint_lime())
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(theme::accent_lime())
                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                    this.state.open_new_job_modal();
                                    cx.notify();
                                }))
                                .child("+ Novo"),
                        ),
                )
                .child(
                    div()
                        .id("prod-jobs-scroll")
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .when(jobs.is_empty(), |el| {
                            el.child(
                                div()
                                    .rounded(px(10.0))
                                    .bg(theme::bg_surface())
                                    .border_1()
                                    .border_color(theme::border_subtle())
                                    .p(px(12.0))
                                    .flex()
                                    .flex_col()
                                    .gap(px(6.0))
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(theme::text_primary())
                                            .child("Nenhum ciclo criado ainda"),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(theme::text_muted())
                                            .child("Clique em '+ Novo Vídeo [N]' para iniciar um ciclo de produção."),
                                    ),
                            )
                        })
                        .children(jobs.into_iter().enumerate().map(|(idx, card)| {
                            let jid = card.job.id.clone();
                            let is_sel = selected_id.as_deref() == Some(jid.as_str());
                            let status_col = theme::status_color(&card.job.status);
                            let cleared = card.job.context_cleared != 0;
                            let ratio = (card.completed_agents as f32
                                / card.total_agents.max(1) as f32)
                                .clamp(0.05, 1.0);

                            div()
                                .id(("prod-job-card", idx))
                                .cursor_pointer()
                                .rounded(px(10.0))
                                .p(px(10.0))
                                .bg(if is_sel {
                                    theme::bg_elevated()
                                } else {
                                    theme::bg_surface()
                                })
                                .border_1()
                                .border_color(if is_sel {
                                    theme::accent_lime()
                                } else if card.job.status == "waiting_approval" {
                                    theme::accent_amber()
                                } else {
                                    theme::border_subtle()
                                })
                                .hover(|s| s.bg(theme::bg_hover()))
                                .flex()
                                .flex_col()
                                .gap(px(5.0))
                                .on_click(cx.listener(move |this, _ev, _win, cx| {
                                    this.state.select_job(&jid);
                                    cx.notify();
                                }))
                                .child(
                                    div()
                                        .flex()
                                        .flex_row()
                                        .justify_between()
                                        .items_center()
                                        .child(
                                            div()
                                                .text_xs()
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(theme::text_muted())
                                                .child(SharedString::from(format!(
                                                    "#{}",
                                                    card.job.channel_slug
                                                ))),
                                        )
                                        .child(
                                            div()
                                                .px(px(6.0))
                                                .py(px(1.0))
                                                .rounded(px(5.0))
                                                .bg(theme::context_badge_tint(cleared))
                                                .text_xs()
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(theme::context_badge_color(cleared))
                                                .child(if cleared {
                                                    "Contexto limpo"
                                                } else {
                                                    "Em ciclo"
                                                }),
                                        ),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(theme::text_primary())
                                        .child(SharedString::from(card.job.topic.clone())),
                                )
                                .child(
                                    div()
                                        .h(px(3.0))
                                        .w_full()
                                        .rounded(px(99.0))
                                        .bg(theme::bg_panel())
                                        .overflow_hidden()
                                        .child(div().h_full().w(relative(ratio)).bg(status_col)),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_row()
                                        .justify_between()
                                        .text_xs()
                                        .child(
                                            div()
                                                .text_color(status_col)
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .child(SharedString::from(format!(
                                                    "{} • {}/{}",
                                                    theme::status_label(&card.job.status),
                                                    card.completed_agents,
                                                    card.total_agents
                                                ))),
                                        )
                                        .child(
                                            div()
                                                .text_color(theme::text_muted())
                                                .child(SharedString::from(format!(
                                                    "${:.3}",
                                                    card.job.total_cost_usd
                                                ))),
                                        ),
                                )
                        })),
                ),
        )
        // Coluna direita: inspetor completo do ciclo selecionado
        .child(render_cycle_inspector(app, cx))
}

fn render_cycle_inspector(app: &DarkOpsApp, cx: &mut Context<DarkOpsApp>) -> impl IntoElement {
    let Some(detail) = &app.state.selected_job_detail else {
        return div()
            .flex_1()
            .min_w_0()
            .rounded(px(14.0))
            .bg(theme::bg_panel())
            .border_1()
            .border_color(theme::border())
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(12.0))
            .child(
                div()
                    .text_base()
                    .font_weight(FontWeight::BOLD)
                    .text_color(theme::text_primary())
                    .child("Nenhum ciclo selecionado"),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(theme::text_muted())
                    .child("Crie um canal genérico (se desejar), personalize seus agentes e dispare um vídeo."),
            )
            .child(
                div()
                    .id("prod-empty-new-video")
                    .cursor_pointer()
                    .px(px(14.0))
                    .py(px(8.0))
                    .rounded(px(9.0))
                    .bg(theme::accent_lime())
                    .text_xs()
                    .font_weight(FontWeight::BOLD)
                    .text_color(theme::accent_lime_text())
                    .on_click(cx.listener(|this, _ev, _win, cx| {
                        this.state.open_new_job_modal();
                        cx.notify();
                    }))
                    .child("+ Novo Vídeo  [N]"),
            )
            .into_any_element();
    };

    let job = &detail.job;
    let cleared = job.context_cleared != 0;
    let status_col = theme::status_color(&job.status);
    let active_agent_name = detail
        .stages
        .iter()
        .find(|s| s.status == "waiting_approval")
        .map(|s| s.stage.clone());
    let has_waiting = active_agent_name.is_some();
    let can_run = matches!(job.status.as_str(), "queued" | "failed");
    let job_id_run = job.id.clone();

    div()
        .flex_1()
        .min_w_0()
        .min_h_0()
        .flex()
        .flex_col()
        .gap(px(10.0))
        // 1. Cabeçalho do ciclo + Stepper dinâmico dos agentes
        .child(
            div()
                .rounded(px(14.0))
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
                        .justify_between()
                        .items_center()
                        .gap(px(10.0))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(2.0))
                                .child(
                                    div()
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .gap(px(8.0))
                                        .child(
                                            div()
                                                .text_sm()
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(theme::text_primary())
                                                .child(SharedString::from(job.topic.clone())),
                                        )
                                        .child(
                                            div()
                                                .px(px(7.0))
                                                .py(px(2.0))
                                                .rounded(px(6.0))
                                                .bg(theme::status_tint(&job.status))
                                                .text_xs()
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(status_col)
                                                .child(theme::status_label(&job.status)),
                                        )
                                        .child(
                                            div()
                                                .px(px(7.0))
                                                .py(px(2.0))
                                                .rounded(px(6.0))
                                                .bg(theme::context_badge_tint(cleared))
                                                .text_xs()
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(theme::context_badge_color(cleared))
                                                .child(if cleared {
                                                    "✓ Contexto Limpo"
                                                } else {
                                                    "● Contexto Ativo"
                                                }),
                                        ),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme::text_muted())
                                        .child(SharedString::from(format!(
                                            "#{} • {} • Custo: ${:.4} • {} arquivo(s) em bus/",
                                            job.channel_slug,
                                            job.id,
                                            job.total_cost_usd,
                                            detail.bus_files.len()
                                        ))),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .gap(px(6.0))
                                .child(
                                    div()
                                        .id("btn-open-cycle-folder")
                                        .cursor_pointer()
                                        .px(px(10.0))
                                        .py(px(6.0))
                                        .rounded(px(8.0))
                                        .bg(theme::bg_surface())
                                        .border_1()
                                        .border_color(theme::border_strong())
                                        .text_xs()
                                        .text_color(theme::text_secondary())
                                        .on_click(cx.listener(|this, _ev, _win, cx| {
                                            this.state.open_selected_job_folder();
                                            cx.notify();
                                        }))
                                        .child("Abrir Pasta"),
                                )
                                .child(
                                    div()
                                        .id("btn-clear-cycle-context")
                                        .cursor_pointer()
                                        .px(px(10.0))
                                        .py(px(6.0))
                                        .rounded(px(8.0))
                                        .bg(theme::bg_surface())
                                        .border_1()
                                        .border_color(theme::border_strong())
                                        .hover(|s| s.border_color(theme::accent_lime()))
                                        .text_xs()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(theme::accent_lime())
                                        .on_click(cx.listener(|this, _ev, _win, cx| {
                                            this.state.clear_current_cycle_context();
                                            cx.notify();
                                        }))
                                        .child("Limpar Contexto"),
                                ),
                        ),
                )
                // Stepper dinâmico dos agentes do ciclo
                .child(
                    div()
                        .id("cycle-agents-stepper")
                        .overflow_x_scroll()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(6.0))
                        .children(detail.stages.iter().enumerate().map(|(idx, st)| {
                            let agent_def = app
                                .state
                                .selected_job_agents
                                .iter()
                                .find(|a| a.id == st.stage);
                            let label = agent_def
                                .map(|a| a.name.clone())
                                .unwrap_or_else(|| st.stage.clone());
                            let output_fname = agent_def.map(|a| a.output_file.clone());
                            let skills_count = agent_def
                                .map(|a| a.allowed_skills.len())
                                .unwrap_or(0);
                            let col = theme::status_color(&st.status);
                            let bg = theme::status_tint(&st.status);
                            let ctx_active = detail
                                .active_contexts
                                .iter()
                                .any(|c| c.agent_id == st.stage && c.status == "active");

                            div()
                                .id(("cycle-agent-pill", idx))
                                .cursor_pointer()
                                .px(px(10.0))
                                .py(px(6.0))
                                .rounded(px(8.0))
                                .bg(bg)
                                .border_1()
                                .border_color(
                                    if st.status == "waiting_approval" || st.status == "failed" {
                                        col
                                    } else {
                                        theme::border_subtle()
                                    },
                                )
                                .flex()
                                .flex_col()
                                .gap(px(2.0))
                                .on_click(cx.listener(move |this, _ev, _win, cx| {
                                    if let Some(ref fname) = output_fname {
                                        this.state.load_bus_file_content(fname);
                                        cx.notify();
                                    }
                                }))
                                .child(
                                    div()
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .gap(px(6.0))
                                        .child(
                                            div()
                                                .text_xs()
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(col)
                                                .child(SharedString::from(format!(
                                                    "{}. {}",
                                                    idx + 1,
                                                    label
                                                ))),
                                        )
                                        .when(ctx_active, |el| {
                                            el.child(
                                                div()
                                                    .text_xs()
                                                    .text_color(theme::accent_cyan())
                                                    .child("●ctx"),
                                            )
                                        }),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme::text_muted())
                                        .child(SharedString::from(format!(
                                            "{} • {} skill(s)",
                                            theme::status_label(&st.status),
                                            skills_count
                                        ))),
                                )
                        })),
                )
                .children(
                    detail
                        .stages
                        .iter()
                        .find_map(|s| s.error_message.as_ref().map(|e| (s.stage.clone(), e.clone())))
                        .map(|(st_name, msg)| {
                            div()
                                .rounded(px(8.0))
                                .bg(theme::tint_amber())
                                .border_1()
                                .border_color(theme::accent_amber())
                                .px(px(10.0))
                                .py(px(6.0))
                                .text_xs()
                                .text_color(theme::accent_amber())
                                .child(SharedString::from(format!("[{st_name}] {msg}")))
                        }),
                ),
        )
        // 2. Corpo principal: Comunicação por Arquivos (bus/) + Visualizador/Editor + Auditoria de Contexto
        .child(
            div()
                .flex_1()
                .min_w_0()
                .min_h_0()
                .flex()
                .flex_row()
                .gap(px(10.0))
                // Sub-coluna esquerda: Arquivos em bus/ + Handoffs + Limpeza de Contexto
                .child(
                    div()
                        .w(px(300.0))
                        .h_full()
                        .rounded(px(14.0))
                        .bg(theme::bg_panel())
                        .border_1()
                        .border_color(theme::border())
                        .p(px(12.0))
                        .flex()
                        .flex_col()
                        .gap(px(10.0))
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(theme::text_muted())
                                .child("COMUNICAÇÃO POR ARQUIVOS (bus/)"),
                        )
                        .child(
                            div()
                                .id("bus-files-scroll")
                                .flex_1()
                                .min_h_0()
                                .overflow_y_scroll()
                                .flex()
                                .flex_col()
                                .gap(px(5.0))
                                .children(detail.bus_files.iter().enumerate().map(|(idx, bf)| {
                                    let fname = bf.filename.clone();
                                    let is_sel = app.state.selected_bus_filename.as_deref()
                                        == Some(fname.as_str());
                                    let from = bf.from_agent.as_deref().unwrap_or("origem");
                                    let to_txt = if bf.to_agents.is_empty() {
                                        "entrega".to_string()
                                    } else {
                                        bf.to_agents.join(", ")
                                    };
                                    div()
                                        .id(("bus-file-row", idx))
                                        .cursor_pointer()
                                        .rounded(px(9.0))
                                        .p(px(8.0))
                                        .bg(if is_sel {
                                            theme::bg_elevated()
                                        } else {
                                            theme::bg_surface()
                                        })
                                        .border_1()
                                        .border_color(if is_sel {
                                            theme::accent_lime()
                                        } else {
                                            theme::border_subtle()
                                        })
                                        .flex()
                                        .flex_col()
                                        .gap(px(2.0))
                                        .on_click(cx.listener(move |this, _ev, _win, cx| {
                                            this.state.load_bus_file_content(&fname);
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
                                                        .child(SharedString::from(
                                                            bf.filename.clone(),
                                                        )),
                                                )
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .text_color(theme::text_muted())
                                                        .child(SharedString::from(format!(
                                                            "{} B",
                                                            bf.bytes
                                                        ))),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(theme::text_secondary())
                                                .child(SharedString::from(format!(
                                                    "{from} → {to_txt}"
                                                ))),
                                        )
                                        .when(!bf.skills_used.is_empty(), |el| {
                                            el.child(
                                                div()
                                                    .text_xs()
                                                    .text_color(theme::text_muted())
                                                    .child(SharedString::from(format!(
                                                        "Skills: {}",
                                                        bf.skills_used.join(", ")
                                                    ))),
                                            )
                                        })
                                })),
                        )
                        // Card de Contexto / Limpeza
                        .child(render_context_audit_card(detail))
                        // Mídia rápida (se gerada pelo ciclo)
                        .when(
                            app.state.audio_preview_path.is_some()
                                || app.state.thumb_preview_path.is_some(),
                            |el| el.child(render_media_preview_card(app, cx)),
                        ),
                )
                // Sub-coluna direita: Conteúdo / Editor do Arquivo Selecionado
                .child(render_bus_file_viewer_panel(app, cx)),
        )
        // 3. Barra de Ações do Ciclo
        .child(
            div()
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
                .gap(px(10.0))
                .child({
                    let active = app.state.active_input == ActiveInput::RetryNote;
                    let display = if app.state.retry_note_input.is_empty() {
                        if active {
                            "Instrução de ajuste para refazer agente...|".to_string()
                        } else {
                            "Nota opcional para refazer agente...".to_string()
                        }
                    } else if active {
                        format!("{}|", app.state.retry_note_input)
                    } else {
                        app.state.retry_note_input.clone()
                    };
                    div()
                        .id("prod-retry-note-input")
                        .cursor_pointer()
                        .flex_1()
                        .min_w_0()
                        .px(px(10.0))
                        .py(px(7.0))
                        .rounded(px(8.0))
                        .bg(theme::bg_surface())
                        .border_1()
                        .border_color(if active {
                            theme::accent_lime()
                        } else {
                            theme::border_subtle()
                        })
                        .text_xs()
                        .text_color(if app.state.retry_note_input.is_empty() {
                            theme::text_muted()
                        } else {
                            theme::text_primary()
                        })
                        .on_click(cx.listener(|this, _ev, win, cx| {
                            this.state.active_input = ActiveInput::RetryNote;
                            win.focus(&this.focus_handle);
                            cx.notify();
                        }))
                        .child(SharedString::from(display))
                })
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            div()
                                .id("btn-prod-discard")
                                .cursor_pointer()
                                .px(px(11.0))
                                .py(px(7.0))
                                .rounded(px(8.0))
                                .bg(theme::tint_rose())
                                .border_1()
                                .border_color(theme::accent_rose())
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme::accent_rose())
                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                    this.state.discard_current_job();
                                    cx.notify();
                                }))
                                .child("Descartar"),
                        )
                        .child(
                            div()
                                .id("btn-prod-retry")
                                .cursor_pointer()
                                .px(px(11.0))
                                .py(px(7.0))
                                .rounded(px(8.0))
                                .bg(theme::bg_elevated())
                                .border_1()
                                .border_color(theme::border_strong())
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme::text_primary())
                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                    this.state.retry_current_checkpoint();
                                    cx.notify();
                                }))
                                .child("Refazer Agente"),
                        )
                        .when(can_run, |el| {
                            let jid = job_id_run.clone();
                            el.child(
                                div()
                                    .id("btn-prod-run")
                                    .cursor_pointer()
                                    .px(px(14.0))
                                    .py(px(7.0))
                                    .rounded(px(8.0))
                                    .bg(theme::accent_lime())
                                    .text_xs()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(theme::accent_lime_text())
                                    .on_click(cx.listener(move |this, _ev, _win, cx| {
                                        this.state.run_job_by_id(&jid);
                                        cx.notify();
                                    }))
                                    .child("Executar Ciclo"),
                            )
                        })
                        .when(has_waiting, |el| {
                            let label = format!(
                                "Aprovar '{}' & Avançar  [Ctrl+Enter]",
                                active_agent_name.as_deref().unwrap_or("Etapa")
                            );
                            el.child(
                                div()
                                    .id("btn-prod-approve")
                                    .cursor_pointer()
                                    .px(px(15.0))
                                    .py(px(7.0))
                                    .rounded(px(8.0))
                                    .bg(theme::accent_lime())
                                    .hover(|s| s.bg(theme::accent_lime_hover()))
                                    .text_xs()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(theme::accent_lime_text())
                                    .on_click(cx.listener(|this, _ev, _win, cx| {
                                        this.state.approve_current_checkpoint();
                                        cx.notify();
                                    }))
                                    .child(SharedString::from(label)),
                            )
                        }),
                ),
        )
        .into_any_element()
}

fn render_context_audit_card(detail: &darkops_core::models::JobDetailResponse) -> impl IntoElement {
    if let Some(cleanup) = &detail.context_cleanup {
        div()
            .rounded(px(10.0))
            .bg(theme::tint_lime())
            .border_1()
            .border_color(theme::accent_lime())
            .p(px(9.0))
            .flex()
            .flex_col()
            .gap(px(3.0))
            .child(
                div()
                    .text_xs()
                    .font_weight(FontWeight::BOLD)
                    .text_color(theme::accent_lime())
                    .child(SharedString::from(format!(
                        "✓ Contexto Limpo ({} agentes)",
                        cleanup.agents_cleared.len()
                    ))),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(theme::text_secondary())
                    .child(SharedString::from(format!(
                        "Motivo: {} • Sessões ativas: {} • Arquivos temp: {}",
                        cleanup.reason,
                        cleanup.remaining_active_contexts,
                        cleanup.remaining_session_files
                    ))),
            )
            .into_any_element()
    } else {
        div()
            .rounded(px(10.0))
            .bg(theme::bg_surface())
            .border_1()
            .border_color(theme::border_subtle())
            .p(px(9.0))
            .flex()
            .flex_col()
            .gap(px(3.0))
            .child(
                div()
                    .text_xs()
                    .font_weight(FontWeight::BOLD)
                    .text_color(theme::accent_cyan())
                    .child(SharedString::from(format!(
                        "Sessões Ativas no Ciclo: {}",
                        detail.active_contexts.len()
                    ))),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(theme::text_muted())
                    .child("Serão limpas automaticamente ao concluir ou descartar este ciclo."),
            )
            .into_any_element()
    }
}

fn render_media_preview_card(app: &DarkOpsApp, cx: &mut Context<DarkOpsApp>) -> impl IntoElement {
    let is_playing = app.state.is_audio_playing();
    div()
        .rounded(px(10.0))
        .bg(theme::bg_surface())
        .border_1()
        .border_color(theme::border_subtle())
        .p(px(8.0))
        .flex()
        .flex_col()
        .gap(px(6.0))
        .children(app.state.thumb_preview_path.as_ref().map(|p: &PathBuf| {
            div()
                .h(px(90.0))
                .w_full()
                .rounded(px(7.0))
                .overflow_hidden()
                .child(img(p.clone()).w_full().h_full().object_fit(ObjectFit::Cover))
        }))
        .when(app.state.audio_preview_path.is_some(), |el| {
            el.child(
                div()
                    .id("prod-play-audio")
                    .cursor_pointer()
                    .px(px(9.0))
                    .py(px(5.0))
                    .rounded(px(7.0))
                    .bg(theme::tint_lime())
                    .text_xs()
                    .font_weight(FontWeight::BOLD)
                    .text_color(theme::accent_lime())
                    .on_click(cx.listener(|this, _ev, _win, cx| {
                        this.state.play_audio_preview();
                        cx.notify();
                    }))
                    .child(if is_playing {
                        "■ Parar Prévia de Áudio"
                    } else {
                        "▶ Ouvir Prévia de Áudio"
                    }),
            )
        })
}

fn render_bus_file_viewer_panel(
    app: &DarkOpsApp,
    cx: &mut Context<DarkOpsApp>,
) -> impl IntoElement {
    let selected_file = app
        .state
        .selected_bus_filename
        .clone()
        .unwrap_or_else(|| "Nenhum arquivo selecionado".to_string());
    let editing = app.state.bus_file_editing;
    let body_text = if editing {
        if app.state.active_input == ActiveInput::BusFileEditor {
            format!("{}|", app.state.bus_file_editor)
        } else {
            app.state.bus_file_editor.clone()
        }
    } else if app.state.bus_file_raw.is_empty() {
        "Selecione um arquivo na coluna à esquerda para visualizar ou editar.".to_string()
    } else {
        app.state.bus_file_raw.clone()
    };

    div()
        .flex_1()
        .min_w_0()
        .h_full()
        .rounded(px(14.0))
        .bg(theme::bg_panel())
        .border_1()
        .border_color(theme::border())
        .p(px(12.0))
        .flex()
        .flex_col()
        .gap(px(8.0))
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
                        .text_color(theme::accent_lime())
                        .child(SharedString::from(format!("bus/{selected_file}"))),
                )
                .when(app.state.selected_bus_filename.is_some(), |el| {
                    el.child(
                        div()
                            .flex()
                            .flex_row()
                            .gap(px(6.0))
                            .when(!editing, |b| {
                                b.child(
                                    div()
                                        .id("btn-bus-edit")
                                        .cursor_pointer()
                                        .px(px(10.0))
                                        .py(px(4.0))
                                        .rounded(px(7.0))
                                        .bg(theme::bg_surface())
                                        .border_1()
                                        .border_color(theme::border_strong())
                                        .text_xs()
                                        .text_color(theme::text_primary())
                                        .on_click(cx.listener(|this, _ev, win, cx| {
                                            this.state.bus_file_editing = true;
                                            this.state.active_input = ActiveInput::BusFileEditor;
                                            win.focus(&this.focus_handle);
                                            cx.notify();
                                        }))
                                        .child("Editar Arquivo"),
                                )
                            })
                            .when(editing, |b| {
                                b.child(
                                    div()
                                        .id("btn-bus-cancel-edit")
                                        .cursor_pointer()
                                        .px(px(10.0))
                                        .py(px(4.0))
                                        .rounded(px(7.0))
                                        .bg(theme::bg_surface())
                                        .text_xs()
                                        .text_color(theme::text_muted())
                                        .on_click(cx.listener(|this, _ev, _win, cx| {
                                            this.state.bus_file_editing = false;
                                            this.state.active_input = ActiveInput::None;
                                            cx.notify();
                                        }))
                                        .child("Cancelar"),
                                )
                                .child(
                                    div()
                                        .id("btn-bus-save-edit")
                                        .cursor_pointer()
                                        .px(px(11.0))
                                        .py(px(4.0))
                                        .rounded(px(7.0))
                                        .bg(theme::accent_lime())
                                        .text_xs()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(theme::accent_lime_text())
                                        .on_click(cx.listener(|this, _ev, _win, cx| {
                                            this.state.save_bus_file_edit();
                                            cx.notify();
                                        }))
                                        .child("Salvar no Barramento"),
                                )
                            }),
                    )
                }),
        )
        .child(
            div()
                .id("bus-file-body-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .rounded(px(10.0))
                .bg(theme::bg_surface())
                .border_1()
                .border_color(if editing && app.state.active_input == ActiveInput::BusFileEditor {
                    theme::accent_lime()
                } else {
                    theme::border_subtle()
                })
                .p(px(12.0))
                .on_click(cx.listener(move |this, _ev, win, cx| {
                    if this.state.bus_file_editing {
                        this.state.active_input = ActiveInput::BusFileEditor;
                        win.focus(&this.focus_handle);
                        cx.notify();
                    }
                }))
                .child(
                    div()
                        .text_xs()
                        .text_color(theme::text_primary())
                        .child(SharedString::from(body_text)),
                ),
        )
}
