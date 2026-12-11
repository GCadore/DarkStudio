use darkops_core::models::PipelineEvent;
use darkops_core::tools::API_ENV_KEYS;
use gpui::prelude::*;
use gpui::{div, px, Context, FontWeight, SharedString};

use crate::state::{ActiveInput, EventFilter};
use crate::theme;
use crate::DarkOpsApp;

/// Tela 5: Sistema — Gestão de Canais, DarkStudio Doctor (FFmpeg/Blender), Cofre .env e Eventos.
pub fn render_system_screen(app: &DarkOpsApp, cx: &mut Context<DarkOpsApp>) -> impl IntoElement {
    let report = &app.state.env_report;
    let tools_list = [&report.ffmpeg, &report.ffprobe, &report.blender];
    let selected_env_idx = app.state.selected_env_key_idx;
    let selected_key_name = API_ENV_KEYS
        .get(selected_env_idx)
        .map(|(k, _)| *k)
        .unwrap_or("ANTHROPIC_API_KEY");
    let env_input_active = app.state.active_input == ActiveInput::EnvKeyValue;

    div()
        .id("system-scroll")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .gap(px(12.0))
        // 1. Gestão de Canais Genéricos
        .child(
            div()
                .rounded(px(14.0))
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
                        .justify_between()
                        .items_center()
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .text_sm()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(theme::accent_lime())
                                        .child("Canais & Projetos Configurados"),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme::text_muted())
                                        .child("Cada canal possui sua própria equipe de agentes, orçamento diário e regras permanentes."),
                                ),
                        )
                        .child(
                            div()
                                .id("sys-btn-new-channel")
                                .cursor_pointer()
                                .px(px(13.0))
                                .py(px(7.0))
                                .rounded(px(8.0))
                                .bg(theme::accent_lime())
                                .hover(|s| s.bg(theme::accent_lime_hover()))
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(theme::accent_lime_text())
                                .on_click(cx.listener(|this, _ev, win, cx| {
                                    this.state.open_new_channel_modal();
                                    win.focus(&this.focus_handle);
                                    cx.notify();
                                }))
                                .child("+ Novo Canal"),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .children(app.state.channels.iter().enumerate().map(|(idx, ch)| {
                            let slug_del = ch.slug.clone();
                            let slug_ag = ch.slug.clone();
                            div()
                                .rounded(px(10.0))
                                .bg(theme::bg_surface())
                                .border_1()
                                .border_color(theme::border_subtle())
                                .px(px(12.0))
                                .py(px(9.0))
                                .flex()
                                .flex_row()
                                .justify_between()
                                .items_center()
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap(px(2.0))
                                        .child(
                                            div()
                                                .text_xs()
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(theme::text_primary())
                                                .child(SharedString::from(format!(
                                                    "{} (#{}) • {} agente(s)",
                                                    ch.name, ch.slug, ch.agent_count
                                                ))),
                                        )
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(theme::text_muted())
                                                .child(SharedString::from(format!(
                                                    "Modelo padrão: {} • Orçamento: ${:.2}/dia (Máx ${:.2}/ciclo)",
                                                    ch.default_model.as_deref().unwrap_or("-"),
                                                    ch.daily_budget_usd,
                                                    ch.max_job_cost_usd.unwrap_or(0.0)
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
                                                .id(("sys-ch-agents", idx))
                                                .cursor_pointer()
                                                .px(px(9.0))
                                                .py(px(5.0))
                                                .rounded(px(7.0))
                                                .bg(theme::bg_panel())
                                                .border_1()
                                                .border_color(theme::border_strong())
                                                .text_xs()
                                                .text_color(theme::text_secondary())
                                                .on_click(cx.listener(move |this, _ev, _win, cx| {
                                                    this.state.load_agents_for_channel(&slug_ag);
                                                    this.state.screen = crate::state::Screen::Agents;
                                                    cx.notify();
                                                }))
                                                .child("Editar Agentes"),
                                        )
                                        .child(
                                            div()
                                                .id(("sys-ch-del", idx))
                                                .cursor_pointer()
                                                .px(px(9.0))
                                                .py(px(5.0))
                                                .rounded(px(7.0))
                                                .bg(theme::tint_rose())
                                                .border_1()
                                                .border_color(theme::accent_rose())
                                                .text_xs()
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(theme::accent_rose())
                                                .on_click(cx.listener(move |this, _ev, _win, cx| {
                                                    this.state.delete_channel(&slug_del);
                                                    cx.notify();
                                                }))
                                                .child("Excluir"),
                                        ),
                                )
                        })),
                ),
        )
        // 2. DarkStudio Doctor (FFmpeg & Blender)
        .child(
            div()
                .rounded(px(14.0))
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
                        .justify_between()
                        .items_center()
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .text_sm()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(theme::text_primary())
                                        .child("Doctor — Ferramentas de Mídia (FFmpeg / Blender)"),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme::text_muted())
                                        .child(SharedString::from(format!(
                                            "Diretório portátil: {}",
                                            report.managed_bin_dir
                                        ))),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .id("btn-doctor-refresh")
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
                                            this.state.refresh_env_report();
                                            cx.notify();
                                        }))
                                        .child("Reverificar"),
                                )
                                .child(
                                    div()
                                        .id("btn-install-ffmpeg")
                                        .cursor_pointer()
                                        .px(px(12.0))
                                        .py(px(6.0))
                                        .rounded(px(8.0))
                                        .bg(theme::accent_lime())
                                        .text_xs()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(theme::accent_lime_text())
                                        .on_click(cx.listener(|this, _ev, _win, cx| {
                                            this.state.install_ffmpeg_async();
                                            cx.notify();
                                        }))
                                        .child("Baixar FFmpeg"),
                                )
                                .child(
                                    div()
                                        .id("btn-install-blender")
                                        .cursor_pointer()
                                        .px(px(12.0))
                                        .py(px(6.0))
                                        .rounded(px(8.0))
                                        .bg(theme::tint_lime())
                                        .border_1()
                                        .border_color(theme::accent_lime())
                                        .text_xs()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(theme::accent_lime())
                                        .on_click(cx.listener(|this, _ev, _win, cx| {
                                            this.state.install_blender_async();
                                            cx.notify();
                                        }))
                                        .child("Instalar Blender"),
                                ),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .gap(px(10.0))
                        .children(tools_list.iter().map(|tool| {
                            div()
                                .flex_1()
                                .rounded(px(10.0))
                                .bg(theme::bg_surface())
                                .border_1()
                                .border_color(if tool.installed {
                                    theme::border_strong()
                                } else {
                                    theme::accent_amber()
                                })
                                .p(px(10.0))
                                .flex()
                                .flex_col()
                                .gap(px(3.0))
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(if tool.installed {
                                            theme::accent_lime()
                                        } else {
                                            theme::accent_amber()
                                        })
                                        .child(SharedString::from(format!(
                                            "{} — {}",
                                            tool.name.to_uppercase(),
                                            if tool.installed { "OK" } else { "AUSENTE" }
                                        ))),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme::text_muted())
                                        .child(SharedString::from(
                                            tool.path.clone().unwrap_or_else(|| "-".to_string()),
                                        )),
                                )
                        })),
                ),
        )
        // 3. Cofre rápido .env
        .child(
            div()
                .rounded(px(14.0))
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
                        .child("Cofre de Chaves (.env)"),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .gap(px(8.0))
                        .children(report.api_keys.iter().enumerate().map(|(idx, item)| {
                            let active = idx == selected_env_idx;
                            div()
                                .id(("env-key-chip", idx))
                                .cursor_pointer()
                                .px(px(10.0))
                                .py(px(7.0))
                                .rounded(px(9.0))
                                .bg(if active {
                                    theme::tint_lime()
                                } else {
                                    theme::bg_surface()
                                })
                                .border_1()
                                .border_color(if active {
                                    theme::accent_lime()
                                } else {
                                    theme::border_subtle()
                                })
                                .text_xs()
                                .text_color(theme::text_primary())
                                .on_click(cx.listener(move |this, _ev, win, cx| {
                                    this.state.selected_env_key_idx = idx;
                                    this.state.env_key_input.clear();
                                    this.state.active_input = ActiveInput::EnvKeyValue;
                                    win.focus(&this.focus_handle);
                                    cx.notify();
                                }))
                                .child(SharedString::from(format!(
                                    "{} ({})",
                                    item.key, item.preview
                                )))
                        })),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .gap(px(8.0))
                        .child({
                            let display = if app.state.env_key_input.is_empty() {
                                if env_input_active {
                                    format!("Cole [Ctrl+V] o valor de {selected_key_name}...|")
                                } else {
                                    format!("Clique para definir {selected_key_name}...")
                                }
                            } else {
                                "•".repeat(app.state.env_key_input.chars().count().min(40))
                            };
                            div()
                                .id("env-key-input")
                                .cursor_pointer()
                                .flex_1()
                                .px(px(10.0))
                                .py(px(7.0))
                                .rounded(px(8.0))
                                .bg(theme::bg_surface())
                                .border_1()
                                .border_color(if env_input_active {
                                    theme::accent_lime()
                                } else {
                                    theme::border_strong()
                                })
                                .text_xs()
                                .text_color(theme::text_primary())
                                .on_click(cx.listener(|this, _ev, win, cx| {
                                    this.state.active_input = ActiveInput::EnvKeyValue;
                                    win.focus(&this.focus_handle);
                                    cx.notify();
                                }))
                                .child(SharedString::from(display))
                        })
                        .child(
                            div()
                                .id("btn-save-env-key")
                                .cursor_pointer()
                                .px(px(14.0))
                                .py(px(7.0))
                                .rounded(px(8.0))
                                .bg(theme::accent_lime())
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(theme::accent_lime_text())
                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                    this.state.save_selected_env_key();
                                    cx.notify();
                                }))
                                .child("Salvar"),
                        ),
                ),
        )
        // 4. Console de Eventos ao Vivo (incluindo FileHandoff & CycleContextCleared)
        .child(render_events_section(app, cx))
}

