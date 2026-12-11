use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::time::Duration;

use crate::error::{AppError, Result};

const ANTHROPIC_VERSION: &str = "2023-06-01";
const ANTHROPIC_PROMPT_CACHING_BETA: &str = "prompt-caching-2024-07-31";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VisionImage {
    pub media_type: String,
    pub base64_data: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LlmRequest {
    pub model: String,
    pub system_cached_prefix: String,
    pub user_message: String,
    pub images: Vec<VisionImage>,
    pub max_tokens: u32,
    pub temperature: Option<f32>,
    #[serde(default)]
    pub session_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LlmResponse {
    pub provider: String,
    pub model: String,
    pub text: String,
    pub input_tokens: i64,
    pub cached_tokens: i64,
    pub output_tokens: i64,
    pub cost_usd: f64,
}

#[derive(Debug, Clone)]
pub struct LlmClient {
    http: reqwest::Client,
    anthropic_api_key: Option<String>,
    anthropic_base_url: String,
    openai_api_key: Option<String>,
    openai_base_url: String,
    forced_provider: Option<String>,
    model_override: Option<String>,
}

impl LlmClient {
    pub fn new(
        anthropic_api_key: Option<String>,
        anthropic_base_url: String,
        openai_api_key: Option<String>,
        openai_base_url: String,
    ) -> Self {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(180))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());

        Self {
            http,
            anthropic_api_key: normalize_opt(anthropic_api_key),
            anthropic_base_url: anthropic_base_url.trim().trim_end_matches('/').to_string(),
            openai_api_key: normalize_opt(openai_api_key),
            openai_base_url: openai_base_url.trim().trim_end_matches('/').to_string(),
            forced_provider: None,
            model_override: None,
        }
    }

    pub fn with_provider_routing(
        mut self,
        forced_provider: Option<String>,
        model_override: Option<String>,
    ) -> Self {
        self.forced_provider = normalize_opt(forced_provider);
        self.model_override = normalize_opt(model_override);
        self
    }

    fn is_local_openai_url(&self) -> bool {
        self.openai_base_url.contains("127.0.0.1") || self.openai_base_url.contains("localhost")
    }

    pub fn is_configured(&self) -> bool {
        self.anthropic_api_key.is_some()
            || self.openai_api_key.is_some()
            || matches!(
                self.forced_provider.as_deref(),
                Some("ollama" | "hermes_server")
            )
    }

    /// Execute a completion request with Zero Tool Bloat (never sends `tools`).
    pub async fn complete(&self, req: &LlmRequest) -> Result<LlmResponse> {
        let mut effective_req = req.clone();
        if let Some(ref override_model) = self.model_override {
            if effective_req.model.trim().is_empty()
                || matches!(
                    self.forced_provider.as_deref(),
                    Some("ollama" | "hermes_server")
                )
            {
                effective_req.model = override_model.clone();
            }
        }

        let force_openai_compat = matches!(
            self.forced_provider.as_deref(),
            Some(
                "openai"
                    | "openrouter"
                    | "gemini"
                    | "nous"
                    | "hermes_server"
                    | "groq"
                    | "fireworks"
                    | "deepseek"
                    | "ollama"
                    | "openai_compat"
            )
        );

        let model_lower = effective_req.model.trim().to_lowercase();
        let is_claude = model_lower.starts_with("claude");
        let is_clearly_openai = model_lower.starts_with("gpt-")
            || model_lower.starts_with("o1")
            || model_lower.starts_with("o3")
            || model_lower.starts_with("o4")
            || model_lower.starts_with("chatgpt-")
            || model_lower.starts_with("openai/");

        let use_anthropic = if force_openai_compat {
            false
        } else if self.forced_provider.as_deref() == Some("anthropic") {
            true
        } else if is_claude {
            self.anthropic_api_key.is_some() || self.openai_api_key.is_none()
        } else {
            self.anthropic_api_key.is_some() && !is_clearly_openai
        };

        if use_anthropic {
            self.complete_anthropic(&effective_req).await
        } else {
            self.complete_openai(&effective_req).await
        }
    }

    async fn complete_anthropic(&self, req: &LlmRequest) -> Result<LlmResponse> {
        let api_key = self.anthropic_api_key.as_deref().ok_or_else(|| {
            AppError::Config("ANTHROPIC_API_KEY não configurada".to_string())
        })?;

        let url = if self.anthropic_base_url.ends_with("/v1") {
            format!("{}/messages", self.anthropic_base_url)
        } else {
            format!("{}/v1/messages", self.anthropic_base_url)
        };

        let mut user_content: Vec<Value> = Vec::with_capacity(req.images.len() + 1);
        for img in &req.images {
            user_content.push(json!({
                "type": "image",
                "source": {
                    "type": "base64",
                    "media_type": img.media_type,
                    "data": img.base64_data,
                }
            }));
        }
        user_content.push(json!({
            "type": "text",
            "text": req.user_message,
        }));

        // Zero Tool Bloat: deliberately omit any `tools` or `tool_choice` field.
        let mut body = Map::new();
        body.insert("model".to_string(), json!(req.model));
        body.insert("max_tokens".to_string(), json!(req.max_tokens));
        if let Some(temp) = req.temperature {
            body.insert("temperature".to_string(), json!(temp));
        }
        if !req.system_cached_prefix.trim().is_empty() {
            body.insert(
                "system".to_string(),
                json!([
                    {
                        "type": "text",
                        "text": req.system_cached_prefix,
                        "cache_control": { "type": "ephemeral" }
                    }
                ]),
            );
        }
        body.insert(
            "messages".to_string(),
            json!([
                {
                    "role": "user",
                    "content": user_content,
                }
            ]),
        );

        let resp = self
            .http
            .post(&url)
            .header("x-api-key", api_key)
            .header("anthropic-version", ANTHROPIC_VERSION)
            .header("anthropic-beta", ANTHROPIC_PROMPT_CACHING_BETA)
            .json(&Value::Object(body))
            .send()
            .await?;

        let status = resp.status();
        if !status.is_success() {
            let err_body = resp.text().await.unwrap_or_default();
            return Err(AppError::ExternalApi {
                provider: "anthropic".to_string(),
                message: format!("HTTP {}: {}", status.as_u16(), err_body),
            });
        }

        let parsed: AnthropicResponse = resp.json().await?;
        let text = parsed
            .content
            .into_iter()
            .filter_map(|block| {
                if block.kind.as_deref() == Some("text") {
                    block.text
                } else {
                    None
                }
            })
            .collect::<Vec<_>>()
            .join("\n");

        let model = parsed.model.unwrap_or_else(|| req.model.clone());
        let usage = parsed.usage.unwrap_or_default();
        let raw_input_tokens = usage.input_tokens.unwrap_or(0);
        let cache_creation_tokens = usage.cache_creation_input_tokens.unwrap_or(0);
        let cached_tokens = usage.cache_read_input_tokens.unwrap_or(0);
        let output_tokens = usage.output_tokens.unwrap_or(0);

        let input_tokens = raw_input_tokens + cache_creation_tokens;
        let mut cost_usd =
            Self::estimate_cost_usd(&model, input_tokens, cached_tokens, output_tokens);
        if cache_creation_tokens > 0 {
            let (input_rate, _, _) = pricing_per_million(&model);
            cost_usd += (cache_creation_tokens.max(0) as f64 / 1_000_000.0) * (input_rate * 0.25);
        }

        Ok(LlmResponse {
            provider: "anthropic".to_string(),
            model,
            text,
            input_tokens,
            cached_tokens,
            output_tokens,
            cost_usd,
        })
    }

    async fn complete_openai(&self, req: &LlmRequest) -> Result<LlmResponse> {
        let fallback_local = self.is_local_openai_url();
        let api_key = match self.openai_api_key.as_deref() {
            Some(k) => k,
            None if fallback_local => "local-no-key",
            None => {
                return Err(AppError::Config(
                    "Chave de API do provedor OpenAI-compatível não configurada".to_string(),
                ))
            }
        };

        let url = format!("{}/chat/completions", self.openai_base_url);

        let mut messages: Vec<Value> = Vec::new();
        if !req.system_cached_prefix.trim().is_empty() {
            messages.push(json!({
                "role": "system",
                "content": req.system_cached_prefix,
            }));
        }

        if req.images.is_empty() {
            messages.push(json!({
                "role": "user",
                "content": req.user_message,
            }));
        } else {
            let mut parts: Vec<Value> = Vec::with_capacity(req.images.len() + 1);
            parts.push(json!({
                "type": "text",
                "text": req.user_message,
            }));
            for img in &req.images {
                let data_uri = format!("data:{};base64,{}", img.media_type, img.base64_data);
                parts.push(json!({
                    "type": "image_url",
                    "image_url": { "url": data_uri }
                }));
            }
            messages.push(json!({
                "role": "user",
                "content": parts,
            }));
        }

        // Zero Tool Bloat: deliberately omit any `tools` or `tool_choice` field.
        let mut body = Map::new();
        body.insert("model".to_string(), json!(req.model));
        body.insert("max_tokens".to_string(), json!(req.max_tokens));
        if let Some(temp) = req.temperature {
            body.insert("temperature".to_string(), json!(temp));
        }
        if let Some(sid) = req.session_id.as_deref().filter(|s| !s.trim().is_empty()) {
            body.insert("user".to_string(), json!(sid));
        }
        body.insert("messages".to_string(), Value::Array(messages));

        let mut http_req = self.http.post(&url).bearer_auth(api_key);
        if self.is_local_openai_url() {
            if let Some(sid) = req.session_id.as_deref().filter(|s| !s.trim().is_empty()) {
                http_req = http_req.header("x-session-id", sid);
            }
        }

        let resp = http_req.json(&Value::Object(body)).send().await?;

        let status = resp.status();
        if !status.is_success() {
            let err_body = resp.text().await.unwrap_or_default();
            return Err(AppError::ExternalApi {
                provider: "openai".to_string(),
                message: format!("HTTP {}: {}", status.as_u16(), err_body),
            });
        }

        let parsed: OpenAiResponse = resp.json().await?;
        let text = parsed
            .choices
            .into_iter()
            .next()
            .and_then(|c| c.message.content)
            .unwrap_or_default();

        let model = parsed.model.unwrap_or_else(|| req.model.clone());
        let usage = parsed.usage.unwrap_or_default();
        let prompt_tokens = usage.prompt_tokens.unwrap_or(0);
        let cached_tokens = usage
            .prompt_tokens_details
            .and_then(|d| d.cached_tokens)
            .unwrap_or(0);
        let input_tokens = (prompt_tokens - cached_tokens).max(0);
        let output_tokens = usage.completion_tokens.unwrap_or(0);
        let cost_usd = Self::estimate_cost_usd(&model, input_tokens, cached_tokens, output_tokens);

        Ok(LlmResponse {
            provider: "openai".to_string(),
            model,
            text,
            input_tokens,
            cached_tokens,
            output_tokens,
            cost_usd,
        })
    }

    /// Estimate USD cost using per-1M token pricing for Claude 4.x and OpenAI models.
    pub fn estimate_cost_usd(
        model: &str,
        input_tokens: i64,
        cached_tokens: i64,
        output_tokens: i64,
    ) -> f64 {
        let (input_per_m, cached_per_m, output_per_m) = pricing_per_million(model);
        let inp = input_tokens.max(0) as f64 / 1_000_000.0;
        let cached = cached_tokens.max(0) as f64 / 1_000_000.0;
        let out = output_tokens.max(0) as f64 / 1_000_000.0;
        inp * input_per_m + cached * cached_per_m + out * output_per_m
    }
}

