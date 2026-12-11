use std::path::Path;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::Result;
use crate::tools::{mask_secret, save_env_key};

#[derive(Debug, Clone)]
pub struct AiProviderPreset {
    pub id: &'static str,
    pub name: &'static str,
    pub subtitle: &'static str,
    pub env_key: &'static str,
    pub default_base_url: &'static str,
    pub default_primary_model: &'static str,
    pub default_fast_model: &'static str,
    pub requires_api_key: bool,
    pub is_anthropic_native: bool,
}

pub const AI_PROVIDER_PRESETS: &[AiProviderPreset] = &[
    AiProviderPreset {
        id: "anthropic",
        name: "Anthropic (Claude Nativo)",
        subtitle: "Prompt Caching ephemeral nativo (-90% tokens)",
        env_key: "ANTHROPIC_API_KEY",
        default_base_url: "https://api.anthropic.com",
        default_primary_model: "claude-sonnet-4-6",
        default_fast_model: "claude-haiku-4-5",
        requires_api_key: true,
        is_anthropic_native: true,
    },
    AiProviderPreset {
        id: "openai",
        name: "OpenAI",
        subtitle: "GPT-4.1 / o3 / o4-mini oficial",
        env_key: "OPENAI_API_KEY",
        default_base_url: "https://api.openai.com/v1",
        default_primary_model: "gpt-4.1",
        default_fast_model: "gpt-4.1-mini",
        requires_api_key: true,
        is_anthropic_native: false,
    },
    AiProviderPreset {
        id: "openrouter",
        name: "OpenRouter",
        subtitle: "300+ modelos (Claude, Gemini, DeepSeek, Llama) numa chave",
        env_key: "OPENROUTER_API_KEY",
        default_base_url: "https://openrouter.ai/api/v1",
        default_primary_model: "anthropic/claude-sonnet-4-6",
        default_fast_model: "anthropic/claude-haiku-4-5",
        requires_api_key: true,
        is_anthropic_native: false,
    },
    AiProviderPreset {
        id: "gemini",
        name: "Google Gemini",
        subtitle: "Gemini 2.5 Pro & Flash via endpoint compatível",
        env_key: "GEMINI_API_KEY",
        default_base_url: "https://generativelanguage.googleapis.com/v1beta/openai",
        default_primary_model: "gemini-2.5-pro",
        default_fast_model: "gemini-2.5-flash",
        requires_api_key: true,
        is_anthropic_native: false,
    },
    AiProviderPreset {
        id: "nous",
        name: "Nous Portal (Hermes Cloud)",
        subtitle: "Modelos Hermes 3 & inferência oficial Nous Research",
        env_key: "NOUS_API_KEY",
        default_base_url: "https://inference-api.nousresearch.com/v1",
        default_primary_model: "Hermes-3-Llama-3.1-70B",
        default_fast_model: "Hermes-3-Llama-3.1-8B",
        requires_api_key: true,
        is_anthropic_native: false,
    },
    AiProviderPreset {
        id: "hermes_server",
        name: "Hermes Agent Server",
        subtitle: "Conecta direto ao servidor HTTP local/remoto do Hermes (:8642)",
        env_key: "HERMES_API_KEY",
        default_base_url: "http://127.0.0.1:8642/v1",
        default_primary_model: "hermes-agent",
        default_fast_model: "hermes-agent",
        requires_api_key: false,
        is_anthropic_native: false,
    },
    AiProviderPreset {
        id: "groq",
        name: "Groq LPU",
        subtitle: "Inferência ultra-rápida para Llama 3.3 & Mixtral",
        env_key: "GROQ_API_KEY",
        default_base_url: "https://api.groq.com/openai/v1",
        default_primary_model: "llama-3.3-70b-versatile",
        default_fast_model: "llama-3.1-8b-instant",
        requires_api_key: true,
        is_anthropic_native: false,
    },
    AiProviderPreset {
        id: "fireworks",
        name: "Fireworks AI",
        subtitle: "DeepSeek V3 / R1 & Llama de baixa latência",
        env_key: "FIREWORKS_API_KEY",
        default_base_url: "https://api.fireworks.ai/inference/v1",
        default_primary_model: "accounts/fireworks/models/deepseek-v3",
        default_fast_model: "accounts/fireworks/models/llama-v3p1-8b-instruct",
        requires_api_key: true,
        is_anthropic_native: false,
    },
    AiProviderPreset {
        id: "deepseek",
        name: "DeepSeek",
        subtitle: "API oficial DeepSeek-V3 & DeepSeek-R1",
        env_key: "DEEPSEEK_API_KEY",
        default_base_url: "https://api.deepseek.com/v1",
        default_primary_model: "deepseek-chat",
        default_fast_model: "deepseek-chat",
        requires_api_key: true,
        is_anthropic_native: false,
    },
    AiProviderPreset {
        id: "ollama",
        name: "Ollama / LM Studio (Local)",
        subtitle: "100% offline na sua GPU local — custo $0.00",
        env_key: "OLLAMA_API_KEY",
        default_base_url: "http://127.0.0.1:11434/v1",
        default_primary_model: "qwen2.5:14b",
        default_fast_model: "llama3.2:3b",
        requires_api_key: false,
        is_anthropic_native: false,
    },
];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiProviderStatus {
    pub id: String,
    pub name: String,
    pub subtitle: String,
    pub env_key: String,
    pub configured: bool,
    pub is_active: bool,
    pub key_preview: String,
    pub base_url: String,
    pub primary_model: String,
    pub fast_model: String,
    pub requires_api_key: bool,
}

