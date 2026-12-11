use gpui::prelude::*;
use gpui::{div, px, Context, FontWeight, SharedString};

use crate::state::{ActiveInput, IntegrationsTab};
use crate::theme;
use crate::DarkOpsApp;

/// Main workspace view for "APIs, IA & Hermes" (`Screen::Integrations`).
pub fn render_integrations_screen(
    app: &DarkOpsApp,
    cx: &mut Context<DarkOpsApp>,
) -> impl IntoElement {
    let active_tab = app.state.integrations.tab;
    let active_provider_name = app
        .state
        .integrations
        .ai_providers
        .iter()
        .find(|p| p.is_active)
        .map(|p| p.name.clone())
        .unwrap_or_else(|| "Não definido".to_string());
    let hermes_found = app.state.integrations.hermes_scan.exists;

    let tabs: &[(IntegrationsTab, &str, String)] = &[
        (
            IntegrationsTab::AiProviders,
            "Fornecedores de IA (LLMs)",
            format!("Ativo: {active_provider_name}"),
        ),
        (
            IntegrationsTab::ServiceApis,
            "Menu de APIs Externas",
            format!(
                "{}/{} configuradas",
                app.state
                    .integrations
                    .service_apis
                    .iter()
                    .filter(|s| s.configured)
                    .count(),
                app.state.integrations.service_apis.len()
            ),
        ),
        (
            IntegrationsTab::HermesBridge,
            "Ponte Hermes Agent",
            if hermes_found {
                format!(
                    "~/.hermes detectado ({} skills)",
                    app.state.integrations.hermes_scan.skills.len()
                )
            } else {
                "Conectar servidor ou pasta".to_string()
            },
        ),
    ];

    div()
        .flex_1()
        .min_w_0()
        .min_h_0()
        .flex()
        .flex_col()
        .gap(px(10.0))
        // Sub-Tab Selector Bar
        .child(
            div()
                .rounded(px(14.0))
                .bg(theme::bg_panel())
                .border_1()
                .border_color(theme::border())
                .p(px(8.0))
                .flex()
                .flex_row()
                .gap(px(8.0))
                .children(tabs.iter().enumerate().map(|(idx, (tab, title, sub))| {
                    let is_active = active_tab == *tab;
                    let tab_copy = *tab;
                    div()
                        .id(("integ-subtab", idx))
                        .cursor_pointer()
                        .flex_1()
                        .rounded(px(10.0))
                        .px(px(12.0))
                        .py(px(8.0))
                        .bg(if is_active {
                            theme::tint_lime()
                        } else {
                            theme::bg_surface()
                        })
                        .border_1()
                        .border_color(if is_active {
                            theme::accent_lime()
                        } else {
                            theme::border_subtle()
                        })
                        .hover(|s| s.bg(theme::bg_elevated()))
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .on_click(cx.listener(move |this, _ev, _win, cx| {
                            this.state.integrations.tab = tab_copy;
                            this.state.active_input = ActiveInput::None;
                            cx.notify();
                        }))
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(if is_active {
                                    theme::accent_lime()
                                } else {
                                    theme::text_primary()
                                })
                                .child(*title),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme::text_muted())
                                .child(SharedString::from(sub.clone())),
                        )
                })),
        )
        // Active Sub-Tab Workspace
        .child(match active_tab {
            IntegrationsTab::AiProviders => render_ai_providers_tab(app, cx).into_any_element(),
            IntegrationsTab::ServiceApis => render_service_apis_tab(app, cx).into_any_element(),
            IntegrationsTab::HermesBridge => render_hermes_bridge_tab(app, cx).into_any_element(),
        })
}

// =============================================================================
// Tab 1: Fornecedores de IA (10 LLM Providers)
// =============================================================================

