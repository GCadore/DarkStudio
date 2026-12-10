use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use serde_json::{json, Value};
use std::time::Duration;

use crate::error::{AppError, Result};

const DEFAULT_MODEL_ID: &str = "eleven_multilingual_v2";
const ESTIMATED_COST_PER_CHAR_USD: f64 = 0.00022;

#[derive(Debug, Clone)]
pub struct TtsResult {
    pub audio_bytes: Vec<u8>,
    pub alignment: Value,
    pub characters: usize,
    pub estimated_cost_usd: f64,
}

#[derive(Debug, Clone)]
pub struct ElevenLabsClient {
    http: reqwest::Client,
    base_url: String,
    api_key: Option<String>,
}

impl ElevenLabsClient {
    pub fn new(base_url: String, api_key: Option<String>) -> Self {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(120))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());

        Self {
            http,
            base_url: base_url.trim().trim_end_matches('/').to_string(),
            api_key: api_key
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty()),
        }
    }

    pub fn is_configured(&self) -> bool {
        self.api_key.is_some()
    }

    pub async fn synthesize_with_timestamps(
        &self,
        voice_id: &str,
        text: &str,
        model_id: Option<&str>,
    ) -> Result<TtsResult> {
        let api_key = self.api_key.as_deref().ok_or_else(|| {
            AppError::Config("ELEVENLABS_API_KEY não configurada".to_string())
        })?;

        if voice_id.trim().is_empty() {
            return Err(AppError::BadRequest(
                "voice_id do ElevenLabs não pode ser vazio".to_string(),
            ));
        }
        if text.trim().is_empty() {
            return Err(AppError::BadRequest(
                "Texto para síntese ElevenLabs não pode ser vazio".to_string(),
            ));
        }

        let url = format!(
            "{}/v1/text-to-speech/{}/with-timestamps",
            self.base_url,
            voice_id.trim()
        );
        let body = json!({
            "text": text,
            "model_id": model_id.unwrap_or(DEFAULT_MODEL_ID),
        });

        let resp = self
            .http
            .post(&url)
            .header("xi-api-key", api_key)
            .json(&body)
            .send()
            .await?;

        let status = resp.status();
        if !status.is_success() {
            let err_body = resp.text().await.unwrap_or_default();
            return Err(AppError::ExternalApi {
                provider: "elevenlabs".to_string(),
                message: format!("HTTP {}: {}", status.as_u16(), err_body),
            });
        }

        let payload: Value = resp.json().await?;
        let audio_b64 = payload
            .get("audio_base64")
            .and_then(|v| v.as_str())
            .ok_or_else(|| AppError::ExternalApi {
                provider: "elevenlabs".to_string(),
                message: "Campo audio_base64 ausente na resposta do ElevenLabs".to_string(),
            })?;

        let audio_bytes = STANDARD.decode(audio_b64).map_err(|e| AppError::ExternalApi {
            provider: "elevenlabs".to_string(),
            message: format!("Falha ao decodificar audio_base64: {e}"),
        })?;

        let alignment = payload
            .get("alignment")
            .or_else(|| payload.get("normalized_alignment"))
            .cloned()
            .unwrap_or_else(|| json!({}));

        let characters = text.chars().count();
        let estimated_cost_usd = characters as f64 * ESTIMATED_COST_PER_CHAR_USD;

        Ok(TtsResult {
            audio_bytes,
            alignment,
            characters,
            estimated_cost_usd,
        })
    }

    pub async fn synthesize_preview(
        &self,
        voice_id: &str,
        blocks: &[String],
        preview_blocks: usize,
    ) -> Result<TtsResult> {
        let preview_text = blocks
            .iter()
            .take(preview_blocks.max(1))
            .map(|b| b.trim())
            .filter(|b| !b.is_empty())
            .collect::<Vec<_>>()
            .join("\n\n");

        if preview_text.is_empty() {
            return Err(AppError::BadRequest(
                "Nenhum bloco de texto válido fornecido para preview de voz".to_string(),
            ));
        }

        self.synthesize_with_timestamps(voice_id, &preview_text, None)
            .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wiremock::matchers::{header, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    #[tokio::test]
    async fn elevenlabs_synthesize_preview_limits_blocks_and_decodes_audio() {
        let server = MockServer::start().await;
        let fake_audio = b"ID3-fake-mp3-bytes";
        let audio_b64 = STANDARD.encode(fake_audio);

        Mock::given(method("POST"))
            .and(path("/v1/text-to-speech/voice_42/with-timestamps"))
            .and(header("xi-api-key", "xi-test-key"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "audio_base64": audio_b64,
                "alignment": {
                    "characters": ["P", "r"],
                    "character_start_times_seconds": [0.0, 0.05],
                    "character_end_times_seconds": [0.05, 0.1]
                }
            })))
            .mount(&server)
            .await;

        let client = ElevenLabsClient::new(server.uri(), Some("xi-test-key".to_string()));
        assert!(client.is_configured());

        let blocks = vec![
            "Primeiro bloco.".to_string(),
            "Segundo bloco não deve ser sintetizado no preview.".to_string(),
        ];

        let res = client
            .synthesize_preview("voice_42", &blocks, 1)
            .await
            .expect("preview should succeed");

        let received = server.received_requests().await.expect("requests recorded");
        assert_eq!(received.len(), 1);
        let req_body: Value = serde_json::from_slice(&received[0].body).unwrap();
        assert_eq!(
            req_body.get("text").and_then(|v| v.as_str()),
            Some("Primeiro bloco.")
        );

        assert_eq!(res.audio_bytes, fake_audio);
        assert_eq!(res.characters, "Primeiro bloco.".chars().count());
        assert!((res.estimated_cost_usd - (res.characters as f64 * 0.00022)).abs() < 1e-9);
        assert!(res.alignment.get("characters").is_some());
    }
}
