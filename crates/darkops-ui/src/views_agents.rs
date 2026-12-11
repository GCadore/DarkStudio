use darkops_core::config::{AgentKind, SkillScope};
use darkops_core::engine::BRIEF_FILENAME;
use gpui::prelude::*;
use gpui::{div, px, Context, FontWeight, SharedString};

use crate::state::ActiveInput;
use crate::theme;
use crate::DarkOpsApp;

/// Tela 2: Agentes — Criar, editar, reordenar e excluir agentes por canal,
/// definir quais skills cada agente pode acessar e quais arquivos lê/escreve no `bus/`.
pub fn render_agents_screen(app: &DarkOpsApp, cx: &mut Context<DarkOpsApp>) -> impl IntoElement {
    let ed = &app.state.agents_editor;

    div()
        .flex_1()
        .min_w_0()
        .min_h_0()
        .flex()
        .flex_col()
        .gap(px(10.0))
        // Barra superior: seletor de canal
        .child(
            div()
                .rounded(px(14.0))
                .bg(theme::bg_panel())
                .border_1()
                .border_color(theme::border())
                .px(px(12.0))
                .py(px(9.0))
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .items_center()
                        .gap(px(6.0))
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(theme::text_muted())
                                .child("CANAL:"),
                        )
                        .children(app.state.channels.iter().enumerate().map(|(idx, ch)| {
                            let slug = ch.slug.clone();
                            let active = slug == ed.channel_slug;
                            div()
                                .id(("ag-ch-pill", idx))
                                .cursor_pointer()
                                .px(px(10.0))
                                .py(px(4.0))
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
                                    this.state.load_agents_for_channel(&slug);
                                    cx.notify();
                                }))
                                .child(SharedString::from(ch.name.clone()))
                        })),
                )
                .child(
                    div()
                        .id("btn-agent-new")
                        .cursor_pointer()
                        .px(px(12.0))
                        .py(px(6.0))
                        .rounded(px(8.0))
                        .bg(theme::accent_lime())
                        .hover(|s| s.bg(theme::accent_lime_hover()))
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .text_color(theme::accent_lime_text())
                        .on_click(cx.listener(|this, _ev, win, cx| {
                            this.state.start_new_agent_in_editor();
                            win.focus(&this.focus_handle);
                            cx.notify();
                        }))
                        .child("+ Novo Agente"),
                ),
        )
        // Corpo: Lista de agentes à esquerda + Formulário completo à direita
        .child(
            div()
                .flex_1()
                .min_w_0()
                .min_h_0()
                .flex()
                .flex_row()
                .gap(px(10.0))
                .child(render_agents_list(app, cx))
                .child(render_agent_editor_form(app, cx)),
        )
}

fn render_agents_list(app: &DarkOpsApp, cx: &mut Context<DarkOpsApp>) -> impl IntoElement {
    let ed = &app.state.agents_editor;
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
                            "EQUIPE DO CANAL ({})",
                            ed.agents.len()
                        ))),
                )
                .when(ed.selected_idx.is_some(), |el| {
                    el.child(
                        div()
                            .flex()
                            .flex_row()
                            .gap(px(4.0))
                            .child(
                                div()
                                    .id("btn-ag-move-up")
                                    .cursor_pointer()
                                    .px(px(7.0))
                                    .py(px(2.0))
                                    .rounded(px(5.0))
                                    .bg(theme::bg_surface())
                                    .text_xs()
                                    .text_color(theme::text_secondary())
                                    .on_click(cx.listener(|this, _ev, _win, cx| {
                                        this.state.move_selected_agent(-1);
                                        cx.notify();
                                    }))
                                    .child("↑"),
                            )
                            .child(
                                div()
                                    .id("btn-ag-move-down")
                                    .cursor_pointer()
                                    .px(px(7.0))
                                    .py(px(2.0))
                                    .rounded(px(5.0))
                                    .bg(theme::bg_surface())
                                    .text_xs()
                                    .text_color(theme::text_secondary())
                                    .on_click(cx.listener(|this, _ev, _win, cx| {
                                        this.state.move_selected_agent(1);
                                        cx.notify();
                                    }))
                                    .child("↓"),
                            ),
                    )
                }),
        )
        .child(
            div()
                .id("agents-list-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .children(ed.agents.iter().enumerate().map(|(idx, ag)| {
                    let is_sel = !ed.is_new && ed.selected_idx == Some(idx);
                    div()
                        .id(("agent-card", idx))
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
                        } else {
                            theme::border_subtle()
                        })
                        .hover(|s| s.bg(theme::bg_hover()))
                        .flex()
                        .flex_col()
                        .gap(px(4.0))
                        .on_click(cx.listener(move |this, _ev, _win, cx| {
                            this.state.select_agent_in_editor(idx);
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
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(if ag.enabled {
                                            theme::text_primary()
                                        } else {
                                            theme::text_muted()
                                        })
                                        .child(SharedString::from(format!(
                                            "{}. {}",
                                            idx + 1,
                                            ag.name
                                        ))),
                                )
                                .child(
                                    div()
                                        .px(px(6.0))
                                        .py(px(1.0))
                                        .rounded(px(5.0))
                                        .bg(if ag.requires_approval {
                                            theme::tint_amber()
                                        } else {
                                            theme::tint_lime()
                                        })
                                        .text_xs()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(if ag.requires_approval {
                                            theme::accent_amber()
                                        } else {
                                            theme::accent_lime()
                                        })
                                        .child(if ag.requires_approval {
                                            "Checkpoint"
                                        } else {
                                            "Auto"
                                        }),
                                ),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme::text_muted())
                                .child(SharedString::from(format!(
                                    "{} • → {}",
                                    ag.kind.display_name(),
                                    ag.output_file
                                ))),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme::accent_lime())
                                .child(SharedString::from(format!(
                                    "{} skill(s) permitida(s)",
                                    ag.allowed_skills.len()
                                ))),
                        )
                })),
        )
}