fn render_ai_providers_tab(app: &DarkOpsApp, cx: &mut Context<DarkOpsApp>) -> impl IntoElement {
    let integ = &app.state.integrations;
    let selected_idx = integ.selected_provider_idx;
    let selected = integ.ai_providers.get(selected_idx);

    div()
        .flex_1()
        .min_h_0()
        .flex()
        .flex_row()
        .gap(px(10.0))
        // Left Column: 10 AI Provider Cards
        .child(
            div()
                .id("ai-providers-list-scroll")
                .w(px(360.0))
                .h_full()
                .overflow_y_scroll()
                .rounded(px(14.0))
                .bg(theme::bg_panel())
                .border_1()
                .border_color(theme::border())
                .p(px(12.0))
                .flex()
                .flex_col()
                .gap(px(7.0))
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .text_color(theme::text_muted())
                        .child("ESCOLHA O FORNECEDOR DE IA"),
                )
                .children(integ.ai_providers.iter().enumerate().map(|(idx, prov)| {
                    let is_sel = idx == selected_idx;
                    div()
                        .id(("ai-prov-card", idx))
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
                        } else if prov.is_active {
                            theme::border_strong()
                        } else {
                            theme::border_subtle()
                        })
                        .hover(|s| s.bg(theme::bg_hover()))
                        .flex()
                        .flex_col()
                        .gap(px(3.0))
                        .on_click(cx.listener(move |this, _ev, _win, cx| {
                            this.state.select_ai_provider(idx);
                            cx.notify();
                        }))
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
                                        .gap(px(6.0))
                                        .child(
                                            div()
                                                .w(px(7.0))
                                                .h(px(7.0))
                                                .rounded(px(99.0))
                                                .bg(if prov.configured {
                                                    theme::accent_lime()
                                                } else {
                                                    theme::border_strong()
                                                }),
                                        )
                                        .child(
                                            div()
                                                .text_xs()
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(theme::text_primary())
                                                .child(SharedString::from(prov.name.clone())),
                                        ),
                                )
                                .when(prov.is_active, |el| {
                                    el.child(
                                        div()
                                            .px(px(6.0))
                                            .py(px(1.0))
                                            .rounded(px(5.0))
                                            .bg(theme::accent_lime())
                                            .text_xs()
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(theme::accent_lime_text())
                                            .child("ATIVO"),
                                    )
                                }),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme::text_muted())
                                .child(SharedString::from(prov.subtitle.clone())),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(if prov.configured {
                                    theme::accent_lime()
                                } else {
                                    theme::text_muted()
                                })
                                .child(SharedString::from(format!(
                                    "{} • {}",
                                    prov.env_key, prov.key_preview
                                ))),
                        )
                })),
        )
        // Right Column: Selected Provider Connection Form
        .child(
            div()
                .flex_1()
                .min_w_0()
                .h_full()
                .rounded(px(14.0))
                .bg(theme::bg_panel())
                .border_1()
                .border_color(theme::border())
                .p(px(16.0))
                .flex()
                .flex_col()
                .gap(px(14.0))
                .children(selected.map(|prov| {
                    let sync_models = integ.sync_provider_models_to_channels;
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(14.0))
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .justify_between()
                                .items_start()
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap(px(3.0))
                                        .child(
                                            div()
                                                .text_base()
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(theme::accent_lime())
                                                .child(SharedString::from(prov.name.clone())),
                                        )
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(theme::text_secondary())
                                                .child(SharedString::from(prov.subtitle.clone())),
                                        ),
                                )
                                .child(
                                    div()
                                        .px(px(9.0))
                                        .py(px(4.0))
                                        .rounded(px(7.0))
                                        .bg(if prov.configured {
                                            theme::tint_lime()
                                        } else {
                                            theme::tint_amber()
                                        })
                                        .text_xs()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(if prov.configured {
                                            theme::accent_lime()
                                        } else {
                                            theme::accent_amber()
                                        })
                                        .child(SharedString::from(prov.key_preview.clone())),
                                ),
                        )
                        // Field 1: API Key
                        .child(render_labeled_input(
                            "prov-api-key-input",
                            &format!(
                                "1. Chave de API ({}) {}",
                                prov.env_key,
                                if prov.requires_api_key {
                                    "— Cole com Ctrl+V"
                                } else {
                                    "— Opcional para servidor local"
                                }
                            ),
                            &integ.provider_key_input,
                            &format!(
                                "Clique e pressione Ctrl+V para definir {} (deixe vazio para manter a atual)...",
                                prov.env_key
                            ),
                            true,
                            app.state.active_input == ActiveInput::ProviderApiKey,
                            ActiveInput::ProviderApiKey,
                            cx,
                        ))
                        // Field 2: Base URL
                        .child(render_labeled_input(
                            "prov-base-url-input",
                            "2. Base URL / Endpoint HTTP",
                            &integ.provider_url_input,
                            "https://...",
                            false,
                            app.state.active_input == ActiveInput::ProviderBaseUrl,
                            ActiveInput::ProviderBaseUrl,
                            cx,
                        ))
                        // Field 3: Default Primary Model
                        .child(render_labeled_input(
                            "prov-model-input",
                            "3. Modelo Principal de Raciocínio & Roteiro",
                            &integ.provider_model_input,
                            "Nome do modelo (ex: claude-sonnet-4-6, gpt-4.1, qwen2.5:14b)...",
                            false,
                            app.state.active_input == ActiveInput::ProviderModel,
                            ActiveInput::ProviderModel,
                            cx,
                        ))
                        // Checkbox: sync models across channel.yaml files
                        .child(
                            div()
                                .id("chk-sync-prov-models")
                                .cursor_pointer()
                                .rounded(px(9.0))
                                .bg(theme::bg_surface())
                                .border_1()
                                .border_color(if sync_models {
                                    theme::accent_lime()
                                } else {
                                    theme::border()
                                })
                                .px(px(12.0))
                                .py(px(9.0))
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(8.0))
                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                    this.state.integrations.sync_provider_models_to_channels =
                                        !this.state.integrations.sync_provider_models_to_channels;
                                    cx.notify();
                                }))
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(if sync_models {
                                            theme::accent_lime()
                                        } else {
                                            theme::text_muted()
                                        })
                                        .child(if sync_models { "[✓]" } else { "[ ]" }),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme::text_secondary())
                                        .child("Atualizar automaticamente o bloco `models:` dos canais (channel.yaml) para este fornecedor"),
                                ),
                        )
                        // Action Buttons
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .justify_end()
                                .gap(px(10.0))
                                .child(
                                    div()
                                        .id("btn-test-ai-prov")
                                        .cursor_pointer()
                                        .px(px(14.0))
                                        .py(px(8.0))
                                        .rounded(px(9.0))
                                        .bg(theme::bg_elevated())
                                        .border_1()
                                        .border_color(theme::border_strong())
                                        .hover(|s| s.bg(theme::bg_hover()))
                                        .text_xs()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(theme::text_primary())
                                        .on_click(cx.listener(|this, _ev, _win, cx| {
                                            this.state.test_selected_ai_provider_async();
                                            cx.notify();
                                        }))
                                        .child("Testar Conexão (/models)"),
                                )
                                .child(
                                    div()
                                        .id("btn-activate-ai-prov")
                                        .cursor_pointer()
                                        .px(px(16.0))
                                        .py(px(8.0))
                                        .rounded(px(9.0))
                                        .bg(theme::accent_lime())
                                        .hover(|s| s.bg(theme::accent_lime_hover()))
                                        .text_xs()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(theme::accent_lime_text())
                                        .on_click(cx.listener(|this, _ev, _win, cx| {
                                            this.state.save_and_activate_ai_provider();
                                            cx.notify();
                                        }))
                                        .child("Salvar & Ativar Fornecedor"),
                                ),
                        )
                })),
        )
}