#[derive(Debug, Clone)]
pub struct ServiceApiPreset {
    pub id: &'static str,
    pub name: &'static str,
    pub role: &'static str,
    pub key_env: &'static str,
    pub url_env: &'static str,
    pub default_url: &'static str,
    pub alt_url: Option<(&'static str, &'static str)>,
}

pub const EXTERNAL_SERVICE_APIS: &[ServiceApiPreset] = &[
    ServiceApiPreset {
        id: "elevenlabs",
        name: "ElevenLabs (Voz & Timestamps)",
        role: "Etapas 04 (Voice Preview) e 5A (Audio Master com /with-timestamps)",
        key_env: "ELEVENLABS_API_KEY",
        url_env: "ELEVENLABS_BASE_URL",
        default_url: "https://api.elevenlabs.io",
        alt_url: None,
    },
    ServiceApiPreset {
        id: "firecrawl",
        name: "Firecrawl (Ingestão & Scrape 0-Token)",
        role: "Etapa 02 (Extração limpa de artigos/wikis em Markdown)",
        key_env: "FIRECRAWL_API_KEY",
        url_env: "FIRECRAWL_URL",
        default_url: "http://localhost:3002/v2/scrape",
        alt_url: Some(("Usar Firecrawl Cloud", "https://api.firecrawl.dev/v2/scrape")),
    },
    ServiceApiPreset {
        id: "monid",
        name: "Monid.ai (Inteligência de Demanda)",
        role: "Etapa 01 (Sinais de mercado YouTube, concorrência e saldo de carteira)",
        key_env: "MONID_API_KEY",
        url_env: "MONID_BASE_URL",
        default_url: "https://api.monid.ai",
        alt_url: None,
    },
    ServiceApiPreset {
        id: "oraculo",
        name: "Oráculo (CTR & Fila de Upload YouTube)",
        role: "Etapa 01 (Métricas históricas) e Etapa 08 (Publicação automatizada)",
        key_env: "ORACULO_API_KEY",
        url_env: "ORACULO_BASE_URL",
        default_url: "http://localhost:8080",
        alt_url: None,
    },
];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServiceApiStatus {
    pub id: String,
    pub name: String,
    pub role: String,
    pub key_env: String,
    pub url_env: String,
    pub configured: bool,
    pub key_preview: String,
    pub current_url: String,
    pub alt_url_label: Option<String>,
    pub alt_url_value: Option<String>,
}

pub fn find_provider_preset(id: &str) -> Option<&'static AiProviderPreset> {
    AI_PROVIDER_PRESETS.iter().find(|p| p.id == id)
}