fn render_agent_editor_form(app: &DarkOpsApp, cx: &mut Context<DarkOpsApp>) -> impl IntoElement {
    let ed = &app.state.agents_editor;
    if ed.channel_slug.is_empty() {
        return div()
            .flex_1()
            .rounded(px(14.0))
            .bg(theme::bg_panel())
            .border_1()
            .border_color(theme::border())
            .flex()
            .items_center()
            .justify_center()
            .text_xs()
            .text_color(theme::text_muted())
            .child("Crie ou selecione um canal primeiro.")
            .into_any_element();
    }

    let available_bus_files: Vec<String> = std::iter::once(BRIEF_FILENAME.to_string())
        .chain(
            ed.agents
                .iter()
                .filter(|a| a.id != ed.draft_id)
                .map(|a| a.output_file.clone()),
        )
        .collect();

    div()
        .id("agent-editor-scroll")
        .flex_1()
        .min_w_0()
        .h_full()
        .overflow_y_scroll()
        .rounded(px(14.0))
        .bg(theme::bg_panel())
        .border_1()
        .border_color(theme::border())
        .p(px(14.0))
        .flex()
        .flex_col()
        .gap(px(12.0))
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
                        .text_color(theme::accent_lime())
                        .child(if ed.is_new {
                            SharedString::from("Novo Agente")
                        } else {
                            SharedString::from(format!("Configurando: {}", ed.draft_name))
                        }),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .gap(px(8.0))
                        .when(!ed.is_new && ed.selected_idx.is_some(), |el| {
                            el.child(
                                div()
                                    .id("btn-agent-delete")
                                    .cursor_pointer()
                                    .px(px(11.0))
                                    .py(px(6.0))
                                    .rounded(px(8.0))
                                    .bg(theme::tint_rose())
                                    .border_1()
                                    .border_color(theme::accent_rose())
                                    .text_xs()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(theme::accent_rose())
                                    .on_click(cx.listener(|this, _ev, _win, cx| {
                                        this.state.delete_selected_agent_in_editor();
                                        cx.notify();
                                    }))
                                    .child("Excluir"),
                            )
                        })
                        .child(
                            div()
                                .id("btn-agent-save")
                                .cursor_pointer()
                                .px(px(15.0))
                                .py(px(6.0))
                                .rounded(px(8.0))
                                .bg(theme::accent_lime())
                                .hover(|s| s.bg(theme::accent_lime_hover()))
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(theme::accent_lime_text())
                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                    this.state.save_current_agent_in_editor();
                                    cx.notify();
                                }))
                                .child("Salvar Agente"),
                        ),
                ),
        )
        // Linha 1: Nome + ID + Arquivo de saída
        .child(
            div()
                .flex()
                .flex_row()
                .gap(px(10.0))
                .child(render_field(
                    "ag-in-name",
                    "Nome do Agente",
                    &ed.draft_name,
                    "Ex: Pesquisador",
                    app.state.active_input == ActiveInput::AgentName,
                    ActiveInput::AgentName,
                    cx,
                ))
                .child(render_field(
                    "ag-in-id",
                    "ID Único (slug)",
                    &ed.draft_id,
                    "Ex: pesquisador",
                    app.state.active_input == ActiveInput::AgentId,
                    ActiveInput::AgentId,
                    cx,
                ))
                .child(render_field(
                    "ag-in-out",
                    "Arquivo que Escreve (bus/)",
                    &ed.draft_output_file,
                    "Ex: 01_pesquisa.md",
                    app.state.active_input == ActiveInput::AgentOutputFile,
                    ActiveInput::AgentOutputFile,
                    cx,
                )),
        )
        // Linha 2: Papel + Modelo
        .child(
            div()
                .flex()
                .flex_row()
                .gap(px(10.0))
                .child(render_field(
                    "ag-in-role",
                    "Papel / Resumo",
                    &ed.draft_role,
                    "Descreva o papel deste agente...",
                    app.state.active_input == ActiveInput::AgentRole,
                    ActiveInput::AgentRole,
                    cx,
                ))
                .child(render_field(
                    "ag-in-model",
                    "Modelo Override (vazio = padrão do canal)",
                    &ed.draft_model,
                    "Ex: claude-sonnet-4-6",
                    app.state.active_input == ActiveInput::AgentModel,
                    ActiveInput::AgentModel,
                    cx,
                )),
        )
        // Tipo do Agente
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(5.0))
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme::text_secondary())
                        .child("Tipo de Execução"),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .gap(px(6.0))
                        .children(AgentKind::ALL.iter().enumerate().map(|(idx, &kind)| {
                            let active = ed.draft_kind == kind;
                            div()
                                .id(("ag-kind", idx))
                                .cursor_pointer()
                                .px(px(10.0))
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
                                    theme::border_subtle()
                                })
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(if active {
                                    theme::accent_lime()
                                } else {
                                    theme::text_secondary()
                                })
                                .on_click(cx.listener(move |this, _ev, _win, cx| {
                                    this.state.agents_editor.draft_kind = kind;
                                    cx.notify();
                                }))
                                .child(kind.display_name())
                        })),
                ),
        )
        // Toggles: Ativo / Checkpoint Humano / Regras do Canal
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap(px(8.0))
                .child(render_chip_toggle(
                    "ag-chk-enabled",
                    ed.draft_enabled,
                    "Agente Ativo no Ciclo",
                    cx.listener(|this, _ev, _win, cx| {
                        this.state.agents_editor.draft_enabled =
                            !this.state.agents_editor.draft_enabled;
                        cx.notify();
                    }),
                ))
                .child(render_chip_toggle(
                    "ag-chk-approval",
                    ed.draft_requires_approval,
                    "Pausar em Checkpoint Humano",
                    cx.listener(|this, _ev, _win, cx| {
                        this.state.agents_editor.draft_requires_approval =
                            !this.state.agents_editor.draft_requires_approval;
                        cx.notify();
                    }),
                ))
                .child(render_chip_toggle(
                    "ag-chk-rules",
                    ed.draft_include_channel_rules,
                    "Incluir Regras do Canal (pitfalls.md)",
                    cx.listener(|this, _ev, _win, cx| {
                        this.state.agents_editor.draft_include_channel_rules =
                            !this.state.agents_editor.draft_include_channel_rules;
                        cx.notify();
                    }),
                )),
        )
        // Controle Estrito de Acesso às Skills
        .child({
            let applicable_skills: Vec<_> = app
                .state
                .skills_editor
                .skills
                .iter()
                .filter(|sk| {
                    matches!(&sk.scope, SkillScope::Global | SkillScope::Hermes)
                        || matches!(&sk.scope, SkillScope::Channel(ch) if ch == &ed.channel_slug)
                })
                .collect();

            div()
                .rounded(px(12.0))
                .bg(theme::bg_surface())
                .border_1()
                .border_color(theme::border())
                .p(px(11.0))
                .flex()
                .flex_col()
                .gap(px(7.0))
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .text_color(theme::accent_lime())
                        .child(SharedString::from(format!(
                            "Skills Permitidas a Este Agente ({} selecionadas) — somente estas são carregadas no contexto:",
                            ed.draft_allowed_skills.len()
                        ))),
                )
                .when(applicable_skills.is_empty(), |el| {
                    el.child(
                        div()
                            .text_xs()
                            .text_color(theme::text_muted())
                            .child("Nenhuma skill cadastrada. Crie ou importe skills na aba 'Skills' [3]."),
                    )
                })
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .gap(px(6.0))
                        .children(applicable_skills.into_iter().enumerate().map(|(idx, sk)| {
                            let sid = sk.id.clone();
                            let allowed = ed.draft_allowed_skills.iter().any(|s| s == &sid);
                            div()
                                .id(("ag-skill-allow", idx))
                                .cursor_pointer()
                                .px(px(9.0))
                                .py(px(5.0))
                                .rounded(px(8.0))
                                .bg(if allowed {
                                    theme::tint_lime()
                                } else {
                                    theme::bg_panel()
                                })
                                .border_1()
                                .border_color(if allowed {
                                    theme::accent_lime()
                                } else {
                                    theme::border_subtle()
                                })
                                .text_xs()
                                .font_weight(if allowed {
                                    FontWeight::BOLD
                                } else {
                                    FontWeight::MEDIUM
                                })
                                .text_color(if allowed {
                                    theme::accent_lime()
                                } else {
                                    theme::text_secondary()
                                })
                                .on_click(cx.listener(move |this, _ev, _win, cx| {
                                    this.state.toggle_agent_draft_skill(&sid);
                                    cx.notify();
                                }))
                                .child(SharedString::from(format!(
                                    "{} [{}] {}",
                                    if allowed { "✓" } else { "+" },
                                    sk.scope.label(),
                                    sk.name
                                )))
                        })),
                )
        })
        // Comunicação por Arquivos & DAG: Depende de / Arquivos de Entrada / Handoff Para
        .child(
            div()
                .rounded(px(12.0))
                .bg(theme::bg_surface())
                .border_1()
                .border_color(theme::border())
                .p(px(11.0))
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .text_color(theme::text_primary())
                        .child("Dependências (DAG) & Comunicação por Arquivos (bus/)"),
                )
                // Depende de
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .items_center()
                        .gap(px(6.0))
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme::text_muted())
                                .child("Aguarda agentes:"),
                        )
                        .children(
                            ed.agents
                                .iter()
                                .filter(|a| a.id != ed.draft_id)
                                .enumerate()
                                .map(|(idx, other)| {
                                    let oid = other.id.clone();
                                    let checked = ed.draft_depends_on.iter().any(|d| d == &oid);
                                    div()
                                        .id(("ag-dep", idx))
                                        .cursor_pointer()
                                        .px(px(8.0))
                                        .py(px(4.0))
                                        .rounded(px(7.0))
                                        .bg(if checked {
                                            theme::tint_lime()
                                        } else {
                                            theme::bg_panel()
                                        })
                                        .border_1()
                                        .border_color(if checked {
                                            theme::accent_lime()
                                        } else {
                                            theme::border_subtle()
                                        })
                                        .text_xs()
                                        .text_color(if checked {
                                            theme::accent_lime()
                                        } else {
                                            theme::text_secondary()
                                        })
                                        .on_click(cx.listener(move |this, _ev, _win, cx| {
                                            this.state.toggle_agent_draft_dep(&oid);
                                            cx.notify();
                                        }))
                                        .child(SharedString::from(format!(
                                            "{} {}",
                                            if checked { "✓" } else { "+" },
                                            other.name
                                        )))
                                }),
                        ),
                )
                // Arquivos que lê do barramento
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .items_center()
                        .gap(px(6.0))
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme::text_muted())
                                .child("Lê arquivos de entrada:"),
                        )
                        .children(available_bus_files.into_iter().enumerate().map(|(idx, fname)| {
                            let checked = ed.draft_input_files.iter().any(|f| f == &fname);
                            let fname_click = fname.clone();
                            div()
                                .id(("ag-inp-file", idx))
                                .cursor_pointer()
                                .px(px(8.0))
                                .py(px(4.0))
                                .rounded(px(7.0))
                                .bg(if checked {
                                    theme::tint_cyan()
                                } else {
                                    theme::bg_panel()
                                })
                                .border_1()
                                .border_color(if checked {
                                    theme::accent_cyan()
                                } else {
                                    theme::border_subtle()
                                })
                                .text_xs()
                                .text_color(if checked {
                                    theme::accent_cyan()
                                } else {
                                    theme::text_secondary()
                                })
                                .on_click(cx.listener(move |this, _ev, _win, cx| {
                                    this.state.toggle_agent_draft_input_file(&fname_click);
                                    cx.notify();
                                }))
                                .child(SharedString::from(format!(
                                    "{} {}",
                                    if checked { "✓" } else { "+" },
                                    fname
                                )))
                        })),
                )
                // Destinatários do handoff
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .items_center()
                        .gap(px(6.0))
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme::text_muted())
                                .child("Envia arquivo para:"),
                        )
                        .children(
                            ed.agents
                                .iter()
                                .filter(|a| a.id != ed.draft_id)
                                .enumerate()
                                .map(|(idx, other)| {
                                    let oid = other.id.clone();
                                    let checked = ed.draft_handoff_to.iter().any(|h| h == &oid);
                                    div()
                                        .id(("ag-handoff", idx))
                                        .cursor_pointer()
                                        .px(px(8.0))
                                        .py(px(4.0))
                                        .rounded(px(7.0))
                                        .bg(if checked {
                                            theme::tint_lime()
                                        } else {
                                            theme::bg_panel()
                                        })
                                        .border_1()
                                        .border_color(if checked {
                                            theme::accent_lime()
                                        } else {
                                            theme::border_subtle()
                                        })
                                        .text_xs()
                                        .text_color(if checked {
                                            theme::accent_lime()
                                        } else {
                                            theme::text_secondary()
                                        })
                                        .on_click(cx.listener(move |this, _ev, _win, cx| {
                                            this.state.toggle_agent_draft_handoff(&oid);
                                            cx.notify();
                                        }))
                                        .child(SharedString::from(format!(
                                            "{} {}",
                                            if checked { "→" } else { "+" },
                                            other.name
                                        )))
                                }),
                        ),
                ),
        )
        // Instruções do Agente (multi-linha)
        .child({
            let active = app.state.active_input == ActiveInput::AgentInstructions;
            let text = if ed.draft_instructions.is_empty() {
                if active {
                    "Digite as instruções deste agente (Enter = nova linha, Ctrl+V = colar)...|".to_string()
                } else {
                    "Clique para editar as instruções detalhadas deste agente...".to_string()
                }
            } else if active {
                format!("{}|", ed.draft_instructions)
            } else {
                ed.draft_instructions.clone()
            };
            div()
                .flex()
                .flex_col()
                .gap(px(5.0))
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme::text_secondary())
                        .child("Instruções do Agente (Enter = nova linha • Ctrl+V = colar)"),
                )
                .child(
                    div()
                        .id("ag-in-instructions")
                        .cursor_pointer()
                        .min_h(px(120.0))
                        .rounded(px(10.0))
                        .bg(theme::bg_surface())
                        .border_1()
                        .border_color(if active {
                            theme::accent_lime()
                        } else {
                            theme::border_strong()
                        })
                        .p(px(10.0))
                        .text_xs()
                        .text_color(if ed.draft_instructions.is_empty() {
                            theme::text_muted()
                        } else {
                            theme::text_primary()
                        })
                        .on_click(cx.listener(|this, _ev, win, cx| {
                            this.state.active_input = ActiveInput::AgentInstructions;
                            win.focus(&this.focus_handle);
                            cx.notify();
                        }))
                        .child(SharedString::from(text)),
                )
        })
        .into_any_element()
}