// =============================================================================
// Tab 2: Menu de APIs Externas (ElevenLabs, Firecrawl, Monid, Oráculo)
// =============================================================================

fn render_service_apis_tab(app: &DarkOpsApp, cx: &mut Context<DarkOpsApp>) -> impl IntoElement {
    let integ = &app.state.integrations;
    let sel_idx = integ.selected_service_idx;
    let selected = integ.service_apis.get(sel_idx);

    div()
        .flex_1()
        .min_h_0()
        .flex()
        .flex_row()
        .gap(px(10.0))
        // Left: 4 Service Cards
        .child(
            div()
                .w(px(360.0))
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
                        .child("SERVIÇOS DE VOZ, SCRAPE & PUBLICAÇÃO"),
                )
                .children(integ.service_apis.iter().enumerate().map(|(idx, svc)| {
                    let active = idx == sel_idx;
                    div()
                        .id(("svc-api-card", idx))
                        .cursor_pointer()
                        .rounded(px(10.0))
                        .p(px(11.0))
                        .bg(if active {
                            theme::bg_elevated()
                        } else {
                            theme::bg_surface()
                        })
                        .border_1()
                        .border_color(if active {
                            theme::accent_lime()
                        } else {
                            theme::border_subtle()
                        })
                        .hover(|s| s.bg(theme::bg_hover()))
                        .flex()
                        .flex_col()
                        .gap(px(4.0))
                        .on_click(cx.listener(move |this, _ev, _win, cx| {
                            this.state.select_service_api(idx);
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
                                        .child(SharedString::from(svc.name.clone())),
                                )
                                .child(
                                    div()
                                        .px(px(6.0))
                                        .py(px(1.0))
                                        .rounded(px(5.0))
                                        .bg(if svc.configured {
                                            theme::tint_lime()
                                        } else {
                                            theme::tint_amber()
                                        })
                                        .text_xs()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(if svc.configured {
                                            theme::accent_lime()
                                        } else {
                                            theme::accent_amber()
                                        })
                                        .child(if svc.configured { "PRONTO" } else { "PENDENTE" }),
                                ),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme::text_muted())
                                .child(SharedString::from(svc.role.clone())),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme::text_secondary())
                                .child(SharedString::from(svc.current_url.clone())),
                        )
                })),
        )
        // Right: Selected Service API Configuration
        .child(
            div()
                .flex_1()
                .min_w_0()
                .h_full()
                .rounded(px(14.0))
                .bg(theme::bg_panel())
                .border_1()
                .border_color(theme::border())
                .p(px(16.0))
                .flex()
                .flex_col()
                .gap(px(14.0))
                .children(selected.map(|svc| {
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(14.0))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(3.0))
                                .child(
                                    div()
                                        .text_base()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(theme::accent_lime())
                                        .child(SharedString::from(svc.name.clone())),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme::text_secondary())
                                        .child(SharedString::from(format!(
                                            "{}  •  Status atual: {}",
                                            svc.role, svc.key_preview
                                        ))),
                                ),
                        )
                        .child(render_labeled_input(
                            "svc-api-key-input",
                            &format!("Chave de API ({}) — Ctrl+V para colar", svc.key_env),
                            &integ.service_key_input,
                            &format!(
                                "Cole o token {} (deixe vazio para manter o valor atual)...",
                                svc.key_env
                            ),
                            true,
                            app.state.active_input == ActiveInput::ServiceApiKey,
                            ActiveInput::ServiceApiKey,
                            cx,
                        ))
                        .child(render_labeled_input(
                            "svc-base-url-input",
                            &format!("Endpoint / URL ({})", svc.url_env),
                            &integ.service_url_input,
                            "https://...",
                            false,
                            app.state.active_input == ActiveInput::ServiceBaseUrl,
                            ActiveInput::ServiceBaseUrl,
                            cx,
                        ))
                        .children(svc.alt_url_label.as_ref().map(|alt_lbl| {
                            div()
                                .id("btn-svc-alt-url")
                                .cursor_pointer()
                                .w(px(220.0))
                                .px(px(10.0))
                                .py(px(6.0))
                                .rounded(px(8.0))
                                .bg(theme::bg_surface())
                                .border_1()
                                .border_color(theme::border_strong())
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme::accent_lime())
                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                    this.state.apply_service_alt_url();
                                    cx.notify();
                                }))
                                .child(SharedString::from(format!("⚡ {alt_lbl}")))
                        }))
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .justify_end()
                                .gap(px(10.0))
                                .child(
                                    div()
                                        .id("btn-test-svc-api")
                                        .cursor_pointer()
                                        .px(px(14.0))
                                        .py(px(8.0))
                                        .rounded(px(9.0))
                                        .bg(theme::bg_elevated())
                                        .border_1()
                                        .border_color(theme::border_strong())
                                        .hover(|s| s.bg(theme::bg_hover()))
                                        .text_xs()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(theme::text_primary())
                                        .on_click(cx.listener(|this, _ev, _win, cx| {
                                            this.state.test_selected_service_api_async();
                                            cx.notify();
                                        }))
                                        .child("Testar Endpoint"),
                                )
                                .child(
                                    div()
                                        .id("btn-save-svc-api")
                                        .cursor_pointer()
                                        .px(px(16.0))
                                        .py(px(8.0))
                                        .rounded(px(9.0))
                                        .bg(theme::accent_lime())
                                        .hover(|s| s.bg(theme::accent_lime_hover()))
                                        .text_xs()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(theme::accent_lime_text())
                                        .on_click(cx.listener(|this, _ev, _win, cx| {
                                            this.state.save_selected_service_api();
                                            cx.notify();
                                        }))
                                        .child("Salvar Configuração no .env"),
                                ),
                        )
                })),
        )
}

