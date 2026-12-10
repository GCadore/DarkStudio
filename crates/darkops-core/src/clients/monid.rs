use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::time::Duration;

use crate::error::{AppError, Result};

const DEFAULT_MAX_POLLS: usize = 60;
const DEFAULT_POLL_DELAY_MS: u64 = 250;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MonidWallet {
    pub balance_usd: f64,
    pub currency: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MonidRunResult {
    pub run_id: String,
    pub status: String,
    pub output: Value,
    pub cost_usd: f64,
}

#[derive(Debug, Clone)]
pub struct MonidClient {
    http: reqwest::Client,
    base_url: String,
    api_key: Option<String>,
    max_polls: usize,
    poll_delay: Duration,
}

impl MonidClient {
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
            max_polls: DEFAULT_MAX_POLLS,
            poll_delay: Duration::from_millis(DEFAULT_POLL_DELAY_MS),
        }
    }

    pub fn is_configured(&self) -> bool {
        self.api_key.is_some()
    }

    pub async fn get_wallet(&self) -> Result<MonidWallet> {
        let api_key = self.api_key.as_deref().ok_or_else(|| {
            AppError::Config("MONID_API_KEY não configurada".to_string())
        })?;

        let url = format!("{}/v1/wallet", self.base_url);
        let resp = self.http.get(&url).bearer_auth(api_key).send().await?;

        let status = resp.status();
        if !status.is_success() {
            let err_body = resp.text().await.unwrap_or_default();
            return Err(AppError::ExternalApi {
                provider: "monid".to_string(),
                message: format!("HTTP {}: {}", status.as_u16(), err_body),
            });
        }

        let body: Value = resp.json().await?;
        let data = body.get("data").unwrap_or(&body);

        let balance_usd = data
            .get("balance_usd")
            .or_else(|| data.get("balance"))
            .and_then(|v| v.as_f64())
            .ok_or_else(|| AppError::ExternalApi {
                provider: "monid".to_string(),
                message: "Campo balance_usd ausente na resposta de wallet".to_string(),
            })?;

        let currency = data
            .get("currency")
            .and_then(|v| v.as_str())
            .unwrap_or("USD")
            .to_string();

        Ok(MonidWallet {
            balance_usd,
            currency,
        })
    }

    pub async fn run_endpoint(&self, endpoint: &str, input: Value) -> Result<MonidRunResult> {
        let api_key = self.api_key.as_deref().ok_or_else(|| {
            AppError::Config("MONID_API_KEY não configurada".to_string())
        })?;

        let start_url = format!("{}/v1/runs", self.base_url);
        let start_resp = self
            .http
            .post(&start_url)
            .bearer_auth(api_key)
            .json(&json!({
                "endpoint": endpoint,
                "input": input,
            }))
            .send()
            .await?;

        let start_status = start_resp.status();
        if !start_status.is_success() {
            let err_body = start_resp.text().await.unwrap_or_default();
            return Err(AppError::ExternalApi {
                provider: "monid".to_string(),
                message: format!("HTTP {}: {}", start_status.as_u16(), err_body),
            });
        }

        let start_body: Value = start_resp.json().await?;
        let mut current = parse_run_payload(&start_body, None)?;

        if is_terminal_success(&current.status) {
            return Ok(current);
        }
        if is_terminal_failure(&current.status) {
            return Err(AppError::ExternalApi {
                provider: "monid".to_string(),
                message: format!(
                    "Run '{}' falhou imediatamente com status '{}'",
                    current.run_id, current.status
                ),
            });
        }

        let run_id = current.run_id.clone();
        let poll_url = format!("{}/v1/runs/{}", self.base_url, run_id);

        for _ in 0..self.max_polls {
            tokio::time::sleep(self.poll_delay).await;

            let poll_resp = self.http.get(&poll_url).bearer_auth(api_key).send().await?;
            let poll_status = poll_resp.status();
            if !poll_status.is_success() {
                let err_body = poll_resp.text().await.unwrap_or_default();
                return Err(AppError::ExternalApi {
                    provider: "monid".to_string(),
                    message: format!("HTTP {}: {}", poll_status.as_u16(), err_body),
                });
            }

            let poll_body: Value = poll_resp.json().await?;
            current = parse_run_payload(&poll_body, Some(&run_id))?;

            if is_terminal_success(&current.status) {
                return Ok(current);
            }
            if is_terminal_failure(&current.status) {
                let err_detail = poll_body
                    .get("error")
                    .and_then(|v| v.as_str())
                    .unwrap_or("sem detalhes");
                return Err(AppError::ExternalApi {
                    provider: "monid".to_string(),
                    message: format!(
                        "Run '{}' falhou ({}): {}",
                        current.run_id, current.status, err_detail
                    ),
                });
            }
        }

        Err(AppError::ExternalApi {
            provider: "monid".to_string(),
            message: format!(
                "Timeout aguardando run '{}' após {} polls (último status: '{}')",
                run_id, self.max_polls, current.status
            ),
        })
    }
}

