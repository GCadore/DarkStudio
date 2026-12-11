use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use axum::extract::{Path as AxumPath, Query, State};
use axum::http::StatusCode;
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};
use tower_http::cors::CorsLayer;
use tower_http::services::ServeDir;
use tower_http::trace::TraceLayer;

use crate::api::sse;
use crate::config::{AgentDefinition, CreateChannelInput, SkillDefinition, SkillScope};
use crate::engine::{FileBus, PipelineRunner};
use crate::error::{AppError, Result};
use crate::models::{
    AddPitfallRequest, AddPitfallResponse, ApproveStageRequest, ChannelOverview, CreateJobRequest,
    CycleContextCleanupReport, JobDetailResponse, JobRow, RetryStageRequest,
};

#[derive(Debug, Deserialize)]
pub struct ListJobsQuery {
    pub channel: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct ListSkillsQuery {
    pub channel: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct SaveSkillApiRequest {
    pub scope: String,
    pub channel_slug: Option<String>,
    pub slug: String,
    pub name: String,
    #[serde(default)]
    pub category: String,
    #[serde(default)]
    pub description: String,
    pub body: String,
}

#[derive(Debug, Deserialize)]
pub struct DeleteSkillQuery {
    pub id: Option<String>,
    pub path: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct UpdateBusFileRequest {
    pub content: String,
}

/// Builds the Axum router with REST endpoints, SSE stream, CORS, tracing, and optional static UI.
pub fn build_router(runner: Arc<PipelineRunner>) -> Router {
    let mut router = Router::new()
        .route("/api/health", get(health))
        .route("/api/channels", get(list_channels).post(create_channel))
        .route("/api/channels/:slug", delete(delete_channel))
        .route("/api/channels/:slug/pitfalls", post(add_pitfall))
        .route(
            "/api/channels/:slug/agents",
            get(list_channel_agents).put(save_channel_agents),
        )
        .route(
            "/api/skills",
            get(list_skills).post(save_skill).delete(delete_skill),
        )
        .route("/api/jobs", get(list_jobs).post(create_job))
        .route("/api/jobs/:id", get(get_job_detail))
        .route("/api/jobs/:id/run", post(run_job))
        .route("/api/jobs/:id/clear-context", post(clear_job_context))
        .route(
            "/api/jobs/:id/files/:filename",
            get(read_bus_file).put(update_bus_file),
        )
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
        "service": "darkstudio",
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
        let agent_count = cfg
            .and_then(|c| c.load_agents().ok())
            .map(|a| a.into_iter().filter(|ag| ag.enabled).count())
            .unwrap_or(0);

        overviews.push(ChannelOverview {
            slug: row.slug,
            name: row.name,
            description: cfg
                .map(|c| c.description.trim().to_string())
                .filter(|d| !d.is_empty()),
            config_path: row.config_path,
            daily_budget_usd: row.daily_budget_usd,
            daily_spent_usd,
            active: row.active != 0,
            agent_count,
            default_model: cfg.map(|c| c.effective_default_model()),
            visual_engine: cfg.map(|c| c.visual.engine.clone()),
            max_job_cost_usd: cfg.map(|c| c.max_job_cost_usd),
            monid_wallet_usd,
        });
    }

    Ok(Json(overviews))
}

async fn create_channel(
    State(runner): State<Arc<PipelineRunner>>,
    Json(req): Json<CreateChannelInput>,
) -> Result<(StatusCode, Json<Value>)> {
    let cfg = runner.create_channel(req).await?;
    Ok((StatusCode::CREATED, Json(serde_json::to_value(cfg)?)))
}

async fn delete_channel(
    State(runner): State<Arc<PipelineRunner>>,
    AxumPath(slug): AxumPath<String>,
) -> Result<StatusCode> {
    runner.delete_channel(&slug).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn list_channel_agents(
    State(runner): State<Arc<PipelineRunner>>,
    AxumPath(slug): AxumPath<String>,
) -> Result<Json<Vec<AgentDefinition>>> {
    let agents = runner.list_channel_agents(&slug)?;
    Ok(Json(agents))
}

async fn save_channel_agents(
    State(runner): State<Arc<PipelineRunner>>,
    AxumPath(slug): AxumPath<String>,
    Json(agents): Json<Vec<AgentDefinition>>,
) -> Result<Json<Vec<AgentDefinition>>> {
    let saved = runner.save_channel_agents(&slug, &agents)?;
    Ok(Json(saved))
}

async fn list_skills(
    State(runner): State<Arc<PipelineRunner>>,
    Query(q): Query<ListSkillsQuery>,
) -> Result<Json<Vec<SkillDefinition>>> {
    let ch = q.channel.as_deref().map(str::trim).filter(|s| !s.is_empty());
    let skills = runner.list_skills(ch)?;
    Ok(Json(skills))
}

async fn save_skill(
    State(runner): State<Arc<PipelineRunner>>,
    Json(req): Json<SaveSkillApiRequest>,
) -> Result<(StatusCode, Json<SkillDefinition>)> {
    let scope = match req.scope.trim().to_ascii_lowercase().as_str() {
        "global" => SkillScope::Global,
        "hermes" => SkillScope::Hermes,
        "channel" => {
            let slug = req
                .channel_slug
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    AppError::BadRequest("channel_slug obrigatório quando scope='channel'".into())
                })?;
            SkillScope::Channel(slug.to_string())
        }
        other => {
            return Err(AppError::BadRequest(format!(
                "Escopo de skill inválido: '{other}' (use global, channel ou hermes)"
            )))
        }
    };

    let def = runner.save_skill(
        &scope,
        &req.slug,
        &req.name,
        &req.category,
        &req.description,
        &req.body,
    )?;
    Ok((StatusCode::CREATED, Json(def)))
}

async fn delete_skill(
    State(runner): State<Arc<PipelineRunner>>,
    Query(q): Query<DeleteSkillQuery>,
) -> Result<StatusCode> {
    let all = runner.list_skills(None)?;
    let target = if let Some(id) = q.id.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        all.into_iter()
            .find(|s| s.id == id)
            .map(|s| s.path)
            .ok_or_else(|| AppError::NotFound(format!("Skill '{id}' não encontrada")))?
    } else if let Some(path_str) = q.path.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        let p = PathBuf::from(path_str);
        all.into_iter()
            .find(|s| s.path == p)
            .map(|s| s.path)
            .ok_or_else(|| AppError::NotFound("Skill não encontrada no catálogo".into()))?
    } else {
        return Err(AppError::BadRequest("Informe ?id=<skill_id> ou ?path=<path>".into()));
    };

    runner.delete_skill(&target)?;
    Ok(StatusCode::NO_CONTENT)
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