// =============================================================================
// Tab 3: Ponte Hermes Agent (Conectar Servidor + Importar ~/.hermes)
// =============================================================================

fn render_hermes_bridge_tab(app: &DarkOpsApp, cx: &mut Context<DarkOpsApp>) -> impl IntoElement {
    let integ = &app.state.integrations;
    let scan = &integ.hermes_scan;

    div()
        .id("hermes-bridge-scroll")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .gap(px(12.0))
        // Card 1: Direct Connection to Hermes HTTP / Gateway Server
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
                                .gap(px(2.0))
                                .child(
                                    div()
                                        .text_sm()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(theme::accent_lime())
                                        .child("1. Conectar ao Servidor / Gateway Hermes (HTTP OpenAI-Compatible)"),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme::text_muted())
                                        .child("Roteia as chamadas de IA do DarkStudio diretamente pelo seu agente Hermes ativo (padrão porta :8642)"),
                                ),
                        )
                        .children(integ.hermes_server_status.as_ref().map(|st| {
                            div()
                                .px(px(9.0))
                                .py(px(4.0))
                                .rounded(px(7.0))
                                .bg(if st.reachable {
                                    theme::tint_lime()
                                } else {
                                    theme::tint_amber()
                                })
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(if st.reachable {
                                    theme::accent_lime()
                                } else {
                                    theme::accent_amber()
                                })
                                .child(if st.reachable {
                                    SharedString::from(format!(
                                        "● ONLINE ({} modelos)",
                                        st.models.len()
                                    ))
                                } else {
                                    SharedString::from("● OFFLINE")
                                })
                        })),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .gap(px(10.0))
                        .child(
                            div()
                                .flex_1()
                                .child(render_labeled_input(
                                    "hermes-srv-url-input",
                                    "URL do Servidor Hermes",
                                    &integ.hermes_server_url_input,
                                    "http://127.0.0.1:8642/v1",
                                    false,
                                    app.state.active_input == ActiveInput::HermesServerUrl,
                                    ActiveInput::HermesServerUrl,
                                    cx,
                                )),
                        )
                        .child(
                            div()
                                .flex_1()
                                .child(render_labeled_input(
                                    "hermes-srv-key-input",
                                    "API_SERVER_KEY / Token Bearer (opcional)",
                                    &integ.hermes_server_key_input,
                                    "Deixe em branco para servidor local sem senha...",
                                    true,
                                    app.state.active_input == ActiveInput::HermesServerKey,
                                    ActiveInput::HermesServerKey,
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
                                .id("btn-hermes-ping")
                                .cursor_pointer()
                                .px(px(13.0))
                                .py(px(7.0))
                                .rounded(px(8.0))
                                .bg(theme::bg_elevated())
                                .border_1()
                                .border_color(theme::border_strong())
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme::text_primary())
                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                    this.state.ping_hermes_server_async();
                                    cx.notify();
                                }))
                                .child("Testar Servidor Hermes"),
                        )
                        .child(
                            div()
                                .id("btn-hermes-connect")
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
                                    this.state.connect_to_hermes_server();
                                    cx.notify();
                                }))
                                .child("Usar Hermes como Provedor de IA"),
                        ),
                ),
        )
        // Card 2: Scan & Import ~/.hermes Profile (Secrets, Models, Skills, SOUL.md)
        .child(
            div()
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
                                .flex()
                                .flex_col()
                                .gap(px(2.0))
                                .child(
                                    div()
                                        .text_sm()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(theme::text_primary())
                                        .child("2. Importar Configurações, Chaves, Modelos e Skills do Perfil Hermes (~/.hermes)"),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme::text_muted())
                                        .child("Lê automaticamente .env, config.yaml, auth.json, skills/**/SKILL.md e SOUL.md (suporta caminho Windows ou WSL)"),
                                ),
                        )
                        .child(
                            div()
                                .px(px(9.0))
                                .py(px(4.0))
                                .rounded(px(7.0))
                                .bg(if scan.exists {
                                    theme::tint_lime()
                                } else {
                                    theme::tint_amber()
                                })
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(if scan.exists {
                                    theme::accent_lime()
                                } else {
                                    theme::accent_amber()
                                })
                                .child(if scan.exists {
                                    "PERFIL ENCONTRADO"
                                } else {
                                    "PASTA NÃO ENCONTRADA"
                                }),
                        ),
                )
                // Directory input + Scan button
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_end()
                        .gap(px(8.0))
                        .child(
                            div().flex_1().child(render_labeled_input(
                                "hermes-dir-input",
                                "Diretório do Perfil Hermes (ex: C:\\Users\\voce\\.hermes ou \\\\wsl$\\Ubuntu\\home\\voce\\.hermes)",
                                &integ.hermes_dir_input,
                                "Cole com Ctrl+V o caminho da pasta .hermes...",
                                false,
                                app.state.active_input == ActiveInput::HermesDirInput,
                                ActiveInput::HermesDirInput,
                                cx,
                            )),
                        )
                        .child(
                            div()
                                .id("btn-rescan-hermes")
                                .cursor_pointer()
                                .px(px(14.0))
                                .py(px(8.0))
                                .rounded(px(9.0))
                                .bg(theme::bg_elevated())
                                .border_1()
                                .border_color(theme::border_strong())
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(theme::text_primary())
                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                    this.state.rescan_hermes_dir();
                                    cx.notify();
                                }))
                                .child("Escanear Pasta"),
                        ),
                )
                // Detected inventory summary badges
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .gap(px(8.0))
                        .child(render_file_pill("config.yaml", scan.has_config_yaml))
                        .child(render_file_pill(".env", scan.has_env_file))
                        .child(render_file_pill("auth.json", scan.has_auth_json))
                        .child(render_file_pill("SOUL.md", scan.has_soul_md))
                        .child(
                            div()
                                .px(px(9.0))
                                .py(px(4.0))
                                .rounded(px(7.0))
                                .bg(theme::bg_surface())
                                .text_xs()
                                .text_color(theme::text_secondary())
                                .child(SharedString::from(format!(
                                    "Modelo Hermes: {}  •  {} chaves  •  {} skills",
                                    scan.default_model.as_deref().unwrap_or("-"),
                                    scan.secrets.len(),
                                    scan.skills.len()
                                ))),
                        ),
                )
                // Preview of discovered secrets & skills when found
                .when(!scan.secrets.is_empty() || !scan.skills.is_empty(), |el| {
                    el.child(
                        div()
                            .flex()
                            .flex_row()
                            .gap(px(10.0))
                            .child(
                                div()
                                    .flex_1()
                                    .rounded(px(10.0))
                                    .bg(theme::bg_surface())
                                    .border_1()
                                    .border_color(theme::border_subtle())
                                    .p(px(10.0))
                                    .flex()
                                    .flex_col()
                                    .gap(px(4.0))
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(theme::accent_lime())
                                            .child(SharedString::from(format!(
                                                "Chaves & Tokens Detectados ({})",
                                                scan.secrets.len()
                                            ))),
                                    )
                                    .children(scan.secrets.iter().take(6).map(|sec| {
                                        div()
                                            .text_xs()
                                            .text_color(theme::text_secondary())
                                            .child(SharedString::from(format!(
                                                "• {} ({}) -> {}",
                                                sec.source_key,
                                                sec.masked_value,
                                                sec.mapped_darkops_key
                                                    .as_deref()
                                                    .unwrap_or("ignorado")
                                            )))
                                    })),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .rounded(px(10.0))
                                    .bg(theme::bg_surface())
                                    .border_1()
                                    .border_color(theme::border_subtle())
                                    .p(px(10.0))
                                    .flex()
                                    .flex_col()
                                    .gap(px(4.0))
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(theme::accent_lime())
                                            .child(SharedString::from(format!(
                                                "Skills do Hermes Detectadas ({})",
                                                scan.skills.len()
                                            ))),
                                    )
                                    .when(scan.skills.is_empty(), |b| {
                                        b.child(
                                            div()
                                                .text_xs()
                                                .text_color(theme::text_muted())
                                                .child("Nenhuma SKILL.md em skills/"),
                                        )
                                    })
                                    .children(scan.skills.iter().take(6).map(|sk| {
                                        div()
                                            .text_xs()
                                            .text_color(theme::text_secondary())
                                            .child(SharedString::from(format!(
                                                "• [{}] {}: {}",
                                                sk.category, sk.name, sk.description
                                            )))
                                    })),
                            ),
                    )
                })
                // 4 Import Checkboxes
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .child(render_toggle_row(
                            "chk-hermes-secrets",
                            integ.hermes_import_secrets,
                            "Importar Chaves de API, Tokens OAuth (auth.json) & Provedor para o .env do DarkStudio",
                            cx.listener(|this, _ev, _win, cx| {
                                this.state.integrations.hermes_import_secrets =
                                    !this.state.integrations.hermes_import_secrets;
                                cx.notify();
                            }),
                        ))
                        .child(render_toggle_row(
                            "chk-hermes-models",
                            integ.hermes_import_models,
                            "Sincronizar Modelos Padrão/Fast do config.yaml do Hermes nos canais do DarkStudio",
                            cx.listener(|this, _ev, _win, cx| {
                                this.state.integrations.hermes_import_models =
                                    !this.state.integrations.hermes_import_models;
                                cx.notify();
                            }),
                        ))
                        .child(render_toggle_row(
                            "chk-hermes-skills",
                            integ.hermes_import_skills,
                            "Importar Skills (skills/**/SKILL.md) para a Biblioteca Global (skills/hermes/)",
                            cx.listener(|this, _ev, _win, cx| {
                                this.state.integrations.hermes_import_skills =
                                    !this.state.integrations.hermes_import_skills;
                                cx.notify();
                            }),
                        ))
                        .child(render_toggle_row(
                            "chk-hermes-soul",
                            integ.hermes_import_soul,
                            "Extrair diretrizes do SOUL.md para a Memória Editorial (skills/pitfalls.md)",
                            cx.listener(|this, _ev, _win, cx| {
                                this.state.integrations.hermes_import_soul =
                                    !this.state.integrations.hermes_import_soul;
                                cx.notify();
                            }),
                        )),
                )
                .children(integ.hermes_last_import.as_ref().map(|res| {
                    div()
                        .rounded(px(10.0))
                        .bg(theme::tint_lime())
                        .border_1()
                        .border_color(theme::accent_lime())
                        .p(px(10.0))
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme::accent_lime())
                        .child(SharedString::from(format!("✓ {}", res.summary)))
                }))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .justify_end()
                        .child(
                            div()
                                .id("btn-hermes-import-all")
                                .cursor_pointer()
                                .px(px(18.0))
                                .py(px(9.0))
                                .rounded(px(9.0))
                                .bg(theme::accent_lime())
                                .hover(|s| s.bg(theme::accent_lime_hover()))
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(theme::accent_lime_text())
                                .on_click(cx.listener(|this, _ev, _win, cx| {
                                    this.state.execute_hermes_import();
                                    cx.notify();
                                }))
                                .child("Importar Tudo Selecionado do Hermes"),
                        ),
                ),
        )
}