/// Returns `(input_usd_per_1m, cached_read_usd_per_1m, output_usd_per_1m)`.
fn pricing_per_million(model: &str) -> (f64, f64, f64) {
    let m = model.trim().to_lowercase();
    if m.contains("claude-opus-4-6") || m.contains("claude-opus-4-5") {
        (5.0, 0.50, 25.0)
    } else if m.contains("opus") {
        (15.0, 1.50, 75.0)
    } else if m.contains("claude-sonnet-4-6") || m.contains("sonnet") {
        (3.0, 0.30, 15.0)
    } else if m.contains("claude-haiku-4-5") {
        (1.0, 0.10, 5.0)
    } else if m.contains("haiku") {
        (0.80, 0.08, 4.0)
    } else if m.contains("gpt-4o-mini") {
        (0.15, 0.075, 0.60)
    } else if m.contains("gpt-4o") {
        (2.50, 1.25, 10.0)
    } else {
        // Sensible default fallback (Sonnet-tier pricing)
        (3.0, 0.30, 15.0)
    }
}

fn normalize_opt(v: Option<String>) -> Option<String> {
    v.map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

#[derive(Debug, Deserialize)]
struct AnthropicResponse {
    model: Option<String>,
    #[serde(default)]
    content: Vec<AnthropicContentBlock>,
    usage: Option<AnthropicUsage>,
}

#[derive(Debug, Deserialize)]
struct AnthropicContentBlock {
    #[serde(rename = "type")]
    kind: Option<String>,
    text: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
struct AnthropicUsage {
    input_tokens: Option<i64>,
    cache_creation_input_tokens: Option<i64>,
    cache_read_input_tokens: Option<i64>,
    output_tokens: Option<i64>,
}

#[derive(Debug, Deserialize)]
struct OpenAiResponse {
    model: Option<String>,
    #[serde(default)]
    choices: Vec<OpenAiChoice>,
    usage: Option<OpenAiUsage>,
}

#[derive(Debug, Deserialize)]
struct OpenAiChoice {
    message: OpenAiMessage,
}

#[derive(Debug, Deserialize)]
struct OpenAiMessage {
    content: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
struct OpenAiUsage {
    prompt_tokens: Option<i64>,
    completion_tokens: Option<i64>,
    prompt_tokens_details: Option<OpenAiPromptTokensDetails>,
}

#[derive(Debug, Default, Deserialize)]
struct OpenAiPromptTokensDetails {
    cached_tokens: Option<i64>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use wiremock::matchers::{header, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    #[tokio::test]
    async fn anthropic_prompt_caching_headers_no_tools_and_cost() {
        let server = MockServer::start().await;

        Mock::given(method("POST"))
            .and(path("/v1/messages"))
            .and(header("x-api-key", "sk-ant-test"))
            .and(header("anthropic-version", "2023-06-01"))
            .and(header("anthropic-beta", "prompt-caching-2024-07-31"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "id": "msg_123",
                "model": "claude-sonnet-4-6",
                "content": [
                    { "type": "text", "text": "Roteiro aprovado." }
                ],
                "usage": {
                    "input_tokens": 1000,
                    "cache_creation_input_tokens": 0,
                    "cache_read_input_tokens": 20000,
                    "output_tokens": 2000
                }
            })))
            .mount(&server)
            .await;

        let client = LlmClient::new(
            Some("sk-ant-test".to_string()),
            server.uri(),
            None,
            "https://api.openai.com/v1".to_string(),
        );
        assert!(client.is_configured());

        let resp = client
            .complete(&LlmRequest {
                model: "claude-sonnet-4-6".to_string(),
                system_cached_prefix: "Cached Channel Bible".to_string(),
                user_message: "Analise esta thumbnail.".to_string(),
                images: vec![VisionImage {
                    media_type: "image/png".to_string(),
                    base64_data: "iVBORw0KGgo=".to_string(),
                }],
                max_tokens: 1024,
                temperature: Some(0.3),
                session_id: None,
            })
            .await
            .expect("Anthropic completion should succeed");

        let received = server.received_requests().await.expect("requests recorded");
        assert_eq!(received.len(), 1);
        let req_body: Value = serde_json::from_slice(&received[0].body).unwrap();
        // Zero Tool Bloat: `tools` must NOT be present
        assert!(req_body.get("tools").is_none());
        assert_eq!(
            req_body.pointer("/system/0/type").and_then(|v| v.as_str()),
            Some("text")
        );
        assert_eq!(
            req_body.pointer("/system/0/text").and_then(|v| v.as_str()),
            Some("Cached Channel Bible")
        );
        assert_eq!(
            req_body
                .pointer("/system/0/cache_control/type")
                .and_then(|v| v.as_str()),
            Some("ephemeral")
        );
        assert_eq!(
            req_body
                .pointer("/messages/0/content/0/type")
                .and_then(|v| v.as_str()),
            Some("image")
        );
        assert_eq!(
            req_body
                .pointer("/messages/0/content/0/source/media_type")
                .and_then(|v| v.as_str()),
            Some("image/png")
        );

        assert_eq!(resp.provider, "anthropic");
        assert_eq!(resp.model, "claude-sonnet-4-6");
        assert_eq!(resp.text, "Roteiro aprovado.");
        assert_eq!(resp.input_tokens, 1000);
        assert_eq!(resp.cached_tokens, 20000);
        assert_eq!(resp.output_tokens, 2000);

        let expected_cost =
            LlmClient::estimate_cost_usd("claude-sonnet-4-6", 1000, 20000, 2000);
        // 1k * $3/1M ($0.003) + 20k * $0.30/1M ($0.006) + 2k * $15/1M ($0.030) = $0.039
        assert!((resp.cost_usd - expected_cost).abs() < 1e-9);
        assert!((resp.cost_usd - 0.039).abs() < 1e-9);
    }

    #[tokio::test]
    async fn openai_compatible_path_and_cached_tokens() {
        let server = MockServer::start().await;

        Mock::given(method("POST"))
            .and(path("/v1/chat/completions"))
            .and(header("authorization", "Bearer sk-openai-test"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "model": "gpt-4o",
                "choices": [
                    { "message": { "role": "assistant", "content": "OK OpenAI" } }
                ],
                "usage": {
                    "prompt_tokens": 5000,
                    "completion_tokens": 1000,
                    "prompt_tokens_details": {
                        "cached_tokens": 3000
                    }
                }
            })))
            .mount(&server)
            .await;

        let client = LlmClient::new(
            Some("sk-ant-test".to_string()),
            "https://api.anthropic.com".to_string(),
            Some("sk-openai-test".to_string()),
            format!("{}/v1", server.uri()),
        );

        let resp = client
            .complete(&LlmRequest {
                model: "gpt-4o".to_string(),
                system_cached_prefix: "System prefix".to_string(),
                user_message: "Check image".to_string(),
                images: vec![VisionImage {
                    media_type: "image/jpeg".to_string(),
                    base64_data: "/9j/4AAQ".to_string(),
                }],
                max_tokens: 512,
                temperature: None,
                session_id: None,
            })
            .await
            .expect("OpenAI completion should succeed");

        let received = server.received_requests().await.expect("requests recorded");
        assert_eq!(received.len(), 1);
        let req_body: Value = serde_json::from_slice(&received[0].body).unwrap();
        assert!(req_body.get("tools").is_none());
        assert_eq!(
            req_body
                .pointer("/messages/1/content/1/image_url/url")
                .and_then(|v| v.as_str()),
            Some("data:image/jpeg;base64,/9j/4AAQ")
        );

        assert_eq!(resp.provider, "openai");
        assert_eq!(resp.text, "OK OpenAI");
        assert_eq!(resp.input_tokens, 2000);
        assert_eq!(resp.cached_tokens, 3000);
        assert_eq!(resp.output_tokens, 1000);
        assert!(resp.cost_usd > 0.0);
    }

    #[test]
    fn estimate_cost_ordering_across_models() {
        let opus = LlmClient::estimate_cost_usd("claude-opus-4-6", 1_000_000, 0, 1_000_000);
        let sonnet = LlmClient::estimate_cost_usd("claude-sonnet-4-6", 1_000_000, 0, 1_000_000);
        let haiku = LlmClient::estimate_cost_usd("claude-haiku-4-5", 1_000_000, 0, 1_000_000);
        assert!(opus > sonnet);
        assert!(sonnet > haiku);
        assert!(haiku > 0.0);
    }
}