pub fn inspect_ai_providers() -> Vec<AiProviderStatus> {
    let active_id = std::env::var("DARKOPS_LLM_PROVIDER")
        .ok()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| {
            if std::env::var("ANTHROPIC_API_KEY")
                .map(|v| !v.trim().is_empty())
                .unwrap_or(false)
            {
                "anthropic".to_string()
            } else if std::env::var("OPENROUTER_API_KEY")
                .map(|v| !v.trim().is_empty())
                .unwrap_or(false)
            {
                "openrouter".to_string()
            } else {
                "openai".to_string()
            }
        });

    let active_openai_base = std::env::var("OPENAI_BASE_URL").ok();
    let active_anthropic_base = std::env::var("ANTHROPIC_BASE_URL").ok();
    let model_override = std::env::var("DARKOPS_DEFAULT_MODEL")
        .ok()
        .filter(|s| !s.trim().is_empty());

    AI_PROVIDER_PRESETS
        .iter()
        .map(|preset| {
            let key_val = std::env::var(preset.env_key).ok().unwrap_or_default();
            let has_key = !key_val.trim().is_empty();
            let is_active = active_id == preset.id;
            let configured = if preset.requires_api_key {
                has_key
            } else {
                has_key || is_active
            };

            let base_url = if is_active {
                if preset.is_anthropic_native {
                    active_anthropic_base
                        .clone()
                        .filter(|s| !s.trim().is_empty())
                        .unwrap_or_else(|| preset.default_base_url.to_string())
                } else {
                    active_openai_base
                        .clone()
                        .filter(|s| !s.trim().is_empty())
                        .unwrap_or_else(|| preset.default_base_url.to_string())
                }
            } else if preset.id == "hermes_server" {
                std::env::var("HERMES_SERVER_URL")
                    .ok()
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or_else(|| preset.default_base_url.to_string())
            } else {
                preset.default_base_url.to_string()
            };

            let primary_model = if is_active {
                model_override
                    .clone()
                    .unwrap_or_else(|| preset.default_primary_model.to_string())
            } else {
                preset.default_primary_model.to_string()
            };

            AiProviderStatus {
                id: preset.id.to_string(),
                name: preset.name.to_string(),
                subtitle: preset.subtitle.to_string(),
                env_key: preset.env_key.to_string(),
                configured,
                is_active,
                key_preview: if has_key {
                    mask_secret(&key_val)
                } else if !preset.requires_api_key {
                    "Dispensa chave (Local)".to_string()
                } else {
                    "Não configurada".to_string()
                },
                base_url,
                primary_model,
                fast_model: preset.default_fast_model.to_string(),
                requires_api_key: preset.requires_api_key,
            }
        })
        .collect()
}

pub fn inspect_service_apis() -> Vec<ServiceApiStatus> {
    EXTERNAL_SERVICE_APIS
        .iter()
        .map(|svc| {
            let key_val = std::env::var(svc.key_env).ok().unwrap_or_default();
            let has_key = !key_val.trim().is_empty();
            let current_url = std::env::var(svc.url_env)
                .ok()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| svc.default_url.to_string());
            let is_local = current_url.contains("localhost") || current_url.contains("127.0.0.1");

            ServiceApiStatus {
                id: svc.id.to_string(),
                name: svc.name.to_string(),
                role: svc.role.to_string(),
                key_env: svc.key_env.to_string(),
                url_env: svc.url_env.to_string(),
                configured: has_key || is_local,
                key_preview: if has_key {
                    mask_secret(&key_val)
                } else if is_local {
                    "Modo Local (chave opcional)".to_string()
                } else {
                    "Chave ausente".to_string()
                },
                current_url,
                alt_url_label: svc.alt_url.map(|(l, _)| l.to_string()),
                alt_url_value: svc.alt_url.map(|(_, u)| u.to_string()),
            }
        })
        .collect()
}