#[allow(clippy::too_many_arguments)]
fn render_labeled_input(
    id: &'static str,
    label: &str,
    value: &str,
    placeholder: &str,
    secret: bool,
    active: bool,
    target_input: ActiveInput,
    cx: &mut Context<DarkOpsApp>,
) -> impl IntoElement {
    let is_empty = value.is_empty();
    let shown = if is_empty {
        if active {
            format!("{placeholder}|")
        } else {
            placeholder.to_string()
        }
    } else if secret {
        let dots = "•".repeat(value.chars().count().min(42));
        if active {
            format!("{dots}|")
        } else {
            dots
        }
    } else if active {
        format!("{value}|")
    } else {
        value.to_string()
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
                .child(SharedString::from(label.to_string())),
        )
        .child(
            div()
                .id(id)
                .cursor_pointer()
                .rounded(px(9.0))
                .bg(theme::bg_surface())
                .border_1()
                .border_color(if active {
                    theme::accent_lime()
                } else {
                    theme::border_strong()
                })
                .px(px(11.0))
                .py(px(8.0))
                .text_xs()
                .text_color(if is_empty {
                    theme::text_muted()
                } else {
                    theme::text_primary()
                })
                .on_click(cx.listener(move |this, _ev, win, cx| {
                    this.state.active_input = target_input;
                    win.focus(&this.focus_handle);
                    cx.notify();
                }))
                .child(SharedString::from(shown)),
        )
}

