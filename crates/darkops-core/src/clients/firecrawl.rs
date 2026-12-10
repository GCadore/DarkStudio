use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::time::Duration;

use crate::error::{AppError, Result};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScrapeResult {
    pub url: String,
    pub markdown: String,
    pub title: Option<String>,
    pub metadata: Value,
}

#[derive(Debug, Clone)]
pub struct FirecrawlClient {
    http: reqwest::Client,
    default_url: String,
    api_key: Option<String>,
}

impl FirecrawlClient {
    pub fn new(default_url: String, api_key: Option<String>) -> Self {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(90))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());

        Self {
            http,
            default_url: default_url.trim().to_string(),
            api_key: api_key
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty()),
        }
    }

    pub async fn scrape(
        &self,
        endpoint_override: Option<&str>,
        url: &str,
        max_age_ms: u64,
    ) -> Result<ScrapeResult> {
        let endpoint = endpoint_override
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(self.default_url.as_str());

        if endpoint.is_empty() {
            return Err(AppError::Config(
                "Endpoint Firecrawl não configurado".to_string(),
            ));
        }

        let payload = json!({
            "url": url,
            "formats": ["markdown"],
            "maxAge": max_age_ms,
        });

        let mut req_builder = self.http.post(endpoint).json(&payload);
        if let Some(key) = &self.api_key {
            req_builder = req_builder.bearer_auth(key);
        }

        let resp = req_builder.send().await?;
        let status = resp.status();
        if !status.is_success() {
            let err_body = resp.text().await.unwrap_or_default();
            return Err(AppError::ExternalApi {
                provider: "firecrawl".to_string(),
                message: format!("HTTP {}: {}", status.as_u16(), err_body),
            });
        }

        let body: Value = resp.json().await?;
        if body.get("success").and_then(|v| v.as_bool()) == Some(false) {
            let msg = body
                .get("error")
                .and_then(|v| v.as_str())
                .unwrap_or("Firecrawl retornou success=false");
            return Err(AppError::ExternalApi {
                provider: "firecrawl".to_string(),
                message: msg.to_string(),
            });
        }

        let data = body.get("data").unwrap_or(&body);
        let markdown = data
            .get("markdown")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string();
        let metadata = data
            .get("metadata")
            .cloned()
            .unwrap_or_else(|| json!({}));
        let title = metadata
            .get("title")
            .and_then(|v| v.as_str())
            .or_else(|| data.get("title").and_then(|v| v.as_str()))
            .map(|s| s.to_string());

        Ok(ScrapeResult {
            url: url.to_string(),
            markdown,
            title,
            metadata,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wiremock::matchers::{body_json, header, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    #[tokio::test]
    async fn firecrawl_scrape_parses_markdown_and_metadata() {
        let server = MockServer::start().await;

        Mock::given(method("POST"))
            .and(path("/v2/scrape"))
            .and(header("authorization", "Bearer fc-secret"))
            .and(body_json(json!({
                "url": "https://scp-wiki.wikidot.com/scp-173",
                "formats": ["markdown"],
                "maxAge": 604800000_u64
            })))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "success": true,
                "data": {
                    "markdown": "# SCP-173\nConteúdo do arquivo.",
                    "metadata": {
                        "title": "SCP-173 - The Sculpture",
                        "sourceURL": "https://scp-wiki.wikidot.com/scp-173"
                    }
                }
            })))
            .mount(&server)
            .await;

        let client = FirecrawlClient::new(
            format!("{}/v2/scrape", server.uri()),
            Some("fc-secret".to_string()),
        );

        let res = client
            .scrape(None, "https://scp-wiki.wikidot.com/scp-173", 604_800_000)
            .await
            .expect("Firecrawl scrape should succeed");

        assert_eq!(res.url, "https://scp-wiki.wikidot.com/scp-173");
        assert!(res.markdown.contains("SCP-173"));
        assert_eq!(res.title.as_deref(), Some("SCP-173 - The Sculpture"));
        assert_eq!(
            res.metadata.get("sourceURL").and_then(|v| v.as_str()),
            Some("https://scp-wiki.wikidot.com/scp-173")
        );
    }
}