fn render_field(
    id: &'static str,
    label: &'static str,
    value: &str,
    placeholder: &'static str,
    active: bool,
    target: ActiveInput,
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
        .flex_1()
        .min_w_0()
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
                .rounded(px(8.0))
                .bg(theme::bg_surface())
                .border_1()
                .border_color(if active {
                    theme::accent_lime()
                } else {
                    theme::border_strong()
                })
                .px(px(10.0))
                .py(px(7.0))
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

fn render_chip_toggle<F>(
    id: &'static str,
    checked: bool,
    label: &'static str,
    on_click: F,
) -> impl IntoElement
where
    F: Fn(&gpui::ClickEvent, &mut gpui::Window, &mut gpui::App) + 'static,
{
    div()
        .id(id)
        .cursor_pointer()
        .px(px(10.0))
        .py(px(6.0))
        .rounded(px(8.0))
        .bg(if checked {
            theme::tint_lime()
        } else {
            theme::bg_surface()
        })
        .border_1()
        .border_color(if checked {
            theme::accent_lime()
        } else {
            theme::border_subtle()
        })
        .text_xs()
        .font_weight(FontWeight::BOLD)
        .text_color(if checked {
            theme::accent_lime()
        } else {
            theme::text_muted()
        })
        .on_click(on_click)
        .child(SharedString::from(format!(
            "{} {label}",
            if checked { "[✓]" } else { "[ ]" }
        )))
}