fn render_file_pill(name: &'static str, found: bool) -> impl IntoElement {
    div()
        .px(px(8.0))
        .py(px(4.0))
        .rounded(px(7.0))
        .bg(if found {
            theme::tint_lime()
        } else {
            theme::bg_surface()
        })
        .border_1()
        .border_color(if found {
            theme::accent_lime()
        } else {
            theme::border_subtle()
        })
        .text_xs()
        .font_weight(FontWeight::BOLD)
        .text_color(if found {
            theme::accent_lime()
        } else {
            theme::text_muted()
        })
        .child(SharedString::from(format!(
            "{} {}",
            if found { "✓" } else { "–" },
            name
        )))
}

fn render_toggle_row<F>(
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
        .rounded(px(8.0))
        .bg(theme::bg_surface())
        .border_1()
        .border_color(if checked {
            theme::border_strong()
        } else {
            theme::border_subtle()
        })
        .px(px(10.0))
        .py(px(7.0))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(8.0))
        .on_click(on_click)
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::BOLD)
                .text_color(if checked {
                    theme::accent_lime()
                } else {
                    theme::text_muted()
                })
                .child(if checked { "[✓]" } else { "[ ]" }),
        )
        .child(div().text_xs().text_color(theme::text_secondary()).child(label))
}