/// Configure and activate one of the AI providers in `.env` (and optionally update channel YAML models).
pub fn activate_ai_provider(
    env_path: &Path,
    provider_id: &str,
    new_api_key: Option<&str>,
    custom_base_url: Option<&str>,
    custom_primary_model: Option<&str>,
    sync_channels_dir: Option<&Path>,
) -> Result<String> {
    let preset = find_provider_preset(provider_id).unwrap_or(&AI_PROVIDER_PRESETS[0]);

    if let Some(k) = new_api_key.map(str::trim).filter(|s| !s.is_empty()) {
        save_env_key(env_path, preset.env_key, k)?;
    }

    let resolved_key = std::env::var(preset.env_key).ok().unwrap_or_default();
    let resolved_url = custom_base_url
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(preset.default_base_url);
    let resolved_model = custom_primary_model
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(preset.default_primary_model);

    save_env_key(env_path, "DARKOPS_LLM_PROVIDER", preset.id)?;
    save_env_key(env_path, "DARKOPS_DEFAULT_MODEL", resolved_model)?;

    if preset.is_anthropic_native {
        save_env_key(env_path, "ANTHROPIC_BASE_URL", resolved_url)?;
    } else {
        save_env_key(env_path, "OPENAI_BASE_URL", resolved_url)?;
        if !resolved_key.trim().is_empty() {
            save_env_key(env_path, "OPENAI_API_KEY", resolved_key.trim())?;
        } else if !preset.requires_api_key {
            save_env_key(env_path, "OPENAI_API_KEY", "local-no-key")?;
        }
        if preset.id == "hermes_server" {
            save_env_key(env_path, "HERMES_SERVER_URL", resolved_url)?;
        }
    }

    if let Some(ch_dir) = sync_channels_dir {
        if let Ok(entries) = std::fs::read_dir(ch_dir) {
            for entry in entries.flatten() {
                let yaml_path = entry.path().join("channel.yaml");
                if yaml_path.is_file() {
                    if let Ok(raw) = std::fs::read_to_string(&yaml_path) {
                        if let Ok(mut doc) = serde_yaml::from_str::<Value>(&raw) {
                            let mut changed = false;
                            if let Some(root) = doc.as_object_mut() {
                                root.insert(
                                    "default_model".to_string(),
                                    Value::String(resolved_model.to_string()),
                                );
                                changed = true;
                            }
                            if let Some(models) =
                                doc.get_mut("models").and_then(Value::as_object_mut)
                            {
                                for k in ["ideation", "dossier", "script"] {
                                    models.insert(
                                        k.to_string(),
                                        Value::String(resolved_model.to_string()),
                                    );
                                }
                                let fast = if custom_primary_model
                                    .map(str::trim)
                                    .filter(|s| !s.is_empty())
                                    .is_some()
                                {
                                    resolved_model
                                } else {
                                    preset.default_fast_model
                                };
                                for k in ["risk_check", "vision_filter", "metadata", "learning"] {
                                    models.insert(k.to_string(), Value::String(fast.to_string()));
                                }
                                changed = true;
                            }
                            if changed {
                                if let Ok(out) = serde_yaml::to_string(&doc) {
                                    let _ = std::fs::write(&yaml_path, out);
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    Ok(format!(
        "Provedor '{}' ativado ({}) com modelo padrão '{}'.",
        preset.name, resolved_url, resolved_model
    ))
}

/// Save external service API key and/or endpoint URL in `.env`.
pub fn save_service_api_config(
    env_path: &Path,
    service_id: &str,
    new_key: Option<&str>,
    new_url: Option<&str>,
) -> Result<String> {
    let svc = EXTERNAL_SERVICE_APIS
        .iter()
        .find(|s| s.id == service_id)
        .unwrap_or(&EXTERNAL_SERVICE_APIS[0]);

    if let Some(k) = new_key.map(str::trim).filter(|s| !s.is_empty()) {
        save_env_key(env_path, svc.key_env, k)?;
    }
    if let Some(u) = new_url.map(str::trim).filter(|s| !s.is_empty()) {
        save_env_key(env_path, svc.url_env, u)?;
    }

    Ok(format!("Configuração de {} salva no .env!", svc.name))
}

/// Test live connectivity to an AI provider endpoint.
pub async fn test_ai_provider_connection(
    provider_id: &str,
    base_url: &str,
    api_key: Option<&str>,
) -> (bool, String) {
    let start = Instant::now();
    let clean_base = base_url.trim().trim_end_matches('/');
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(8))
        .build()
        .unwrap_or_else(|_| reqwest::Client::new());

    let url = if provider_id == "anthropic" {
        if clean_base.ends_with("/v1") {
            format!("{clean_base}/models")
        } else {
            format!("{clean_base}/v1/models")
        }
    } else if clean_base.ends_with("/v1") || clean_base.ends_with("/openai") {
        format!("{clean_base}/models")
    } else {
        format!("{clean_base}/v1/models")
    };

    let mut req = client.get(&url);
    if let Some(k) = api_key.map(str::trim).filter(|s| !s.is_empty()) {
        if provider_id == "anthropic" {
            req = req
                .header("x-api-key", k)
                .header("anthropic-version", "2023-06-01");
        } else {
            req = req.bearer_auth(k);
        }
    }

    match req.send().await {
        Ok(resp) if resp.status().is_success() => {
            let ms = start.elapsed().as_millis();
            let body: Value = resp.json().await.unwrap_or(Value::Null);
            let count = body
                .get("data")
                .and_then(Value::as_array)
                .map(|a| a.len())
                .unwrap_or(0);
            (
                true,
                format!("Conexão OK ({ms} ms) — {count} modelo(s) listados em {url}"),
            )
        }
        Ok(resp) => (
            false,
            format!("Endpoint respondeu HTTP {} em {url}", resp.status()),
        ),
        Err(err) => (false, format!("Falha ao conectar em {url}: {err}")),
    }
}

/// Test live connectivity to an external service API (ElevenLabs, Firecrawl, Monid, Oráculo).
pub async fn test_service_api_connection(
    service_id: &str,
    base_url: &str,
    api_key: Option<&str>,
) -> (bool, String) {
    let start = Instant::now();
    let clean = base_url.trim().trim_end_matches('/');
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(8))
        .build()
        .unwrap_or_else(|_| reqwest::Client::new());

    let (probe_url, auth_header) = match service_id {
        "elevenlabs" => (format!("{clean}/v1/user"), Some("xi-api-key")),
        "monid" => (format!("{clean}/v1/wallet"), None),
        "oraculo" => (format!("{clean}/health"), None),
        _ => (clean.to_string(), None),
    };

    let mut req = client.get(&probe_url);
    if let Some(k) = api_key.map(str::trim).filter(|s| !s.is_empty()) {
        if let Some(h) = auth_header {
            req = req.header(h, k);
        } else {
            req = req.bearer_auth(k);
        }
    }

    match req.send().await {
        Ok(resp) if resp.status().is_success() || resp.status().as_u16() == 405 => (
            true,
            format!(
                "Serviço acessível ({} ms, HTTP {}) em {probe_url}",
                start.elapsed().as_millis(),
                resp.status().as_u16()
            ),
        ),
        Ok(resp) => (
            false,
            format!("Serviço retornou HTTP {} em {probe_url}", resp.status()),
        ),
        Err(err) => (false, format!("Não foi possível alcançar {probe_url}: {err}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn activates_ai_provider_and_syncs_channel_yaml() {
        let tmp = TempDir::new().unwrap();
        let env_file = tmp.path().join(".env");
        let ch_dir = tmp.path().join("channels");
        std::fs::create_dir_all(ch_dir.join("test-ch")).unwrap();
        std::fs::write(
            ch_dir.join("test-ch/channel.yaml"),
            "slug: test-ch\nname: Test\nmodels:\n  ideation: old\n  script: old\n  metadata: old\n",
        )
        .unwrap();

        let msg = activate_ai_provider(
            &env_file,
            "openrouter",
            Some("sk-or-test-999999999"),
            None,
            Some("anthropic/claude-3.7-sonnet"),
            Some(&ch_dir),
        )
        .unwrap();

        assert!(msg.contains("OpenRouter"));
        let env_raw = std::fs::read_to_string(&env_file).unwrap();
        assert!(env_raw.contains("DARKOPS_LLM_PROVIDER=openrouter"));
        assert!(env_raw.contains("OPENAI_BASE_URL=https://openrouter.ai/api/v1"));

        let yaml_raw = std::fs::read_to_string(ch_dir.join("test-ch/channel.yaml")).unwrap();
        assert!(yaml_raw.contains("anthropic/claude-3.7-sonnet"));
    }
}
