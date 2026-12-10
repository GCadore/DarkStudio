use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::time::Duration;

use crate::error::{AppError, Result};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct YoutubeUploadPayload {
    pub job_id: String,
    pub channel_slug: String,
    pub title: String,
    pub description: String,
    pub video_path: String,
    pub thumbnail_path: Option<String>,
    pub license: String,
}

#[derive(Debug, Clone)]
pub struct OraculoClient {
    http: reqwest::Client,
    base_url: String,
    api_key: Option<String>,
}

impl OraculoClient {
    pub fn new(base_url: String, api_key: Option<String>) -> Self {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(60))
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

    pub async fn fetch_market_data(&self, channel_slug: &str) -> Result<Value> {
        let url = format!("{}/api/market/{}", self.base_url, channel_slug.trim());
        let mut req_builder = self.http.get(&url);
        if let Some(key) = &self.api_key {
            req_builder = req_builder.bearer_auth(key);
        }

        let resp = req_builder.send().await?;
        let status = resp.status();
        if !status.is_success() {
            let err_body = resp.text().await.unwrap_or_default();
            return Err(AppError::ExternalApi {
                provider: "oraculo".to_string(),
                message: format!("HTTP {}: {}", status.as_u16(), err_body),
            });
        }

        Ok(resp.json().await?)
    }

    pub async fn enqueue_youtube_upload(&self, payload: &YoutubeUploadPayload) -> Result<Value> {
        let url = format!("{}/api/uploads/youtube", self.base_url);
        let mut req_builder = self.http.post(&url).json(payload);
        if let Some(key) = &self.api_key {
            req_builder = req_builder.bearer_auth(key);
        }

        let resp = req_builder.send().await?;
        let status = resp.status();
        if !status.is_success() {
            let err_body = resp.text().await.unwrap_or_default();
            return Err(AppError::ExternalApi {
                provider: "oraculo".to_string(),
                message: format!("HTTP {}: {}", status.as_u16(), err_body),
            });
        }

        Ok(resp.json().await?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use wiremock::matchers::{body_json, header, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    #[tokio::test]
    async fn oraculo_market_data_and_youtube_upload_queue() {
        let server = MockServer::start().await;

        Mock::given(method("GET"))
            .and(path("/api/market/scp-arquivos"))
            .and(header("authorization", "Bearer oraculo-key"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "channel": "scp-arquivos",
                "trends": ["SCP-096", "SCP-3008"]
            })))
            .mount(&server)
            .await;

        let upload = YoutubeUploadPayload {
            job_id: "job_001".to_string(),
            channel_slug: "scp-arquivos".to_string(),
            title: "O Incidente SCP-096".to_string(),
            description: "Baseado na SCP Wiki (CC BY-SA 3.0)".to_string(),
            video_path: "/exports/scp-096.mp4".to_string(),
            thumbnail_path: Some("/exports/scp-096.png".to_string()),
            license: "CC BY-SA 3.0".to_string(),
        };

        Mock::given(method("POST"))
            .and(path("/api/uploads/youtube"))
            .and(header("authorization", "Bearer oraculo-key"))
            .and(body_json(&upload))
            .respond_with(ResponseTemplate::new(202).set_body_json(json!({
                "queued": true,
                "queue_id": "yt_99"
            })))
            .mount(&server)
            .await;

        let client = OraculoClient::new(server.uri(), Some("oraculo-key".to_string()));
        assert!(client.is_configured());

        let market = client
            .fetch_market_data("scp-arquivos")
            .await
            .expect("fetch_market_data should succeed");
        assert_eq!(market["trends"][0], "SCP-096");

        let queued = client
            .enqueue_youtube_upload(&upload)
            .await
            .expect("enqueue_youtube_upload should succeed");
        assert_eq!(queued["queued"], true);
        assert_eq!(queued["queue_id"], "yt_99");
    }
}
