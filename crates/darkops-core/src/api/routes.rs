use std::collections::HashMap;
use std::path::Path;
use std::str::FromStr;
use std::sync::Arc;

use axum::extract::{Path as AxumPath, Query, State};
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};
use tower_http::cors::CorsLayer;
use tower_http::services::ServeDir;
use tower_http::trace::TraceLayer;

use crate::api::sse;
use crate::engine::PipelineRunner;
use crate::error::{AppError, Result};
use crate::models::{
    AddPitfallRequest, AddPitfallResponse, ApproveStageRequest, ChannelOverview, CreateJobRequest,
    JobDetailResponse, JobRow, RetryStageRequest, StageId,
};

#[derive(Debug, Deserialize)]
pub struct ListJobsQuery {
    pub channel: Option<String>,
}

/// Builds the Axum router with REST endpoints, SSE stream, CORS, tracing, and optional static UI.
pub fn build_router(runner: Arc<PipelineRunner>) -> Router {
    let mut router = Router::new()
        .route("/api/health", get(health))
        .route("/api/channels", get(list_channels))
        .route("/api/channels/:slug/pitfalls", post(add_pitfall))
        .route("/api/jobs", get(list_jobs).post(create_job))
        .route("/api/jobs/:id", get(get_job_detail))
        .route("/api/jobs/:id/run", post(run_job))
        .route("/api/jobs/:id/stages/:stage/approve", post(approve_stage))
        .route("/api/jobs/:id/stages/:stage/retry", post(retry_stage))
        .route("/api/events", get(sse::events_handler))
        .with_state(runner);

    if Path::new("web/dist").exists() {
        router = router.fallback_service(ServeDir::new("web/dist"));
    }

    router
        .layer(CorsLayer::permissive())
        .layer(TraceLayer::new_for_http())
}

async fn health() -> Json<Value> {
    Json(json!({
        "status": "ok",
        "service": "darkops",
    }))
}

async fn list_channels(
    State(runner): State<Arc<PipelineRunner>>,
) -> Result<Json<Vec<ChannelOverview>>> {
    let synced_configs = runner.sync_channels().await?;
    let config_map: HashMap<String, _> = synced_configs
        .into_iter()
        .map(|cfg| (cfg.slug.clone(), cfg))
        .collect();

    let rows = runner.db().list_channels().await?;

    let monid_wallet_usd = if runner.clients().monid.is_configured() {
        match runner.clients().monid.get_wallet().await {
            Ok(wallet) => Some(wallet.balance_usd),
            Err(err) => {
                tracing::warn!(error = %err, "Falha ao consultar saldo da carteira Monid");
                None
            }
        }
    } else {
        None
    };

    let mut overviews = Vec::with_capacity(rows.len());
    for row in rows {
        let daily_spent_usd = runner.db().get_channel_daily_cost(&row.slug).await?;
        let cfg = config_map.get(&row.slug);

        overviews.push(ChannelOverview {
            slug: row.slug,
            name: row.name,
            config_path: row.config_path,
            daily_budget_usd: row.daily_budget_usd,
            daily_spent_usd,
            active: row.active != 0,
            visual_engine: cfg.map(|c| c.visual.engine.clone()),
            max_job_cost_usd: cfg.map(|c| c.max_job_cost_usd),
            monid_wallet_usd,
        });
    }

    Ok(Json(overviews))
}

async fn list_jobs(
    State(runner): State<Arc<PipelineRunner>>,
    Query(query): Query<ListJobsQuery>,
) -> Result<Json<Vec<JobRow>>> {
    let channel = query
        .channel
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let jobs = runner.db().list_jobs(channel).await?;
    Ok(Json(jobs))
}

async fn create_job(
    State(runner): State<Arc<PipelineRunner>>,
    Json(req): Json<CreateJobRequest>,
) -> Result<(StatusCode, Json<JobRow>)> {
    let should_auto_run = req.auto_run.unwrap_or(true);
    let job = runner.create_job(req).await?;

    if should_auto_run {
        let runner_bg = Arc::clone(&runner);
        let job_id = job.id.clone();
        tokio::spawn(async move {
            if let Err(err) = runner_bg.run_job(&job_id).await {
                tracing::error!(
                    job_id = %job_id,
                    error = %err,
                    "Execução em background do job falhou"
                );
            }
        });
    }

    Ok((StatusCode::CREATED, Json(job)))
}

async fn get_job_detail(
    State(runner): State<Arc<PipelineRunner>>,
    AxumPath(id): AxumPath<String>,
) -> Result<Json<JobDetailResponse>> {
    let detail = runner.get_job_detail(&id).await?;
    Ok(Json(detail))
}

async fn run_job(
    State(runner): State<Arc<PipelineRunner>>,
    AxumPath(id): AxumPath<String>,
) -> Result<(StatusCode, Json<Value>)> {
    let _job = runner.db().get_job(&id).await?;

    let runner_bg = Arc::clone(&runner);
    let job_id = id.clone();
    tokio::spawn(async move {
        if let Err(err) = runner_bg.run_job(&job_id).await {
            tracing::error!(
                job_id = %job_id,
                error = %err,
                "Execução em background do job falhou"
            );
        }
    });

    Ok((
        StatusCode::ACCEPTED,
        Json(json!({
            "status": "started",
            "job_id": id,
        })),
    ))
}

async fn approve_stage(
    State(runner): State<Arc<PipelineRunner>>,
    AxumPath((id, stage)): AxumPath<(String, String)>,
    Json(mut req): Json<ApproveStageRequest>,
) -> Result<Json<JobRow>> {
    let stage_id = StageId::from_str(&stage)?;
    let should_continue = req.auto_continue.unwrap_or(true) && !req.discard.unwrap_or(false);
    req.auto_continue = Some(false);

    let updated = runner.approve_stage(&id, stage_id, req).await?;

    if should_continue && updated.status != "discarded" {
        let runner_bg = Arc::clone(&runner);
        let job_id = id.clone();
        tokio::spawn(async move {
            if let Err(err) = runner_bg.run_job(&job_id).await {
                tracing::error!(
                    job_id = %job_id,
                    error = %err,
                    "Continuação em background após aprovação falhou"
                );
            }
        });
    }

    Ok(Json(updated))
}

async fn retry_stage(
    State(runner): State<Arc<PipelineRunner>>,
    AxumPath((id, stage)): AxumPath<(String, String)>,
    Json(mut req): Json<RetryStageRequest>,
) -> Result<Json<JobRow>> {
    let stage_id = StageId::from_str(&stage)?;
    let should_run = req.auto_run.unwrap_or(true);
    req.auto_run = Some(false);

    let updated = runner.retry_stage(&id, stage_id, req).await?;

    if should_run {
        let runner_bg = Arc::clone(&runner);
        let job_id = id.clone();
        tokio::spawn(async move {
            if let Err(err) = runner_bg.run_job(&job_id).await {
                tracing::error!(
                    job_id = %job_id,
                    error = %err,
                    "Reexecução em background após retry falhou"
                );
            }
        });
    }

    Ok(Json(updated))
}

async fn add_pitfall(
    State(runner): State<Arc<PipelineRunner>>,
    AxumPath(slug): AxumPath<String>,
    Json(req): Json<AddPitfallRequest>,
) -> Result<Json<AddPitfallResponse>> {
    if req.feedback.trim().is_empty() {
        return Err(AppError::BadRequest(
            "Campo 'feedback' não pode ser vazio".into(),
        ));
    }

    let response = runner.consolidate_pitfall(&slug, &req.feedback).await?;
    Ok(Json(response))
}
