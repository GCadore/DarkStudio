use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde_json::json;
use thiserror::Error;

pub type Result<T> = std::result::Result<T, AppError>;

#[derive(Debug, Error)]
pub enum AppError {
    #[error("Configuração inválida: {0}")]
    Config(String),

    #[error("Recurso não encontrado: {0}")]
    NotFound(String),

    #[error("Requisição inválida: {0}")]
    BadRequest(String),

    #[error("Conflito de estado: {0}")]
    Conflict(String),

    #[error("Orçamento excedido ({scope}): gasto ${spent:.4} >= limite ${limit:.4}")]
    BudgetExceeded {
        scope: String,
        spent: f64,
        limit: f64,
    },

    #[error("Erro no banco de dados: {0}")]
    Database(#[from] sqlx::Error),

    #[error("Erro HTTP externo ({provider}): {message}")]
    ExternalApi { provider: String, message: String },

    #[error("Erro de worker externo ({worker}): {message}")]
    Worker { worker: String, message: String },

    #[error("Erro de IO: {0}")]
    Io(#[from] std::io::Error),

    #[error("Erro de serialização JSON: {0}")]
    Json(#[from] serde_json::Error),

    #[error("Erro de serialização YAML: {0}")]
    Yaml(#[from] serde_yaml::Error),

    #[error("Erro HTTP client: {0}")]
    Http(#[from] reqwest::Error),

    #[error("Erro interno: {0}")]
    Internal(String),
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        let (status, code) = match &self {
            AppError::Config(_) => (StatusCode::INTERNAL_SERVER_ERROR, "config_error"),
            AppError::NotFound(_) => (StatusCode::NOT_FOUND, "not_found"),
            AppError::BadRequest(_) => (StatusCode::BAD_REQUEST, "bad_request"),
            AppError::Conflict(_) => (StatusCode::CONFLICT, "conflict"),
            AppError::BudgetExceeded { .. } => (StatusCode::PAYMENT_REQUIRED, "budget_exceeded"),
            AppError::Database(_) => (StatusCode::INTERNAL_SERVER_ERROR, "database_error"),
            AppError::ExternalApi { .. } => (StatusCode::BAD_GATEWAY, "external_api_error"),
            AppError::Worker { .. } => (StatusCode::INTERNAL_SERVER_ERROR, "worker_error"),
            AppError::Io(_) => (StatusCode::INTERNAL_SERVER_ERROR, "io_error"),
            AppError::Json(_) | AppError::Yaml(_) => {
                (StatusCode::UNPROCESSABLE_ENTITY, "serialization_error")
            }
            AppError::Http(_) => (StatusCode::BAD_GATEWAY, "http_error"),
            AppError::Internal(_) => (StatusCode::INTERNAL_SERVER_ERROR, "internal_error"),
        };

        let body = json!({
            "error": {
                "code": code,
                "message": self.to_string(),
            }
        });
        (status, axum::Json(body)).into_response()
    }
}