fn parse_run_payload(body: &Value, fallback_run_id: Option<&str>) -> Result<MonidRunResult> {
    let data = body.get("data").unwrap_or(body);
    let run_id = data
        .get("run_id")
        .or_else(|| data.get("id"))
        .and_then(|v| v.as_str())
        .or(fallback_run_id)
        .ok_or_else(|| AppError::ExternalApi {
            provider: "monid".to_string(),
            message: "Campo run_id ausente na resposta do Monid".to_string(),
        })?
        .to_string();

    let status = data
        .get("status")
        .and_then(|v| v.as_str())
        .unwrap_or("pending")
        .to_lowercase();

    let output = data
        .get("output")
        .or_else(|| data.get("result"))
        .cloned()
        .unwrap_or(Value::Null);

    let cost_usd = data
        .get("cost_usd")
        .or_else(|| data.get("cost"))
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0);

    Ok(MonidRunResult {
        run_id,
        status,
        output,
        cost_usd,
    })
}

fn is_terminal_success(status: &str) -> bool {
    matches!(status, "completed" | "succeeded")
}

fn is_terminal_failure(status: &str) -> bool {
    matches!(status, "failed" | "error" | "cancelled" | "canceled")
}

#[cfg(test)]
mod tests {
    use super::*;
    use wiremock::matchers::{body_json, header, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    #[tokio::test]
    async fn monid_wallet_and_polling_run_endpoint() {
        let server = MockServer::start().await;

        Mock::given(method("GET"))
            .and(path("/v1/wallet"))
            .and(header("authorization", "Bearer monid-key"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "balance_usd": 14.75,
                "currency": "USD"
            })))
            .mount(&server)
            .await;

        Mock::given(method("POST"))
            .and(path("/v1/runs"))
            .and(header("authorization", "Bearer monid-key"))
            .and(body_json(json!({
                "endpoint": "youtube/trending",
                "input": { "query": "SCP lore" }
            })))
            .respond_with(ResponseTemplate::new(202).set_body_json(json!({
                "run_id": "run_abc123",
                "status": "running"
            })))
            .mount(&server)
            .await;

        Mock::given(method("GET"))
            .and(path("/v1/runs/run_abc123"))
            .and(header("authorization", "Bearer monid-key"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "run_id": "run_abc123",
                "status": "completed",
                "output": { "items": ["SCP-096", "SCP-173"] },
                "cost_usd": 0.04
            })))
            .mount(&server)
            .await;

        let mut client = MonidClient::new(server.uri(), Some("monid-key".to_string()));
        client.poll_delay = Duration::from_millis(10);
        assert!(client.is_configured());

        let wallet = client.get_wallet().await.expect("wallet should succeed");
        assert!((wallet.balance_usd - 14.75).abs() < 1e-9);
        assert_eq!(wallet.currency, "USD");

        let run = client
            .run_endpoint("youtube/trending", json!({ "query": "SCP lore" }))
            .await
            .expect("run_endpoint should complete");
        assert_eq!(run.run_id, "run_abc123");
        assert_eq!(run.status, "completed");
        assert!((run.cost_usd - 0.04).abs() < 1e-9);
        assert_eq!(run.output["items"][0], "SCP-096");
    }
}