fn render_events_section(app: &DarkOpsApp, cx: &mut Context<DarkOpsApp>) -> impl IntoElement {
    let filter = app.state.event_filter;
    let filtered: Vec<&PipelineEvent> = app
        .state
        .events
        .iter()
        .filter(|ev| match filter {
            EventFilter::All => true,
            EventFilter::Checkpoints => matches!(ev, PipelineEvent::StageWaitingApproval { .. }),
            EventFilter::Handoffs => matches!(ev, PipelineEvent::FileHandoff { .. }),
            EventFilter::ContextCleanup => matches!(ev, PipelineEvent::CycleContextCleared { .. }),
            EventFilter::Errors => matches!(
                ev,
                PipelineEvent::StageFailed { .. } | PipelineEvent::BudgetExceeded { .. }
            ),
            EventFilter::Costs => matches!(ev, PipelineEvent::UsageRecorded { .. }),
        })
        .take(30)
        .collect();

    div()
        .rounded(px(14.0))
        .bg(theme::bg_panel())
        .border_1()
        .border_color(theme::border())
        .p(px(14.0))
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
                        .text_sm()
                        .font_weight(FontWeight::BOLD)
                        .text_color(theme::text_primary())
                        .child("Console de Eventos do Motor"),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .gap(px(5.0))
                        .children(
                            [
                                (EventFilter::All, "Todos"),
                                (EventFilter::Handoffs, "Arquivos"),
                                (EventFilter::ContextCleanup, "Limpeza Contexto"),
                                (EventFilter::Checkpoints, "Checkpoints"),
                                (EventFilter::Errors, "Erros"),
                                (EventFilter::Costs, "Custos"),
                            ]
                            .into_iter()
                            .enumerate()
                            .map(|(idx, (flt, lbl))| {
                                let active = filter == flt;
                                div()
                                    .id(("sys-ev-flt", idx))
                                    .cursor_pointer()
                                    .px(px(8.0))
                                    .py(px(4.0))
                                    .rounded(px(7.0))
                                    .bg(if active {
                                        theme::tint_lime()
                                    } else {
                                        theme::bg_surface()
                                    })
                                    .text_xs()
                                    .text_color(if active {
                                        theme::accent_lime()
                                    } else {
                                        theme::text_muted()
                                    })
                                    .on_click(cx.listener(move |this, _ev, _win, cx| {
                                        this.state.event_filter = flt;
                                        cx.notify();
                                    }))
                                    .child(lbl)
                            }),
                        ),
                ),
        )
        .when(filtered.is_empty(), |el| {
            el.child(
                div()
                    .text_xs()
                    .text_color(theme::text_muted())
                    .child("Nenhum evento registrado ainda para este filtro."),
            )
        })
        .children(filtered.into_iter().map(|ev| {
            let (head, sub, col) = describe_event(ev);
            div()
                .rounded(px(8.0))
                .bg(theme::bg_surface())
                .px(px(10.0))
                .py(px(6.0))
                .flex()
                .flex_col()
                .gap(px(1.0))
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(col)
                        .child(SharedString::from(head)),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme::text_muted())
                        .child(SharedString::from(sub)),
                )
        }))
}

