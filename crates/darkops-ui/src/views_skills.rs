use darkops_core::config::SkillScope;
use gpui::prelude::*;
use gpui::{div, px, Context, FontWeight, SharedString};

use crate::state::{ActiveInput, SkillScopeFilter};
use crate::theme;
use crate::DarkOpsApp;

/// Tela 3: Biblioteca Unificada de Skills (Global, Canal, Hermes) + Controle de Acesso por Agente.
pub fn render_skills_screen(app: &DarkOpsApp, cx: &mut Context<DarkOpsApp>) -> impl IntoElement {
    let ed = &app.state.skills_editor;
    let filtered_indices = app.state.filtered_skill_indices();
    let active_channel_slug = app.state.agents_editor.channel_slug.clone();

    div()
        .flex_1()
        .min_w_0()
        .min_h_0()
        .flex()
        .flex_col()
        .gap(px(10.0))
        // Barra superior de filtros e criação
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
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .gap(px(6.0))
                        .children(
                            [
                                (SkillScopeFilter::All, "Todas"),
                                (SkillScopeFilter::Global, "Globais"),
                                (SkillScopeFilter::Channel, "Do Canal"),
                                (SkillScopeFilter::Hermes, "Hermes"),
                            ]
                            .into_iter()
                            .enumerate()
                            .map(|(idx, (flt, lbl))| {
                                let active = ed.scope_filter == flt;
                                div()
                                    .id(("sk-filter", idx))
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
                                        this.state.skills_editor.scope_filter = flt;
                                        cx.notify();
                                    }))
                                    .child(lbl)
                            }),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .gap(px(8.0))
                        .child(
                            div()
                                .id("btn-skill-new-global")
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
                                    this.state.start_new_skill(SkillScope::Global);
                                    win.focus(&this.focus_handle);
                                    cx.notify();
                                }))
                                .child("+ Nova Skill Global"),
                        )
                        .when(!active_channel_slug.is_empty(), |el| {
                            let ch_slug = active_channel_slug.clone();
                            el.child(
                                div()
                                    .id("btn-skill-new-channel")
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
                                    .on_click(cx.listener(move |this, _ev, win, cx| {
                                        this.state
                                            .start_new_skill(SkillScope::Channel(ch_slug.clone()));
                                        win.focus(&this.focus_handle);
                                        cx.notify();
                                    }))
                                    .child("+ Skill do Canal"),
                            )
                        }),
                ),
        )
        // Corpo: Lista à esquerda + Editor e Matriz de Permissão por Agente à direita
        .child(
            div()
                .flex_1()
                .min_w_0()
                .min_h_0()
                .flex()
                .flex_row()
                .gap(px(10.0))
                .child(
                    div()
                        .w(px(320.0))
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
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(theme::text_muted())
                                .child(SharedString::from(format!(
                                    "SKILLS DISPONÍVEIS ({})",
                                    filtered_indices.len()
                                ))),
                        )
                        .child(
                            div()
                                .id("skills-list-scroll")
                                .flex_1()
                                .min_h_0()
                                .overflow_y_scroll()
                                .flex()
                                .flex_col()
                                .gap(px(6.0))
                                .children(filtered_indices.into_iter().map(|orig_idx| {
                                    let sk = &ed.skills[orig_idx];
                                    let is_sel = !ed.is_new && ed.selected_idx == Some(orig_idx);
                                    div()
                                        .id(("skill-item", orig_idx))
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
                                        .gap(px(3.0))
                                        .on_click(cx.listener(move |this, _ev, _win, cx| {
                                            this.state.select_skill_in_editor(orig_idx);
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
                                                        .text_color(theme::text_primary())
                                                        .child(SharedString::from(sk.name.clone())),
                                                )
                                                .child(
                                                    div()
                                                        .px(px(6.0))
                                                        .py(px(1.0))
                                                        .rounded(px(5.0))
                                                        .bg(theme::bg_panel())
                                                        .text_xs()
                                                        .text_color(theme::accent_lime())
                                                        .child(SharedString::from(
                                                            sk.scope.label(),
                                                        )),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(theme::text_muted())
                                                .child(SharedString::from(sk.id.clone())),
                                        )
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(theme::text_secondary())
                                                .child(SharedString::from(sk.description.clone())),
                                        )
                                })),
                        ),
                )
                .child(render_skill_editor(app, cx)),
        )
}