async fn clear_job_context(
    State(runner): State<Arc<PipelineRunner>>,
    AxumPath(id): AxumPath<String>,
) -> Result<Json<CycleContextCleanupReport>> {
    let report = runner.clear_cycle_contexts(&id, "manual_api").await?;
    Ok(Json(report))
}

async fn read_bus_file(
    State(runner): State<Arc<PipelineRunner>>,
    AxumPath((id, filename)): AxumPath<(String, String)>,
) -> Result<Json<Value>> {
    let job = runner.db().get_job(&id).await?;
    let content = FileBus::read_bus_file(&PathBuf::from(&job.work_dir), &filename)?;
    Ok(Json(json!({
        "job_id": id,
        "filename": filename,
        "content": content,
    })))
}

async fn update_bus_file(
    State(runner): State<Arc<PipelineRunner>>,
    AxumPath((id, filename)): AxumPath<(String, String)>,
    Json(req): Json<UpdateBusFileRequest>,
) -> Result<Json<Value>> {
    let path = runner.update_bus_file(&id, &filename, &req.content).await?;
    Ok(Json(json!({
        "job_id": id,
        "filename": filename,
        "path": path.to_string_lossy(),
        "updated": true,
    })))
}

async fn approve_stage(
    State(runner): State<Arc<PipelineRunner>>,
    AxumPath((id, stage)): AxumPath<(String, String)>,
    Json(mut req): Json<ApproveStageRequest>,
) -> Result<Json<JobRow>> {
    let should_continue = req.auto_continue.unwrap_or(true) && !req.discard.unwrap_or(false);
    req.auto_continue = Some(false);

    let updated = runner.approve_stage(&id, &stage, req).await?;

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
    let should_run = req.auto_run.unwrap_or(true);
    req.auto_run = Some(false);

    let updated = runner.retry_stage(&id, &stage, req).await?;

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