fn describe_event(event: &PipelineEvent) -> (String, String, gpui::Rgba) {
    match event {
        PipelineEvent::JobStatusChanged {
            job_id,
            channel_slug,
            status,
            ..
        } => (
            format!("Ciclo mudou para {}", theme::status_label(status)),
            format!("#{channel_slug} • {job_id}"),
            theme::status_color(status),
        ),
        PipelineEvent::StageStarted {
            channel_slug,
            stage,
            attempt,
            ..
        } => (
            format!("Agente '{stage}' iniciado (tentativa #{attempt})"),
            format!("#{channel_slug}"),
            theme::accent_cyan(),
        ),
        PipelineEvent::StageCompleted {
            channel_slug,
            stage,
            artifact_path,
            ..
        } => (
            format!("✓ Agente '{stage}' concluído"),
            format!("#{channel_slug} • {}", artifact_path.as_deref().unwrap_or("ok")),
            theme::accent_lime(),
        ),
        PipelineEvent::StageWaitingApproval {
            channel_slug,
            stage,
            reason,
            ..
        } => (
            format!("★ Checkpoint ({stage})"),
            format!("#{channel_slug} • {reason}"),
            theme::accent_amber(),
        ),
        PipelineEvent::StageFailed {
            channel_slug,
            stage,
            error,
            ..
        } => (
            format!("✕ Falha no agente '{stage}'"),
            format!("#{channel_slug} • {error}"),
            theme::accent_rose(),
        ),
        PipelineEvent::BudgetExceeded {
            channel_slug,
            stage,
            scope,
            spent_usd,
            limit_usd,
            ..
        } => (
            format!("Orçamento excedido ({scope}) em '{stage}'"),
            format!("#{channel_slug} • ${spent_usd:.2} / ${limit_usd:.2}"),
            theme::accent_rose(),
        ),
        PipelineEvent::UsageRecorded {
            provider,
            stage,
            cost_usd,
            ..
        } => (
            format!("Telemetria {provider} ({stage})"),
            format!("Custo registrado: ${cost_usd:.4}"),
            theme::text_secondary(),
        ),
        PipelineEvent::WorkerLog {
            worker,
            stage,
            message,
            ..
        } => (
            format!("⚙ Worker {worker} ({stage})"),
            message.clone(),
            theme::text_secondary(),
        ),
        PipelineEvent::FileHandoff {
            channel_slug,
            from_agent,
            to_agents,
            filename,
            bytes,
            ..
        } => (
            format!("📄 Arquivo '{filename}' ({bytes} B)"),
            format!("#{channel_slug} • {from_agent} → {:?}", to_agents),
            theme::accent_cyan(),
        ),
        PipelineEvent::CycleContextCleared {
            channel_slug,
            job_id,
            cleared_agents,
            reason,
            ..
        } => (
            format!("🧹 Contexto limpo ({} agentes)", cleared_agents.len()),
            format!("#{channel_slug} • {job_id} • motivo={reason}"),
            theme::accent_lime(),
        ),
    }
}