fn render_skill_editor(app: &DarkOpsApp, cx: &mut Context<DarkOpsApp>) -> impl IntoElement {
    let ed = &app.state.skills_editor;
    let selected_skill_id = if !ed.is_new {
        ed.selected_idx
            .and_then(|i| ed.skills.get(i))
            .map(|s| s.id.clone())
    } else {
        None
    };

    div()
        .id("skill-editor-scroll")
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
                        .child(SharedString::from(if ed.is_new {
                            format!("Nova Skill ({})", ed.draft_scope.label())
                        } else if let Some(ref sid) = selected_skill_id {
                            format!("Editando: {sid}")
                        } else {
                            "Selecione ou crie uma skill".to_string()
                        })),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .gap(px(8.0))
                        .when(!ed.is_new && ed.selected_idx.is_some(), |el| {
                            el.child(
                                div()
                                    .id("btn-skill-delete")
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
                                        this.state.delete_selected_skill();
                                        cx.notify();
                                    }))
                                    .child("Excluir"),
                            )
                        })
                        .child(
                            div()
                                .id("btn-skill-save")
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
                                    this.state.save_current_skill();
                                    cx.notify();
                                }))
                                .child("Salvar Skill"),
                        ),
                ),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .gap(px(10.0))
                .child(render_skill_field(
                    "sk-in-name",
                    "Nome da Skill",
                    &ed.draft_name,
                    "Ex: Roteiro Didático",
                    app.state.active_input == ActiveInput::SkillName,
                    ActiveInput::SkillName,
                    cx,
                ))
                .child(render_skill_field(
                    "sk-in-slug",
                    "Slug do Arquivo (.md)",
                    &ed.draft_slug,
                    "Ex: roteiro-didatico",
                    app.state.active_input == ActiveInput::SkillSlug,
                    ActiveInput::SkillSlug,
                    cx,
                ))
                .child(render_skill_field(
                    "sk-in-cat",
                    "Categoria",
                    &ed.draft_category,
                    "pesquisa | roteiro | seo | visual",
                    app.state.active_input == ActiveInput::SkillCategory,
                    ActiveInput::SkillCategory,
                    cx,
                )),
        )
        .child(render_skill_field(
            "sk-in-desc",
            "Descrição curta",
            &ed.draft_description,
            "O que esta skill ensina o agente a fazer...",
            app.state.active_input == ActiveInput::SkillDesc,
            ActiveInput::SkillDesc,
            cx,
        ))
        // Acesso por Agente do canal atual
        .when_some(selected_skill_id, |el, sid| {
            let ag_ed = &app.state.agents_editor;
            if ag_ed.agents.is_empty() {
                el
            } else {
                el.child(
                    div()
                        .rounded(px(12.0))
                        .bg(theme::bg_surface())
                        .border_1()
                        .border_color(theme::border())
                        .p(px(10.0))
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(theme::text_primary())
                                .child(SharedString::from(format!(
                                    "Quais agentes do canal #{} têm acesso a '{}':",
                                    ag_ed.channel_slug, sid
                                ))),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .flex_wrap()
                                .gap(px(6.0))
                                .children(ag_ed.agents.iter().enumerate().map(|(a_idx, ag)| {
                                    let has_access = ag.allowed_skills.iter().any(|s| s == &sid);
                                    let sid_clone = sid.clone();
                                    div()
                                        .id(("sk-ag-access", a_idx))
                                        .cursor_pointer()
                                        .px(px(9.0))
                                        .py(px(5.0))
                                        .rounded(px(8.0))
                                        .bg(if has_access {
                                            theme::tint_lime()
                                        } else {
                                            theme::bg_panel()
                                        })
                                        .border_1()
                                        .border_color(if has_access {
                                            theme::accent_lime()
                                        } else {
                                            theme::border_subtle()
                                        })
                                        .text_xs()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(if has_access {
                                            theme::accent_lime()
                                        } else {
                                            theme::text_secondary()
                                        })
                                        .on_click(cx.listener(move |this, _ev, _win, cx| {
                                            this.state
                                                .toggle_skill_access_for_agent(a_idx, &sid_clone);
                                            cx.notify();
                                        }))
                                        .child(SharedString::from(format!(
                                            "{} {}",
                                            if has_access { "✓" } else { "+" },
                                            ag.name
                                        )))
                                })),
                        ),
                )
            }
        })
        // Corpo Markdown da Skill
        .child({
            let active = app.state.active_input == ActiveInput::SkillBody;
            let text = if ed.draft_body.is_empty() {
                if active {
                    "Escreva o conteúdo Markdown da skill (Enter = nova linha, Ctrl+V = colar)...|".to_string()
                } else {
                    "Clique para editar as instruções da skill...".to_string()
                }
            } else if active {
                format!("{}|", ed.draft_body)
            } else {
                ed.draft_body.clone()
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
                        .child("Conteúdo Markdown da Skill (Enter = nova linha • Ctrl+V = colar)"),
                )
                .child(
                    div()
                        .id("sk-in-body")
                        .cursor_pointer()
                        .min_h(px(210.0))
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
                        .text_color(if ed.draft_body.is_empty() {
                            theme::text_muted()
                        } else {
                            theme::text_primary()
                        })
                        .on_click(cx.listener(|this, _ev, win, cx| {
                            this.state.active_input = ActiveInput::SkillBody;
                            win.focus(&this.focus_handle);
                            cx.notify();
                        }))
                        .child(SharedString::from(text)),
                )
        })
}

fn render_skill_field(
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
