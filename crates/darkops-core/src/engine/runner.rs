use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::sync::Arc;
use std::time::Duration;

use chrono::Utc;
use serde_json::{json, Value};
use tokio::sync::broadcast;
use tokio::task::JoinSet;
use tracing::{debug, info, warn};
use uuid::Uuid;

use crate::clients::{Clients, LlmRequest, LlmResponse, VisionImage, YoutubeUploadPayload};
use crate::config::ChannelConfig;
use crate::db::Database;
use crate::engine::dag;
use crate::engine::prompt_compiler::{compile_stage_prompt, count_script_metrics, CompiledPrompt};
use crate::error::{AppError, Result};
use crate::models::{
    AddPitfallResponse, ApproveStageRequest, ArtifactSummary, CreateJobRequest, JobDetailResponse,
    JobRow, JobStatus, NewUsageEntry, PipelineEvent, RetryStageRequest, RuntimeConfig, StageId,
    StageStatus,
};
use crate::workers::{
    concat_audio_files, mux_video_and_audio, normalize_loudnorm_two_pass, prepare_image_for_vision,
    run_python_worker, WorkerOutput,
};

/// Hard cap on automatic retries per stage attempt (initial run + up to 2 retries).
pub const MAX_STAGE_RETRIES: u32 = 2;

const RETRY_BACKOFF_MS: [u64; 2] = [500, 1500];
const ARTIFACT_PREVIEW_MAX_CHARS: usize = 2000;

struct RunnerInner {
    db: Database,
    runtime: RuntimeConfig,
    clients: Clients,
    event_tx: broadcast::Sender<PipelineEvent>,
}

/// Deterministic DAG orchestrator for DarkOps multi-channel pipelines.
#[derive(Clone)]
pub struct PipelineRunner {
    inner: Arc<RunnerInner>,
    dry_run: bool,
}

impl PipelineRunner {
    pub fn new(
        db: Database,
        runtime: RuntimeConfig,
        clients: Clients,
        event_tx: broadcast::Sender<PipelineEvent>,
    ) -> Self {
        let dry_run = std::env::var("DARKOPS_DRY_RUN")
            .map(|v| {
                let normalized = v.trim().to_ascii_lowercase();
                normalized == "1" || normalized == "true" || normalized == "yes"
            })
            .unwrap_or(false);

        Self {
            inner: Arc::new(RunnerInner {
                db,
                runtime,
                clients,
                event_tx,
            }),
            dry_run,
        }
    }

    pub fn with_dry_run(mut self, dry_run: bool) -> Self {
        self.dry_run = dry_run;
        self
    }

    pub fn db(&self) -> &Database {
        &self.inner.db
    }

    pub fn runtime(&self) -> &RuntimeConfig {
        &self.inner.runtime
    }

    pub fn clients(&self) -> &Clients {
        &self.inner.clients
    }

    pub fn subscribe_events(&self) -> broadcast::Receiver<PipelineEvent> {
        self.inner.event_tx.subscribe()
    }

    fn emit(&self, event: PipelineEvent) {
        let _ = self.inner.event_tx.send(event);
    }

    pub async fn sync_channels(&self) -> Result<Vec<ChannelConfig>> {
        let configs = ChannelConfig::discover_all(&self.inner.runtime.channels_dir)?;
        for cfg in &configs {
            let manifest_path = cfg.base_dir.join("channel.yaml");
            self.db()
                .sync_channel(cfg, &manifest_path.to_string_lossy())
                .await?;
        }
        Ok(configs)
    }

    pub fn load_channel(&self, slug: &str) -> Result<ChannelConfig> {
        ChannelConfig::load_from_dir(&self.inner.runtime.channels_dir, slug)
    }

    pub async fn create_job(&self, req: CreateJobRequest) -> Result<JobRow> {
        let channel = self.load_channel(&req.channel_slug)?;
        let manifest_path = channel.base_dir.join("channel.yaml");
        self.db()
            .sync_channel(&channel, &manifest_path.to_string_lossy())
            .await?;

        let date_part = Utc::now().format("%Y%m%d");
        let uuid_hex = Uuid::new_v4().simple().to_string();
        let short_uuid = &uuid_hex[..8];
        let job_id = format!("{}_{}_{}", channel.slug, date_part, short_uuid);

        let work_dir = self
            .inner
            .runtime
            .jobs_dir
            .join(&channel.slug)
            .join(&job_id);
        std::fs::create_dir_all(&work_dir)?;

        let topic = req
            .topic
            .as_deref()
            .map(str::trim)
            .unwrap_or("")
            .to_string();
        let source_url = req
            .source_url
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string);

        let job = self
            .db()
            .create_job(
                &job_id,
                &channel.slug,
                &topic,
                source_url.as_deref(),
                &work_dir.to_string_lossy(),
            )
            .await?;

        if !topic.is_empty() {
            let ideas_path = work_dir.join(StageId::Ideation.artifact_filename());
            let direct_payload = json!({
                "mode": "direct_topic",
                "channel_slug": channel.slug,
                "chosen_topic": topic,
                "source_url": source_url,
                "created_at": Utc::now().to_rfc3339(),
            });
            write_json_pretty(&ideas_path, &direct_payload)?;
            let ideas_str = ideas_path.to_string_lossy().to_string();
            self.db()
                .mark_stage_approved(&job.id, StageId::Ideation, Some(&ideas_str))
                .await?;

            self.emit(PipelineEvent::StageCompleted {
                job_id: job.id.clone(),
                channel_slug: channel.slug.clone(),
                stage: StageId::Ideation.as_str().to_string(),
                artifact_path: Some(ideas_str),
                timestamp: Utc::now(),
            });
        }

        self.emit(PipelineEvent::JobStatusChanged {
            job_id: job.id.clone(),
            channel_slug: channel.slug,
            status: JobStatus::Queued.as_str().to_string(),
            timestamp: Utc::now(),
        });

        Ok(job)
    }

    pub async fn run_job(&self, job_id: &str) -> Result<JobRow> {
        let initial_job = self.db().get_job(job_id).await?;
        if initial_job.status == JobStatus::Discarded.as_str() {
            return Ok(initial_job);
        }

        let channel = self.load_channel(&initial_job.channel_slug)?;

        loop {
            let stage_rows = self.db().list_job_stages(job_id).await?;
            let mut status_map: HashMap<StageId, StageStatus> =
                HashMap::with_capacity(stage_rows.len());
            for row in &stage_rows {
                let stage_id = StageId::from_str(&row.stage)?;
                let stage_status = StageStatus::from_str(&row.status)?;
                status_map.insert(stage_id, stage_status);
            }

            if dag::is_pipeline_complete(&status_map) {
                self.db()
                    .update_job_status(job_id, JobStatus::Completed)
                    .await?;
                self.emit(PipelineEvent::JobStatusChanged {
                    job_id: job_id.to_string(),
                    channel_slug: channel.slug.clone(),
                    status: JobStatus::Completed.as_str().to_string(),
                    timestamp: Utc::now(),
                });
                return self.db().get_job(job_id).await;
            }

            let ready = dag::ready_stages(&status_map);
            if ready.is_empty() {
                if dag::has_waiting_approval(&status_map) {
                    self.db()
                        .update_job_status(job_id, JobStatus::WaitingApproval)
                        .await?;
                    self.emit(PipelineEvent::JobStatusChanged {
                        job_id: job_id.to_string(),
                        channel_slug: channel.slug.clone(),
                        status: JobStatus::WaitingApproval.as_str().to_string(),
                        timestamp: Utc::now(),
                    });
                } else if dag::has_failed(&status_map) {
                    self.db()
                        .update_job_status(job_id, JobStatus::Failed)
                        .await?;
                    self.emit(PipelineEvent::JobStatusChanged {
                        job_id: job_id.to_string(),
                        channel_slug: channel.slug.clone(),
                        status: JobStatus::Failed.as_str().to_string(),
                        timestamp: Utc::now(),
                    });
                }
                return self.db().get_job(job_id).await;
            }

            self.db()
                .update_job_status(job_id, JobStatus::Running)
                .await?;
            self.emit(PipelineEvent::JobStatusChanged {
                job_id: job_id.to_string(),
                channel_slug: channel.slug.clone(),
                status: JobStatus::Running.as_str().to_string(),
                timestamp: Utc::now(),
            });

            info!(
                job_id = %job_id,
                channel = %channel.slug,
                stages = ?ready,
                "Executando etapa(s) pronta(s) do DAG"
            );

            let mut join_set = JoinSet::new();
            for stage in ready {
                let runner = self.clone();
                let ch = channel.clone();
                let jid = job_id.to_string();
                join_set.spawn(async move {
                    runner.execute_stage_with_guards(&jid, &ch, stage).await
                });
            }

            while let Some(res) = join_set.join_next().await {
                match res {
                    Ok(Ok(())) => {}
                    Ok(Err(err)) => {
                        warn!(job_id = %job_id, error = %err, "Etapa encerrou com erro");
                    }
                    Err(join_err) => {
                        return Err(AppError::Internal(format!(
                            "Task paralela do DAG falhou inesperadamente: {join_err}"
                        )));
                    }
                }
            }
        }
    }

    pub async fn approve_stage(
        &self,
        job_id: &str,
        stage: StageId,
        req: ApproveStageRequest,
    ) -> Result<JobRow> {
        let job = self.db().get_job(job_id).await?;
        let work_dir = PathBuf::from(&job.work_dir);
        std::fs::create_dir_all(&work_dir)?;

        if req.discard.unwrap_or(false) {
            let reason = req
                .discard_reason
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("Descartado no checkpoint humano");
            self.db().discard_job(job_id, reason).await?;
            self.emit(PipelineEvent::JobStatusChanged {
                job_id: job_id.to_string(),
                channel_slug: job.channel_slug.clone(),
                status: JobStatus::Discarded.as_str().to_string(),
                timestamp: Utc::now(),
            });
            return self.db().get_job(job_id).await;
        }

        let approval_path = work_dir.join(format!("{}_approval.json", stage.as_str()));
        let approval_payload = json!({
            "job_id": job_id,
            "stage": stage.as_str(),
            "approved_at": Utc::now().to_rfc3339(),
            "selection": req.selection,
            "edited_content": req.edited_content,
            "chosen_topic": req.chosen_topic,
            "chosen_source_url": req.chosen_source_url,
            "note": req.note,
        });
        write_json_pretty(&approval_path, &approval_payload)?;

        if stage == StageId::ScriptAndRisk {
            if let Some(edited) = req.edited_content.as_deref() {
                let script_path = work_dir.join("03_script.md");
                std::fs::write(&script_path, edited)?;

                // Keep script metrics synchronized in 03_script_and_risk.json when edited by operator
                if let Ok(channel) = self.load_channel(&job.channel_slug) {
                    let risk_path = work_dir.join(StageId::ScriptAndRisk.artifact_filename());
                    if risk_path.exists() {
                        if let Ok(raw) = std::fs::read_to_string(&risk_path) {
                            if let Ok(mut doc) = serde_json::from_str::<Value>(&raw) {
                                let metrics = count_script_metrics(edited, channel.wpm_target);
                                if let Some(obj) = doc.as_object_mut() {
                                    obj.insert("metrics".into(), serde_json::to_value(&metrics)?);
                                    obj.insert("edited_by_operator".into(), json!(true));
                                    obj.insert(
                                        "script_preview".into(),
                                        json!(truncate_chars(edited, 600)),
                                    );
                                }
                                let _ = write_json_pretty(&risk_path, &doc);
                            }
                        }
                    }
                }
            }
        }

        if stage == StageId::Ideation {
            let chosen_topic = req
                .chosen_topic
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty());
            let chosen_url = req
                .chosen_source_url
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty());

            if chosen_topic.is_some() || chosen_url.is_some() {
                let topic_to_save = chosen_topic.unwrap_or(&job.topic);
                self.db()
                    .update_job_topic_and_source(job_id, topic_to_save, chosen_url)
                    .await?;
            }
        }

        self.db().mark_stage_approved(job_id, stage, None).await?;
        let stage_row = self.db().get_job_stage(job_id, stage).await?;
        self.emit(PipelineEvent::StageCompleted {
            job_id: job_id.to_string(),
            channel_slug: job.channel_slug,
            stage: stage.as_str().to_string(),
            artifact_path: stage_row.artifact_path,
            timestamp: Utc::now(),
        });

        if req.auto_continue.unwrap_or(true) {
            self.run_job(job_id).await
        } else {
            self.db().get_job(job_id).await
        }
    }

    pub async fn retry_stage(
        &self,
        job_id: &str,
        stage: StageId,
        req: RetryStageRequest,
    ) -> Result<JobRow> {
        let job = self.db().get_job(job_id).await?;
        let work_dir = PathBuf::from(&job.work_dir);
        std::fs::create_dir_all(&work_dir)?;

        if let Some(note) = req
            .note
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            let note_path = work_dir.join(format!("{}_retry_note.txt", stage.as_str()));
            std::fs::write(&note_path, note)?;
        }

        self.db().reset_stage_for_retry(job_id, stage).await?;
        self.db()
            .update_job_status(job_id, JobStatus::Queued)
            .await?;

        self.emit(PipelineEvent::JobStatusChanged {
            job_id: job_id.to_string(),
            channel_slug: job.channel_slug,
            status: JobStatus::Queued.as_str().to_string(),
            timestamp: Utc::now(),
        });

        if req.auto_run.unwrap_or(false) {
            self.run_job(job_id).await
        } else {
            self.db().get_job(job_id).await
        }
    }

    pub async fn consolidate_pitfall(
        &self,
        channel_slug: &str,
        feedback: &str,
    ) -> Result<AddPitfallResponse> {
        let trimmed_feedback = feedback.trim();
        if trimmed_feedback.is_empty() {
            return Err(AppError::BadRequest(
                "Feedback para consolidação de pitfall não pode ser vazio".into(),
            ));
        }

        let channel = self.load_channel(channel_slug)?;
        let existing_md = channel.load_pitfalls()?;
        let mut rules = ChannelConfig::parse_pitfall_rules(&existing_md);

        let consolidated_rule = if !self.dry_run && self.clients().llm.is_configured() {
            let existing_list = if rules.is_empty() {
                "(nenhuma regra ainda)".to_string()
            } else {
                rules
                    .iter()
                    .map(|r| format!("- {r}"))
                    .collect::<Vec<_>>()
                    .join("\n")
            };
            let req = LlmRequest {
                model: channel.models.learning.clone(),
                system_cached_prefix: "Você é um editor de regras editoriais para canais dark do YouTube. Destile o feedback humano em UMA ÚNICA regra curta, clara e acionável em português (máximo 160 caracteres, sem marcador de lista, sem aspas). Se o feedback repetir uma regra existente, refine-a sem criar duplicata.".to_string(),
                user_message: format!(
                    "Canal: {} ({})\n\nRegras existentes:\n{}\n\nNovo feedback do operador:\n{}\n\nResponda apenas com a regra consolidada em uma linha.",
                    channel.name, channel.slug, existing_list, trimmed_feedback
                ),
                images: Vec::new(),
                max_tokens: 180,
                temperature: Some(0.2),
            };
            let resp = self.clients().llm.complete(&req).await?;
            normalize_single_line_rule(&resp.text)
        } else {
            normalize_single_line_rule(trimmed_feedback)
        };

        if consolidated_rule.is_empty() {
            return Err(AppError::Internal(
                "Não foi possível extrair uma regra válida a partir do feedback".into(),
            ));
        }

        rules.push(consolidated_rule.clone());
        let (saved_rules, path) = channel.save_pitfall_rules(&rules)?;

        Ok(AddPitfallResponse {
            channel_slug: channel.slug,
            consolidated_rule,
            total_rules: saved_rules.len(),
            pitfalls_path: path.to_string_lossy().to_string(),
        })
    }

    pub async fn get_job_detail(&self, job_id: &str) -> Result<JobDetailResponse> {
        let job = self.db().get_job(job_id).await?;
        let stages = self.db().list_job_stages(job_id).await?;
        let cost_breakdown = self.db().get_job_cost_breakdown(job_id).await?;

        let work_dir = PathBuf::from(&job.work_dir);
        let mut artifacts = Vec::with_capacity(stages.len());

        for st in &stages {
            let stage_id = StageId::from_str(&st.stage)?;
            let path = st
                .artifact_path
                .as_deref()
                .map(PathBuf::from)
                .unwrap_or_else(|| work_dir.join(stage_id.artifact_filename()));

            let exists = path.exists();
            let preview = if exists {
                read_preview(&path, ARTIFACT_PREVIEW_MAX_CHARS)
            } else {
                None
            };

            artifacts.push(ArtifactSummary {
                stage: st.stage.clone(),
                path: path.to_string_lossy().to_string(),
                exists,
                preview,
            });
        }

        Ok(JobDetailResponse {
            job,
            stages,
            cost_breakdown,
            artifacts,
        })
    }

    async fn execute_stage_with_guards(
        &self,
        job_id: &str,
        channel: &ChannelConfig,
        stage: StageId,
    ) -> Result<()> {
        // 1. Budget Circuit Breaker before any paid stage
        if stage.is_paid() {
            let job_spent = self.db().get_job_total_cost(job_id).await?;
            if job_spent >= channel.max_job_cost_usd {
                let reason = format!(
                    "Budget Circuit Breaker: custo do job (${job_spent:.4}) atingiu o limite máximo (${:.4}). Aprove manualmente ou descarte.",
                    channel.max_job_cost_usd
                );
                warn!(
                    job_id = %job_id,
                    stage = %stage,
                    spent = job_spent,
                    limit = channel.max_job_cost_usd,
                    "Budget circuit breaker acionado (escopo: job)"
                );
                self.emit(PipelineEvent::BudgetExceeded {
                    job_id: job_id.to_string(),
                    channel_slug: channel.slug.clone(),
                    stage: stage.as_str().to_string(),
                    scope: "job".to_string(),
                    spent_usd: job_spent,
                    limit_usd: channel.max_job_cost_usd,
                    timestamp: Utc::now(),
                });
                self.db()
                    .mark_stage_waiting_approval(job_id, stage, None, Some(&reason))
                    .await?;
                self.emit(PipelineEvent::StageWaitingApproval {
                    job_id: job_id.to_string(),
                    channel_slug: channel.slug.clone(),
                    stage: stage.as_str().to_string(),
                    reason,
                    artifact_path: None,
                    timestamp: Utc::now(),
                });
                return Ok(());
            }

            let daily_spent = self.db().get_channel_daily_cost(&channel.slug).await?;
            if daily_spent >= channel.daily_budget_usd {
                let reason = format!(
                    "Budget Circuit Breaker: gasto diário do canal '{}' (${daily_spent:.4}) atingiu o limite diário (${:.4}). Aprove manualmente ou aguarde.",
                    channel.slug, channel.daily_budget_usd
                );
                warn!(
                    job_id = %job_id,
                    stage = %stage,
                    spent = daily_spent,
                    limit = channel.daily_budget_usd,
                    "Budget circuit breaker acionado (escopo: channel_daily)"
                );
                self.emit(PipelineEvent::BudgetExceeded {
                    job_id: job_id.to_string(),
                    channel_slug: channel.slug.clone(),
                    stage: stage.as_str().to_string(),
                    scope: "channel_daily".to_string(),
                    spent_usd: daily_spent,
                    limit_usd: channel.daily_budget_usd,
                    timestamp: Utc::now(),
                });
                self.db()
                    .mark_stage_waiting_approval(job_id, stage, None, Some(&reason))
                    .await?;
                self.emit(PipelineEvent::StageWaitingApproval {
                    job_id: job_id.to_string(),
                    channel_slug: channel.slug.clone(),
                    stage: stage.as_str().to_string(),
                    reason,
                    artifact_path: None,
                    timestamp: Utc::now(),
                });
                return Ok(());
            }
        }

        // 2. Hard Cap Retries (MAX_STAGE_RETRIES = 2) with exponential backoff (500ms, 1500ms)
        let mut last_err: Option<AppError> = None;
        let mut artifact_path: Option<PathBuf> = None;

        for retry_idx in 0..=MAX_STAGE_RETRIES {
            let attempt = self.db().mark_stage_running(job_id, stage).await?;
            self.emit(PipelineEvent::StageStarted {
                job_id: job_id.to_string(),
                channel_slug: channel.slug.clone(),
                stage: stage.as_str().to_string(),
                attempt,
                timestamp: Utc::now(),
            });

            let job = self.db().get_job(job_id).await?;
            match self.run_stage_logic(&job, channel, stage).await {
                Ok(path) => {
                    artifact_path = Some(path);
                    last_err = None;
                    break;
                }
                Err(err) => {
                    let retryable = is_retryable_error(&err);
                    warn!(
                        job_id = %job_id,
                        stage = %stage,
                        attempt = attempt,
                        retryable = retryable,
                        error = %err,
                        "Falha na execução da etapa"
                    );
                    if retryable && retry_idx < MAX_STAGE_RETRIES {
                        let backoff_ms = RETRY_BACKOFF_MS
                            .get(retry_idx as usize)
                            .copied()
                            .unwrap_or(1500);
                        tokio::time::sleep(Duration::from_millis(backoff_ms)).await;
                        last_err = Some(err);
                    } else {
                        last_err = Some(err);
                        break;
                    }
                }
            }
        }

        if let Some(err) = last_err {
            let err_msg = err.to_string();
            self.db()
                .mark_stage_failed(job_id, stage, &err_msg)
                .await?;
            self.emit(PipelineEvent::StageFailed {
                job_id: job_id.to_string(),
                channel_slug: channel.slug.clone(),
                stage: stage.as_str().to_string(),
                error: err_msg,
                timestamp: Utc::now(),
            });
            return Err(err);
        }

        let artifact_str = artifact_path.map(|p| p.to_string_lossy().to_string());

        // 3. Checkpoint pause vs automatic approval
        if channel.has_checkpoint(stage) {
            let reason = format!(
                "Aguardando aprovação humana no checkpoint '{}'",
                stage.display_name()
            );
            self.db()
                .mark_stage_waiting_approval(
                    job_id,
                    stage,
                    artifact_str.as_deref(),
                    Some(&reason),
                )
                .await?;
            self.emit(PipelineEvent::StageWaitingApproval {
                job_id: job_id.to_string(),
                channel_slug: channel.slug.clone(),
                stage: stage.as_str().to_string(),
                reason,
                artifact_path: artifact_str,
                timestamp: Utc::now(),
            });
        } else {
            self.db()
                .mark_stage_approved(job_id, stage, artifact_str.as_deref())
                .await?;
            self.emit(PipelineEvent::StageCompleted {
                job_id: job_id.to_string(),
                channel_slug: channel.slug.clone(),
                stage: stage.as_str().to_string(),
                artifact_path: artifact_str,
                timestamp: Utc::now(),
            });
        }

        Ok(())
    }

    async fn run_stage_logic(
        &self,
        job: &JobRow,
        channel: &ChannelConfig,
        stage: StageId,
    ) -> Result<PathBuf> {
        let work_dir = PathBuf::from(&job.work_dir);
        std::fs::create_dir_all(&work_dir)?;

        match stage {
            StageId::Ideation => self.stage_ideation(job, channel, &work_dir).await,
            StageId::IngestDossier => self.stage_ingest_dossier(job, channel, &work_dir).await,
            StageId::ScriptAndRisk => self.stage_script_and_risk(job, channel, &work_dir).await,
            StageId::VoicePreview => self.stage_voice_preview(job, channel, &work_dir).await,
            StageId::AudioMaster => self.stage_audio_master(job, channel, &work_dir).await,
            StageId::Thumbs => self.stage_thumbs(job, channel, &work_dir).await,
            StageId::Metadata => self.stage_metadata(job, channel, &work_dir).await,
            StageId::StillsPreview => self.stage_stills_preview(job, channel, &work_dir).await,
            StageId::FinalRender => self.stage_final_render(job, channel, &work_dir).await,
            StageId::Publish => self.stage_publish(job, channel, &work_dir).await,
        }
    }

    // -------------------------------------------------------------------------
    // Stage 1: Market & Ideas
    // -------------------------------------------------------------------------
    async fn stage_ideation(
        &self,
        job: &JobRow,
        channel: &ChannelConfig,
        work_dir: &Path,
    ) -> Result<PathBuf> {
        let history = self.db().list_topic_history(&channel.slug, 40).await?;
        let retry_note = read_retry_note(work_dir, StageId::Ideation);

        let mut market_signals = serde_json::Map::new();

        if self.dry_run {
            market_signals.insert(
                "monid".into(),
                json!({
                    "mode": "dry_run",
                    "endpoint": channel.ingestion.monid_endpoints.market_demand,
                    "signals": ["Alta retenção em narrativas POV imersivas", "Baixa saturação em incidentes pouco explorados"]
                }),
            );
            market_signals.insert(
                "oraculo".into(),
                json!({
                    "mode": "dry_run",
                    "avg_ctr_pct": 7.4,
                    "top_hooks": ["Primeira pessoa em ambiente confinado", "Protocolo de contenção quebrado"]
                }),
            );
        } else {
            if self.clients().monid.is_configured()
                && !channel.ingestion.monid_endpoints.market_demand.is_empty()
            {
                match self
                    .clients()
                    .monid
                    .run_endpoint(
                        &channel.ingestion.monid_endpoints.market_demand,
                        json!({
                            "query": channel.name,
                            "channel_slug": channel.slug,
                        }),
                    )
                    .await
                {
                    Ok(res) => {
                        self.record_and_emit_usage(NewUsageEntry {
                            job_id: job.id.clone(),
                            channel_slug: channel.slug.clone(),
                            stage: StageId::Ideation.as_str().to_string(),
                            provider: "monid".to_string(),
                            model_or_endpoint: channel
                                .ingestion
                                .monid_endpoints
                                .market_demand
                                .clone(),
                            input_tokens: 0,
                            cached_tokens: 0,
                            output_tokens: 0,
                            units: 1.0,
                            cost_usd: res.cost_usd,
                        })
                        .await?;
                        market_signals.insert("monid".into(), res.output);
                    }
                    Err(err) => {
                        warn!(job_id = %job.id, error = %err, "Falha ao consultar Monid na ideação");
                        market_signals.insert("monid_error".into(), json!(err.to_string()));
                    }
                }
            }

            if self.clients().oraculo.is_configured() {
                match self
                    .clients()
                    .oraculo
                    .fetch_market_data(&channel.slug)
                    .await
                {
                    Ok(data) => {
                        market_signals.insert("oraculo".into(), data);
                    }
                    Err(err) => {
                        warn!(job_id = %job.id, error = %err, "Falha ao consultar Oráculo na ideação");
                        market_signals.insert("oraculo_error".into(), json!(err.to_string()));
                    }
                }
            }
        }

        let market_context = serde_json::to_string_pretty(&Value::Object(market_signals.clone()))?;
        let compiled = compile_stage_prompt(
            channel,
            "ideation",
            Some(&history),
            Some(&market_context),
            retry_note.as_deref(),
        )?;

        let synthetic = json!({
            "ideas": [
                {
                    "title": format!("POV: Você Foi Designado Para a Cela de Contenção do {} — Parte 1", channel.name),
                    "topic": "SCP-3008 — A IKEA Infinita",
                    "source_url": "https://scp-wiki.wikidot.com/scp-3008",
                    "hook": "As luzes se apagam às 22h e os funcionários sem rosto anunciam que a loja fechou.",
                    "estimated_ctr_score": 8.9
                },
                {
                    "title": "POV: O Elevador da Fundação Parou no Subsolo Que Não Existe",
                    "topic": "SCP-087 — A Escadaria",
                    "source_url": "https://scp-wiki.wikidot.com/scp-087",
                    "hook": "A cada lance descido, o choro lá embaixo fica mais perto.",
                    "estimated_ctr_score": 8.5
                },
                {
                    "title": "POV: Você Abriu o Arquivo Proibido do Setor 19",
                    "topic": "SCP-093 — Objeto do Mar Vermelho",
                    "source_url": "https://scp-wiki.wikidot.com/scp-093",
                    "hook": "O espelho não reflete o laboratório, mas um mundo deserto sob céu alaranjado.",
                    "estimated_ctr_score": 8.3
                }
            ]
        })
        .to_string();

        let resp = self
            .complete_llm_stage(
                job,
                channel,
                StageId::Ideation,
                &channel.models.ideation,
                &compiled,
                Vec::new(),
                2048,
                Some(0.7),
                &synthetic,
            )
            .await?;

        let parsed_ideas = parse_json_from_llm(&resp.text)
            .unwrap_or_else(|| json!({ "raw_text": resp.text }));

        let out_path = work_dir.join(StageId::Ideation.artifact_filename());
        let payload = json!({
            "stage": StageId::Ideation.as_str(),
            "channel_slug": channel.slug,
            "model": resp.model,
            "provider": resp.provider,
            "dry_run": self.dry_run,
            "market_signals": Value::Object(market_signals),
            "result": parsed_ideas,
            "generated_at": Utc::now().to_rfc3339(),
        });
        write_json_pretty(&out_path, &payload)?;
        Ok(out_path)
    }

    // -------------------------------------------------------------------------
    // Stage 2: Ingest & Dossier
    // -------------------------------------------------------------------------
    async fn stage_ingest_dossier(
        &self,
        job: &JobRow,
        channel: &ChannelConfig,
        work_dir: &Path,
    ) -> Result<PathBuf> {
        let retry_note = read_retry_note(work_dir, StageId::IngestDossier);
        let history = self.db().list_topic_history(&channel.slug, 20).await?;

        let topic = if !job.topic.trim().is_empty() {
            job.topic.clone()
        } else {
            extract_topic_from_ideas(work_dir).unwrap_or_else(|| format!("Tema {}", channel.name))
        };

        let source_url = job
            .source_url
            .clone()
            .or_else(|| extract_source_url_from_ideas(work_dir));

        let scraped_context = if let Some(ref url) = source_url {
            if self.dry_run {
                self.record_and_emit_usage(NewUsageEntry {
                    job_id: job.id.clone(),
                    channel_slug: channel.slug.clone(),
                    stage: StageId::IngestDossier.as_str().to_string(),
                    provider: "dry_run".to_string(),
                    model_or_endpoint: "firecrawl_scrape".to_string(),
                    input_tokens: 0,
                    cached_tokens: 0,
                    output_tokens: 0,
                    units: 1.0,
                    cost_usd: 0.0,
                })
                .await?;
                format!(
                    "# Fonte Ingerida (Dry-Run Firecrawl)\nURL: {url}\nTema: {topic}\n\n[A] Registro primário simulado obtido com 0 tokens via Firecrawl local.\n[A] Licença aplicável: {}.\n",
                    channel.license_type
                )
            } else {
                let endpoint_override = if channel.ingestion.firecrawl_url.trim().is_empty() {
                    None
                } else {
                    Some(channel.ingestion.firecrawl_url.as_str())
                };
                let scraped = self
                    .clients()
                    .firecrawl
                    .scrape(endpoint_override, url, channel.ingestion.firecrawl_max_age_ms)
                    .await?;
                self.record_and_emit_usage(NewUsageEntry {
                    job_id: job.id.clone(),
                    channel_slug: channel.slug.clone(),
                    stage: StageId::IngestDossier.as_str().to_string(),
                    provider: "firecrawl".to_string(),
                    model_or_endpoint: endpoint_override
                        .unwrap_or(&self.runtime().firecrawl_url)
                        .to_string(),
                    input_tokens: 0,
                    cached_tokens: 0,
                    output_tokens: 0,
                    units: 1.0,
                    cost_usd: 0.0,
                })
                .await?;
                format!(
                    "# Fonte Ingerida via Firecrawl\nURL: {}\nTítulo: {}\nTema: {}\n\n{}",
                    scraped.url,
                    scraped.title.as_deref().unwrap_or("(sem título)"),
                    topic,
                    scraped.markdown
                )
            }
        } else {
            format!(
                "# Contexto Inicial\nTema selecionado: {topic}\nSem URL fonte fornecida; sintetizar dossiê verificável com marcação explícita [A] (Arquivo) e [I] (Inferência)."
            )
        };

        let compiled = compile_stage_prompt(
            channel,
            "research",
            Some(&history),
            Some(&scraped_context),
            retry_note.as_deref(),
        )?;

        let synthetic_dossier = format!(
            "# Dossiê de Pesquisa — {topic}\n\n## Fatos Verificados [A]\n- [A] Tema principal: {topic}.\n- [A] Fonte primária: {}.\n- [A] Ambiente de contenção descrito com protocolos rígidos de observação visual e acesso controlado.\n\n## Elementos Atmosféricos e Inferências [I]\n- [I] Iluminação fluorescente fria com zumbido constante amplifica a tensão em primeira pessoa.\n- [I] Ritmo crescente de descoberta sensorial favorece retenção nos primeiros 45 segundos.\n\n## Atribuição e Licença\n- Licença: {}\n- Crédito obrigatório na descrição do vídeo com link para a fonte original.\n",
            source_url.as_deref().unwrap_or("pesquisa interna"),
            channel.license_type
        );

        let resp = self
            .complete_llm_stage(
                job,
                channel,
                StageId::IngestDossier,
                &channel.models.dossier,
                &compiled,
                Vec::new(),
                3072,
                Some(0.3),
                &synthetic_dossier,
            )
            .await?;

        let out_path = work_dir.join(StageId::IngestDossier.artifact_filename());
        std::fs::write(&out_path, &resp.text)?;
        Ok(out_path)
    }

    // -------------------------------------------------------------------------
    // Stage 3: Script + Deterministic WPM + Risk Check
    // -------------------------------------------------------------------------
    async fn stage_script_and_risk(
        &self,
        job: &JobRow,
        channel: &ChannelConfig,
        work_dir: &Path,
    ) -> Result<PathBuf> {
        let dossier_path = work_dir.join(StageId::IngestDossier.artifact_filename());
        let dossier = std::fs::read_to_string(&dossier_path).map_err(|e| {
            AppError::NotFound(format!(
                "Dossiê '{}' não encontrado para gerar roteiro: {e}",
                dossier_path.display()
            ))
        })?;

        let retry_note = read_retry_note(work_dir, StageId::ScriptAndRisk);
        let script_prompt = compile_stage_prompt(
            channel,
            "script",
            None,
            Some(&dossier),
            retry_note.as_deref(),
        )?;

        let topic_label = if job.topic.trim().is_empty() {
            "o arquivo classificado".to_string()
        } else {
            job.topic.clone()
        };

        let synthetic_script = format!(
            "[CENA 01 - Abertura]\nVocê passa o crachá pelo leitor metálico e o corredor do setor subterrâneo se abre diante dos seus olhos. O relatório sobre {topic_label} ainda pesa na prancheta enquanto o zumbido das lâmpadas frias preenche o silêncio absoluto da instalação.\n\n[CENA 02 - Investigação]\nA câmera de segurança registra cada passo até a antecâmara blindada. Os registros marcados como oficiais descrevem procedimentos rígidos que ninguém jamais deveria quebrar, mas o painel de aviso já está piscando em âmbar antes mesmo da porta destravar.\n\n[CENA 03 - Clímax e Encerramento]\nQuando o visor interno escurece por uma fração de segundo, você compreende por que nenhum técnico aceita o turno da madrugada. O protocolo exige manter a atenção total até a equipe de contenção assumir o posto e selar o acesso novamente.\n"
        );

        let script_resp = self
            .complete_llm_stage(
                job,
                channel,
                StageId::ScriptAndRisk,
                &channel.models.script,
                &script_prompt,
                Vec::new(),
                4096,
                Some(0.7),
                &synthetic_script,
            )
            .await?;

        let script_path = work_dir.join("03_script.md");
        std::fs::write(&script_path, &script_resp.text)?;

        // Deterministic Rust word count & WPM calculation (0 tokens)
        let metrics = count_script_metrics(&script_resp.text, channel.wpm_target);
        let metrics_summary = format!(
            "Métricas determinísticas (Rust): {} palavras, {} blocos de narração, duração estimada {:.1}s a {} WPM.",
            metrics.word_count,
            metrics.blocks.len(),
            metrics.estimated_duration_secs,
            metrics.wpm_target
        );

        // Monetization / Risk check pass
        let risk_prompt = compile_stage_prompt(
            channel,
            "monetization",
            None,
            Some(&script_resp.text),
            Some(&metrics_summary),
        )?;

        let synthetic_risk = json!({
            "monetization_status": "green",
            "policy_flags": [],
            "license_ok": true,
            "notes": "Roteiro sem gore gráfico explícito, adequado para monetização plena no YouTube."
        })
        .to_string();

        let risk_resp = self
            .complete_llm_stage(
                job,
                channel,
                StageId::ScriptAndRisk,
                &channel.models.risk_check,
                &risk_prompt,
                Vec::new(),
                1024,
                Some(0.1),
                &synthetic_risk,
            )
            .await?;

        let risk_assessment = parse_json_from_llm(&risk_resp.text)
            .unwrap_or_else(|| json!({ "raw_assessment": risk_resp.text }));

        let out_path = work_dir.join(StageId::ScriptAndRisk.artifact_filename());
        let payload = json!({
            "stage": StageId::ScriptAndRisk.as_str(),
            "script_path": script_path.to_string_lossy(),
            "script_model": script_resp.model,
            "risk_model": risk_resp.model,
            "dry_run": self.dry_run,
            "metrics": metrics,
            "risk_assessment": risk_assessment,
            "script_preview": truncate_chars(&script_resp.text, 600),
            "generated_at": Utc::now().to_rfc3339(),
        });
        write_json_pretty(&out_path, &payload)?;
        Ok(out_path)
    }

    // -------------------------------------------------------------------------
    // Stage 4: Voice Preview
    // -------------------------------------------------------------------------
    async fn stage_voice_preview(
        &self,
        job: &JobRow,
        channel: &ChannelConfig,
        work_dir: &Path,
    ) -> Result<PathBuf> {
        let script_path = work_dir.join("03_script.md");
        let script_text = std::fs::read_to_string(&script_path).map_err(|e| {
            AppError::NotFound(format!(
                "Roteiro '{}' não encontrado para VoicePreview: {e}",
                script_path.display()
            ))
        })?;

        let metrics = count_script_metrics(&script_text, channel.wpm_target);
        let preview_blocks = channel.audio.preview_blocks.max(1);
        let selected_blocks: Vec<String> = metrics
            .blocks
            .iter()
            .take(preview_blocks)
            .cloned()
            .collect();
        let preview_chars: usize = selected_blocks.iter().map(|b| b.chars().count()).sum();

        let audio_dir = work_dir.join("audio");
        std::fs::create_dir_all(&audio_dir)?;
        let preview_audio_path = audio_dir.join("preview.mp3");

        let (characters, alignment, cost_usd) =
            if !self.dry_run && self.clients().elevenlabs.is_configured() {
                let tts = self
                    .clients()
                    .elevenlabs
                    .synthesize_preview(&channel.audio.voice_id, &metrics.blocks, preview_blocks)
                    .await?;
                std::fs::write(&preview_audio_path, &tts.audio_bytes)?;
                self.record_and_emit_usage(NewUsageEntry {
                    job_id: job.id.clone(),
                    channel_slug: channel.slug.clone(),
                    stage: StageId::VoicePreview.as_str().to_string(),
                    provider: "elevenlabs".to_string(),
                    model_or_endpoint: format!("tts_preview:{}", channel.audio.voice_id),
                    input_tokens: 0,
                    cached_tokens: 0,
                    output_tokens: 0,
                    units: tts.characters as f64,
                    cost_usd: tts.estimated_cost_usd,
                })
                .await?;
                (tts.characters, tts.alignment, tts.estimated_cost_usd)
            } else if self.dry_run {
                std::fs::write(&preview_audio_path, b"DRY_RUN_PREVIEW_MP3")?;
                self.record_and_emit_usage(NewUsageEntry {
                    job_id: job.id.clone(),
                    channel_slug: channel.slug.clone(),
                    stage: StageId::VoicePreview.as_str().to_string(),
                    provider: "dry_run".to_string(),
                    model_or_endpoint: "elevenlabs_preview".to_string(),
                    input_tokens: 0,
                    cached_tokens: 0,
                    output_tokens: 0,
                    units: preview_chars as f64,
                    cost_usd: 0.0,
                })
                .await?;
                (
                    preview_chars,
                    json!({ "mode": "dry_run", "blocks": selected_blocks.len() }),
                    0.0,
                )
            } else {
                return Err(AppError::Config(
                    "ELEVENLABS_API_KEY não configurada para VoicePreview (ou execute com --dry-run)"
                        .into(),
                ));
            };

        let out_path = work_dir.join(StageId::VoicePreview.artifact_filename());
        let payload = json!({
            "stage": StageId::VoicePreview.as_str(),
            "voice_id": channel.audio.voice_id,
            "preview_blocks": preview_blocks,
            "preview_audio_path": preview_audio_path.to_string_lossy(),
            "characters": characters,
            "estimated_cost_usd": cost_usd,
            "alignment": alignment,
            "dry_run": self.dry_run,
            "generated_at": Utc::now().to_rfc3339(),
        });
        write_json_pretty(&out_path, &payload)?;
        Ok(out_path)
    }

    // -------------------------------------------------------------------------
    // Stage 5A: Audio Master (Parallel branch)
    // -------------------------------------------------------------------------
    async fn stage_audio_master(
        &self,
        job: &JobRow,
        channel: &ChannelConfig,
        work_dir: &Path,
    ) -> Result<PathBuf> {
        let script_path = work_dir.join("03_script.md");
        let script_text = std::fs::read_to_string(&script_path).map_err(|e| {
            AppError::NotFound(format!(
                "Roteiro '{}' não encontrado para AudioMaster: {e}",
                script_path.display()
            ))
        })?;

        let metrics = count_script_metrics(&script_text, channel.wpm_target);
        let audio_dir = work_dir.join("audio");
        std::fs::create_dir_all(&audio_dir)?;

        let mut scene_files: Vec<PathBuf> = Vec::new();
        let mut scene_manifest: Vec<Value> = Vec::new();
        let mut total_chars: usize = 0;
        let mut total_cost: f64 = 0.0;

        let raw_master_path = audio_dir.join("master_raw.mp3");
        let normalized_master_path = audio_dir.join("master_loudnorm.wav");
        let mut loudness_measurement: Option<Value> = None;

        if !self.dry_run && self.clients().elevenlabs.is_configured() {
            for (idx, block) in metrics.blocks.iter().enumerate() {
                let tts = self
                    .clients()
                    .elevenlabs
                    .synthesize_with_timestamps(&channel.audio.voice_id, block, None)
                    .await?;

                let scene_path = audio_dir.join(format!("scene_{:03}.mp3", idx + 1));
                std::fs::write(&scene_path, &tts.audio_bytes)?;
                total_chars += tts.characters;
                total_cost += tts.estimated_cost_usd;

                self.record_and_emit_usage(NewUsageEntry {
                    job_id: job.id.clone(),
                    channel_slug: channel.slug.clone(),
                    stage: StageId::AudioMaster.as_str().to_string(),
                    provider: "elevenlabs".to_string(),
                    model_or_endpoint: format!("tts_scene_{:03}", idx + 1),
                    input_tokens: 0,
                    cached_tokens: 0,
                    output_tokens: 0,
                    units: tts.characters as f64,
                    cost_usd: tts.estimated_cost_usd,
                })
                .await?;

                scene_manifest.push(json!({
                    "scene_index": idx + 1,
                    "path": scene_path.to_string_lossy(),
                    "characters": tts.characters,
                    "alignment": tts.alignment,
                }));
                scene_files.push(scene_path);
            }

            if !scene_files.is_empty() {
                concat_audio_files(&scene_files, &raw_master_path).await?;
                let measured = normalize_loudnorm_two_pass(
                    &raw_master_path,
                    &normalized_master_path,
                    channel.audio.target_lufs,
                )
                .await?;
                loudness_measurement = Some(serde_json::to_value(measured)?);
            }
        } else if self.dry_run {
            for (idx, block) in metrics.blocks.iter().enumerate() {
                let chars = block.chars().count();
                total_chars += chars;
                let scene_path = audio_dir.join(format!("scene_{:03}.mp3", idx + 1));
                std::fs::write(&scene_path, format!("DRY_RUN_SCENE_{:03}", idx + 1))?;
                scene_manifest.push(json!({
                    "scene_index": idx + 1,
                    "path": scene_path.to_string_lossy(),
                    "characters": chars,
                    "dry_run": true,
                }));
                scene_files.push(scene_path);
            }
            std::fs::write(&normalized_master_path, b"DRY_RUN_LOUDNORM_MASTER")?;
            self.record_and_emit_usage(NewUsageEntry {
                job_id: job.id.clone(),
                channel_slug: channel.slug.clone(),
                stage: StageId::AudioMaster.as_str().to_string(),
                provider: "dry_run".to_string(),
                model_or_endpoint: "elevenlabs_master_loudnorm".to_string(),
                input_tokens: 0,
                cached_tokens: 0,
                output_tokens: 0,
                units: total_chars as f64,
                cost_usd: 0.0,
            })
            .await?;
            loudness_measurement = Some(json!({
                "mode": "dry_run",
                "target_lufs": channel.audio.target_lufs,
            }));
        } else {
            return Err(AppError::Config(
                "ELEVENLABS_API_KEY não configurada para AudioMaster (ou execute com --dry-run)"
                    .into(),
            ));
        }

        let out_path = work_dir.join(StageId::AudioMaster.artifact_filename());
        let payload = json!({
            "stage": StageId::AudioMaster.as_str(),
            "voice_id": channel.audio.voice_id,
            "target_lufs": channel.audio.target_lufs,
            "scene_count": scene_files.len(),
            "total_characters": total_chars,
            "total_cost_usd": total_cost,
            "master_audio_path": normalized_master_path.to_string_lossy(),
            "loudness_measurement": loudness_measurement,
            "scenes": scene_manifest,
            "dry_run": self.dry_run,
            "generated_at": Utc::now().to_rfc3339(),
        });
        write_json_pretty(&out_path, &payload)?;
        Ok(out_path)
    }

    // -------------------------------------------------------------------------
    // Stage 5B: Visuals & Thumbs (Parallel branch)
    // -------------------------------------------------------------------------
    async fn stage_thumbs(
        &self,
        job: &JobRow,
        channel: &ChannelConfig,
        work_dir: &Path,
    ) -> Result<PathBuf> {
        let thumbs_dir = work_dir.join("thumbs");
        std::fs::create_dir_all(&thumbs_dir)?;

        let flow_output = self
            .run_optional_python_worker(
                job,
                channel,
                StageId::Thumbs,
                &channel.visual.flow_script,
                work_dir,
                &[],
            )
            .await?;

        let thumb_output = self
            .run_optional_python_worker(
                job,
                channel,
                StageId::Thumbs,
                &channel.visual.thumb_script,
                work_dir,
                &[],
            )
            .await?;

        // Collect candidate image artifacts emitted by workers
        let mut candidate_paths: Vec<PathBuf> = Vec::new();
        for artifact in flow_output
            .artifacts
            .iter()
            .chain(thumb_output.artifacts.iter())
        {
            let p = PathBuf::from(artifact);
            let resolved = if p.is_absolute() {
                p
            } else if work_dir.join(&p).exists() {
                work_dir.join(&p)
            } else {
                p
            };
            if resolved.exists() && is_image_path(&resolved) && !candidate_paths.contains(&resolved)
            {
                candidate_paths.push(resolved);
            }
        }

        // Resize candidates to vision_max_px (default 512px) for cheap multimodal Vision filtering
        let mut vision_images: Vec<VisionImage> = Vec::new();
        let mut prepared_meta: Vec<Value> = Vec::new();
        for img_path in candidate_paths.iter().take(6) {
            match prepare_image_for_vision(img_path, channel.visual.vision_max_px) {
                Ok(prepared) => {
                    prepared_meta.push(json!({
                        "path": img_path.to_string_lossy(),
                        "resized_width": prepared.width,
                        "resized_height": prepared.height,
                        "media_type": prepared.media_type,
                    }));
                    vision_images.push(VisionImage {
                        media_type: prepared.media_type,
                        base64_data: prepared.base64_data,
                    });
                }
                Err(err) => {
                    warn!(
                        job_id = %job.id,
                        path = %img_path.display(),
                        error = %err,
                        "Ignorando imagem candidata inválida para Vision"
                    );
                }
            }
        }

        let vision_ranking = if !vision_images.is_empty()
            && (self.dry_run || self.clients().llm.is_configured())
        {
            let pitfalls = channel.load_pitfalls().unwrap_or_default();
            let system_prefix = if pitfalls.trim().is_empty() {
                "Você é um diretor de arte especializado em CTR de thumbnails para YouTube. Avalie as imagens candidatas em ordem e retorne JSON com o ranking e a melhor candidata.".to_string()
            } else {
                format!(
                    "Você é um diretor de arte especializado em CTR de thumbnails para YouTube. Avalie as imagens candidatas e retorne JSON com o ranking.\n\n---\n\n{}",
                    pitfalls.trim()
                )
            };

            let compiled = CompiledPrompt {
                system_cached_prefix: system_prefix,
                user_message: format!(
                    "Canal: {} | Tema: {}\nAvalie as {} imagens candidatas (redimensionadas para <= {}px) considerando legibilidade mobile, contraste e curiosidade.",
                    channel.name,
                    job.topic,
                    vision_images.len(),
                    channel.visual.vision_max_px
                ),
            };

            let synthetic_ranking = json!({
                "recommended_index": 0,
                "reason": "Maior contraste e legibilidade em telas pequenas (dry-run).",
                "candidates_evaluated": vision_images.len(),
            })
            .to_string();

            let resp = self
                .complete_llm_stage(
                    job,
                    channel,
                    StageId::Thumbs,
                    &channel.models.vision_filter,
                    &compiled,
                    vision_images,
                    768,
                    Some(0.2),
                    &synthetic_ranking,
                )
                .await?;

            parse_json_from_llm(&resp.text).unwrap_or_else(|| json!({ "raw_ranking": resp.text }))
        } else {
            json!({
                "skipped": true,
                "reason": if candidate_paths.is_empty() {
                    "Nenhuma imagem candidata encontrada para filtro Vision"
                } else {
                    "LLM Vision não configurado"
                }
            })
        };

        let out_path = work_dir.join(StageId::Thumbs.artifact_filename());
        let payload = json!({
            "stage": StageId::Thumbs.as_str(),
            "vision_max_px": channel.visual.vision_max_px,
            "flow_worker": flow_output,
            "thumb_worker": thumb_output,
            "candidate_images": candidate_paths
                .iter()
                .map(|p| p.to_string_lossy().to_string())
                .collect::<Vec<_>>(),
            "vision_prepared": prepared_meta,
            "vision_ranking": vision_ranking,
            "dry_run": self.dry_run,
            "generated_at": Utc::now().to_rfc3339(),
        });
        write_json_pretty(&out_path, &payload)?;
        Ok(out_path)
    }

    // -------------------------------------------------------------------------
    // Stage 5C: Metadata (Parallel branch)
    // -------------------------------------------------------------------------
    async fn stage_metadata(
        &self,
        job: &JobRow,
        channel: &ChannelConfig,
        work_dir: &Path,
    ) -> Result<PathBuf> {
        let script_text =
            std::fs::read_to_string(work_dir.join("03_script.md")).unwrap_or_default();
        let dossier_text = std::fs::read_to_string(
            work_dir.join(StageId::IngestDossier.artifact_filename()),
        )
        .unwrap_or_default();
        let retry_note = read_retry_note(work_dir, StageId::Metadata);

        let combined_context = format!(
            "Tema: {}\nFonte: {}\nLicença obrigatória: {}\n\n### Roteiro\n{}\n\n### Dossiê\n{}",
            job.topic,
            job.source_url.as_deref().unwrap_or("(não informada)"),
            channel.license_type,
            truncate_chars(&script_text, 4000),
            truncate_chars(&dossier_text, 2500),
        );

        let compiled = match compile_stage_prompt(
            channel,
            "metadata",
            None,
            Some(&combined_context),
            retry_note.as_deref(),
        ) {
            Ok(c) => c,
            Err(_) => {
                let pitfalls = channel.load_pitfalls().unwrap_or_default();
                let mut prefix = format!(
                    "Você é um estrategista de SEO e empacotamento para YouTube do canal '{}'. Gere JSON com exatamente 3 opções de título (campo `titles`), descrição otimizada (`description`), tags (`tags`) e bloco de atribuição legal obrigatório para licença `{}` (`attribution_block`).",
                    channel.name, channel.license_type
                );
                if !pitfalls.trim().is_empty() {
                    prefix.push_str("\n\n---\n\n");
                    prefix.push_str(pitfalls.trim());
                }
                let mut user_msg = combined_context;
                if let Some(note) = retry_note.as_deref().filter(|s| !s.trim().is_empty()) {
                    user_msg.push_str("\n\n---\n\n## Ajustes Solicitados\n");
                    user_msg.push_str(note);
                }
                CompiledPrompt {
                    system_cached_prefix: prefix,
                    user_message: user_msg,
                }
            }
        };

        let topic_clean = if job.topic.trim().is_empty() {
            "Incidente Classificado".to_string()
        } else {
            job.topic.clone()
        };
        let attribution_block = format!(
            "Baseado na obra original ({}) licenciada sob {}. Fonte: {}",
            topic_clean,
            channel.license_type,
            job.source_url.as_deref().unwrap_or("https://scp-wiki.wikidot.com")
        );

        let synthetic_meta = json!({
            "titles": [
                format!("POV: Você Entrou na Contenção de {} e as Luzes Apagaram", topic_clean),
                format!("O Que Acontece Quando Você Ignora o Protocolo de {}", topic_clean),
                format!("Relato Completo: A Noite Mais Longa com {}", topic_clean)
            ],
            "description": format!(
                "Uma narrativa imersiva em primeira pessoa baseada nos arquivos de {}.\n\n{}",
                topic_clean, attribution_block
            ),
            "tags": [channel.slug, topic_clean, "pov", "narrativa", "misterio"],
            "attribution_block": attribution_block,
        })
        .to_string();

        let resp = self
            .complete_llm_stage(
                job,
                channel,
                StageId::Metadata,
                &channel.models.metadata,
                &compiled,
                Vec::new(),
                1536,
                Some(0.6),
                &synthetic_meta,
            )
            .await?;

        let parsed = parse_json_from_llm(&resp.text).unwrap_or_else(|| {
            json!({
                "titles": [topic_clean],
                "description": resp.text,
                "attribution_block": attribution_block,
            })
        });

        let out_path = work_dir.join(StageId::Metadata.artifact_filename());
        let payload = json!({
            "stage": StageId::Metadata.as_str(),
            "model": resp.model,
            "provider": resp.provider,
            "license_type": channel.license_type,
            "dry_run": self.dry_run,
            "metadata": parsed,
            "generated_at": Utc::now().to_rfc3339(),
        });
        write_json_pretty(&out_path, &payload)?;
        Ok(out_path)
    }

    // -------------------------------------------------------------------------
    // Stage 6: Stills & Animation Preview (Fan-in after 5A + 5B + 5C)
    // -------------------------------------------------------------------------
    async fn stage_stills_preview(
        &self,
        job: &JobRow,
        channel: &ChannelConfig,
        work_dir: &Path,
    ) -> Result<PathBuf> {
        let extra_args = vec!["--mode".to_string(), "preview".to_string()];
        let worker_out = self
            .run_optional_python_worker(
                job,
                channel,
                StageId::StillsPreview,
                &channel.visual.worker_script,
                work_dir,
                &extra_args,
            )
            .await?;

        let out_path = work_dir.join(StageId::StillsPreview.artifact_filename());
        let payload = json!({
            "stage": StageId::StillsPreview.as_str(),
            "engine": channel.visual.engine,
            "mode": "preview",
            "worker_output": worker_out,
            "dry_run": self.dry_run,
            "generated_at": Utc::now().to_rfc3339(),
        });
        write_json_pretty(&out_path, &payload)?;
        Ok(out_path)
    }

    // -------------------------------------------------------------------------
    // Stage 7: Final Render & Muxing
    // -------------------------------------------------------------------------
    async fn stage_final_render(
        &self,
        job: &JobRow,
        channel: &ChannelConfig,
        work_dir: &Path,
    ) -> Result<PathBuf> {
        let extra_args = vec!["--mode".to_string(), "final".to_string()];
        let worker_out = self
            .run_optional_python_worker(
                job,
                channel,
                StageId::FinalRender,
                &channel.visual.worker_script,
                work_dir,
                &extra_args,
            )
            .await?;

        let rendered_video = worker_out
            .artifacts
            .iter()
            .map(PathBuf::from)
            .map(|p| {
                if p.is_absolute() || p.exists() {
                    p
                } else {
                    work_dir.join(p)
                }
            })
            .find(|p| is_video_path(p) && is_non_empty_file(p));

        let master_audio = read_master_audio_path(work_dir)
            .filter(|p| is_non_empty_file(p));

        let mut final_video_path = rendered_video
            .clone()
            .unwrap_or_else(|| work_dir.join("render").join("final_video.mp4"));
        let mut muxed = false;

        if !self.dry_run {
            if let (Some(video), Some(audio)) = (&rendered_video, &master_audio) {
                let muxed_out = work_dir.join("render").join("final_muxed.mp4");
                mux_video_and_audio(video, audio, &muxed_out).await?;
                final_video_path = muxed_out;
                muxed = true;
            }
        } else {
            let render_dir = work_dir.join("render");
            std::fs::create_dir_all(&render_dir)?;
            if !final_video_path.exists() {
                std::fs::write(&final_video_path, b"DRY_RUN_FINAL_VIDEO_MP4")?;
            }
        }

        let out_path = work_dir.join(StageId::FinalRender.artifact_filename());
        let payload = json!({
            "stage": StageId::FinalRender.as_str(),
            "engine": channel.visual.engine,
            "mode": "final",
            "worker_output": worker_out,
            "final_video_path": final_video_path.to_string_lossy(),
            "master_audio_path": master_audio.map(|p| p.to_string_lossy().to_string()),
            "muxed": muxed,
            "dry_run": self.dry_run,
            "generated_at": Utc::now().to_rfc3339(),
        });
        write_json_pretty(&out_path, &payload)?;
        Ok(out_path)
    }

    // -------------------------------------------------------------------------
    // Stage 8: Delivery & Publish
    // -------------------------------------------------------------------------
    async fn stage_publish(
        &self,
        job: &JobRow,
        channel: &ChannelConfig,
        work_dir: &Path,
    ) -> Result<PathBuf> {
        let delivery_dir = work_dir.join("delivery");
        std::fs::create_dir_all(&delivery_dir)?;

        let metadata_doc = read_json_if_exists(&work_dir.join(StageId::Metadata.artifact_filename()));
        let thumbs_doc = read_json_if_exists(&work_dir.join(StageId::Thumbs.artifact_filename()));
        let render_doc =
            read_json_if_exists(&work_dir.join(StageId::FinalRender.artifact_filename()));

        let title = metadata_doc
            .as_ref()
            .and_then(|d| d.pointer("/metadata/titles/0"))
            .and_then(Value::as_str)
            .map(ToString::to_string)
            .unwrap_or_else(|| {
                if job.topic.trim().is_empty() {
                    format!("{} — {}", channel.name, job.id)
                } else {
                    job.topic.clone()
                }
            });

        let description = metadata_doc
            .as_ref()
            .and_then(|d| d.pointer("/metadata/description"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();

        let video_path = render_doc
            .as_ref()
            .and_then(|d| d.get("final_video_path"))
            .and_then(Value::as_str)
            .map(ToString::to_string)
            .unwrap_or_else(|| work_dir.join("render").join("final_video.mp4").to_string_lossy().to_string());

        let thumbnail_path = thumbs_doc
            .as_ref()
            .and_then(|d| d.pointer("/candidate_images/0"))
            .and_then(Value::as_str)
            .map(ToString::to_string);

        // Copy deliverables into local work_dir/delivery/
        let mut copied_local: Vec<String> = Vec::new();
        for src_opt in [Some(video_path.as_str()), thumbnail_path.as_deref()] {
            if let Some(src_str) = src_opt {
                let src = Path::new(src_str);
                if src.exists() && src.is_file() {
                    if let Some(fname) = src.file_name() {
                        let dst = delivery_dir.join(fname);
                        if std::fs::copy(src, &dst).is_ok() {
                            copied_local.push(dst.to_string_lossy().to_string());
                        }
                    }
                }
            }
        }

        let manifest_local = delivery_dir.join("delivery_manifest.json");
        let delivery_manifest = json!({
            "job_id": job.id,
            "channel_slug": channel.slug,
            "title": title,
            "description": description,
            "video_path": video_path,
            "thumbnail_path": thumbnail_path,
            "license": channel.license_type,
            "local_files": copied_local,
            "created_at": Utc::now().to_rfc3339(),
        });
        write_json_pretty(&manifest_local, &delivery_manifest)?;

        // Copy to channel.drive_dir if accessible/writable
        let drive_sync = try_sync_to_drive(&channel.drive_dir, &job.id, &delivery_dir);

        // Enqueue YouTube upload in Oráculo if configured (and not dry_run)
        let oraculo_result = if !self.dry_run && self.clients().oraculo.is_configured() {
            let payload = YoutubeUploadPayload {
                job_id: job.id.clone(),
                channel_slug: channel.slug.clone(),
                title: title.clone(),
                description: description.clone(),
                video_path: video_path.clone(),
                thumbnail_path: thumbnail_path.clone(),
                license: channel.license_type.clone(),
            };
            let resp = self
                .clients()
                .oraculo
                .enqueue_youtube_upload(&payload)
                .await?;
            json!({
                "enqueued": true,
                "response": resp,
            })
        } else {
            json!({
                "enqueued": false,
                "reason": if self.dry_run {
                    "dry_run ativo"
                } else {
                    "ORACULO_API_KEY não configurada"
                }
            })
        };

        let out_path = work_dir.join(StageId::Publish.artifact_filename());
        let payload = json!({
            "stage": StageId::Publish.as_str(),
            "title": title,
            "video_path": video_path,
            "thumbnail_path": thumbnail_path,
            "local_delivery_dir": delivery_dir.to_string_lossy(),
            "drive_sync": drive_sync,
            "oraculo_upload": oraculo_result,
            "dry_run": self.dry_run,
            "delivered_at": Utc::now().to_rfc3339(),
        });
        write_json_pretty(&out_path, &payload)?;
        Ok(out_path)
    }

    // -------------------------------------------------------------------------
    // Helpers
    // -------------------------------------------------------------------------
    #[allow(clippy::too_many_arguments)]
    async fn complete_llm_stage(
        &self,
        job: &JobRow,
        channel: &ChannelConfig,
        stage: StageId,
        model: &str,
        compiled: &CompiledPrompt,
        images: Vec<VisionImage>,
        max_tokens: u32,
        temperature: Option<f32>,
        dry_run_response: &str,
    ) -> Result<LlmResponse> {
        if !self.dry_run && self.clients().llm.is_configured() {
            let req = LlmRequest {
                model: model.to_string(),
                system_cached_prefix: compiled.system_cached_prefix.clone(),
                user_message: compiled.user_message.clone(),
                images,
                max_tokens,
                temperature,
            };
            let resp = self.clients().llm.complete(&req).await?;
            self.record_and_emit_usage(NewUsageEntry {
                job_id: job.id.clone(),
                channel_slug: channel.slug.clone(),
                stage: stage.as_str().to_string(),
                provider: resp.provider.clone(),
                model_or_endpoint: resp.model.clone(),
                input_tokens: resp.input_tokens,
                cached_tokens: resp.cached_tokens,
                output_tokens: resp.output_tokens,
                units: 0.0,
                cost_usd: resp.cost_usd,
            })
            .await?;
            Ok(resp)
        } else if self.dry_run {
            let approx_in = ((compiled.system_cached_prefix.len() + compiled.user_message.len())
                / 4) as i64;
            let approx_cached = (compiled.system_cached_prefix.len() / 4) as i64;
            let approx_out = (dry_run_response.len() / 4) as i64;

            self.record_and_emit_usage(NewUsageEntry {
                job_id: job.id.clone(),
                channel_slug: channel.slug.clone(),
                stage: stage.as_str().to_string(),
                provider: "dry_run".to_string(),
                model_or_endpoint: model.to_string(),
                input_tokens: approx_in,
                cached_tokens: approx_cached,
                output_tokens: approx_out,
                units: 0.0,
                cost_usd: 0.0,
            })
            .await?;

            Ok(LlmResponse {
                provider: "dry_run".to_string(),
                model: model.to_string(),
                text: dry_run_response.to_string(),
                input_tokens: approx_in,
                cached_tokens: approx_cached,
                output_tokens: approx_out,
                cost_usd: 0.0,
            })
        } else {
            Err(AppError::Config(format!(
                "Nenhum provedor LLM configurado para executar '{}' (modelo '{}'). Configure ANTHROPIC_API_KEY/OPENAI_API_KEY ou use --dry-run.",
                stage, model
            )))
        }
    }

    async fn run_optional_python_worker(
        &self,
        job: &JobRow,
        channel: &ChannelConfig,
        stage: StageId,
        script_rel: &str,
        work_dir: &Path,
        extra_args: &[String],
    ) -> Result<WorkerOutput> {
        let script_path = self.resolve_worker_script(channel, script_rel);
        if script_path.exists() {
            debug!(
                job_id = %job.id,
                stage = %stage,
                script = %script_path.display(),
                "Executando worker Python"
            );
            let output = run_python_worker(
                &self.runtime().python_bin,
                &script_path,
                work_dir,
                extra_args,
            )
            .await?;
            self.emit(PipelineEvent::WorkerLog {
                job_id: job.id.clone(),
                stage: stage.as_str().to_string(),
                worker: script_rel.to_string(),
                message: output
                    .message
                    .clone()
                    .unwrap_or_else(|| format!("status={} artifacts={}", output.status, output.artifacts.len())),
                timestamp: Utc::now(),
            });
            Ok(output)
        } else if self.dry_run {
            let msg = format!(
                "Worker '{}' não encontrado em '{}' — usando saída sintética (dry-run)",
                script_rel,
                script_path.display()
            );
            self.emit(PipelineEvent::WorkerLog {
                job_id: job.id.clone(),
                stage: stage.as_str().to_string(),
                worker: script_rel.to_string(),
                message: msg.clone(),
                timestamp: Utc::now(),
            });
            Ok(WorkerOutput {
                status: "ok_dry_run".to_string(),
                artifacts: Vec::new(),
                metrics: json!({ "dry_run": true, "script": script_rel, "args": extra_args }),
                message: Some(msg),
            })
        } else {
            Err(AppError::Worker {
                worker: script_rel.to_string(),
                message: format!("Script worker não encontrado em '{}'", script_path.display()),
            })
        }
    }

    fn resolve_worker_script(&self, channel: &ChannelConfig, script_rel: &str) -> PathBuf {
        let raw = PathBuf::from(script_rel);
        if raw.is_absolute() && raw.exists() {
            return raw;
        }
        let in_channel = channel.base_dir.join(script_rel);
        if in_channel.exists() {
            return in_channel;
        }
        if raw.exists() {
            return raw;
        }
        if let Some(parent) = self.inner.runtime.channels_dir.parent() {
            let in_root = parent.join(script_rel);
            if in_root.exists() {
                return in_root;
            }
        }
        raw
    }

    async fn record_and_emit_usage(&self, entry: NewUsageEntry) -> Result<()> {
        self.db().record_usage(&entry).await?;
        self.emit(PipelineEvent::UsageRecorded {
            job_id: entry.job_id,
            channel_slug: entry.channel_slug,
            stage: entry.stage,
            provider: entry.provider,
            model_or_endpoint: entry.model_or_endpoint,
            input_tokens: entry.input_tokens,
            cached_tokens: entry.cached_tokens,
            output_tokens: entry.output_tokens,
            cost_usd: entry.cost_usd,
            timestamp: Utc::now(),
        });
        Ok(())
    }
}

fn is_retryable_error(err: &AppError) -> bool {
    matches!(
        err,
        AppError::ExternalApi { .. }
            | AppError::Http(_)
            | AppError::Worker { .. }
            | AppError::Io(_)
            | AppError::Database(_)
            | AppError::Internal(_)
    )
}

fn read_retry_note(work_dir: &Path, stage: StageId) -> Option<String> {
    let path = work_dir.join(format!("{}_retry_note.txt", stage.as_str()));
    std::fs::read_to_string(path)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn write_json_pretty(path: &Path, value: &Value) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let serialized = serde_json::to_string_pretty(value)?;
    std::fs::write(path, serialized)?;
    Ok(())
}

fn read_json_if_exists(path: &Path) -> Option<Value> {
    if !path.exists() {
        return None;
    }
    let raw = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&raw).ok()
}

fn extract_topic_from_ideas(work_dir: &Path) -> Option<String> {
    let doc = read_json_if_exists(&work_dir.join(StageId::Ideation.artifact_filename()))?;
    doc.get("chosen_topic")
        .or_else(|| doc.pointer("/result/ideas/0/topic"))
        .or_else(|| doc.pointer("/result/ideas/0/title"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
}

fn extract_source_url_from_ideas(work_dir: &Path) -> Option<String> {
    let doc = read_json_if_exists(&work_dir.join(StageId::Ideation.artifact_filename()))?;
    doc.get("source_url")
        .or_else(|| doc.pointer("/result/ideas/0/source_url"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
}

fn read_master_audio_path(work_dir: &Path) -> Option<PathBuf> {
    let doc = read_json_if_exists(&work_dir.join(StageId::AudioMaster.artifact_filename()))?;
    doc.get("master_audio_path")
        .and_then(Value::as_str)
        .map(PathBuf::from)
}

fn parse_json_from_llm(text: &str) -> Option<Value> {
    let trimmed = text.trim();
    if let Ok(val) = serde_json::from_str::<Value>(trimmed) {
        return Some(val);
    }

    // Handle ```json ... ``` fenced blocks
    if let Some(start_fence) = trimmed.find("```") {
        let after_fence = &trimmed[start_fence + 3..];
        let after_lang = after_fence
            .find('\n')
            .map(|idx| &after_fence[idx + 1..])
            .unwrap_or(after_fence);
        if let Some(end_fence) = after_lang.rfind("```") {
            let inner = after_lang[..end_fence].trim();
            if let Ok(val) = serde_json::from_str::<Value>(inner) {
                return Some(val);
            }
        }
    }

    // Fallback: slice between outermost `{` and `}`
    let first_brace = trimmed.find('{')?;
    let last_brace = trimmed.rfind('}')?;
    if first_brace < last_brace {
        serde_json::from_str::<Value>(&trimmed[first_brace..=last_brace]).ok()
    } else {
        None
    }
}

fn is_image_path(path: &Path) -> bool {
    matches!(
        path.extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .as_deref(),
        Some("png" | "jpg" | "jpeg" | "webp")
    )
}

fn is_video_path(path: &Path) -> bool {
    matches!(
        path.extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .as_deref(),
        Some("mp4" | "mkv" | "mov" | "webm")
    )
}

fn is_non_empty_file(path: &Path) -> bool {
    std::fs::metadata(path)
        .map(|m| m.is_file() && m.len() > 0)
        .unwrap_or(false)
}

fn normalize_single_line_rule(raw: &str) -> String {
    let first_non_empty = raw
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("");
    let cleaned = first_non_empty
        .trim_start_matches(['-', '*', '•', '#'])
        .trim()
        .trim_matches('"')
        .trim_matches('\'')
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    truncate_chars(&cleaned, 240)
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    let mut iter = text.chars();
    let collected: String = iter.by_ref().take(max_chars).collect();
    if iter.next().is_some() {
        format!("{collected}...")
    } else {
        collected
    }
}

fn read_preview(path: &Path, max_chars: usize) -> Option<String> {
    let bytes = std::fs::read(path).ok()?;
    let text = String::from_utf8_lossy(&bytes);
    Some(truncate_chars(&text, max_chars))
}

fn try_sync_to_drive(drive_dir: &str, job_id: &str, local_delivery_dir: &Path) -> Value {
    let trimmed = drive_dir.trim();
    if trimmed.is_empty() {
        return json!({
            "synced": false,
            "reason": "drive_dir não configurado; pacote mantido em delivery/ local"
        });
    }

    let drive_root = Path::new(trimmed);
    if !drive_root.exists() {
        return json!({
            "synced": false,
            "target_dir": trimmed,
            "reason": "Diretório drive_dir indisponível neste host; pacote mantido em delivery/ local"
        });
    }

    let target = drive_root.join(job_id);
    if let Err(err) = std::fs::create_dir_all(&target) {
        return json!({
            "synced": false,
            "target_dir": target.to_string_lossy(),
            "reason": format!("Sem permissão de escrita em drive_dir: {err}")
        });
    }

    let mut copied = Vec::new();
    if let Ok(entries) = std::fs::read_dir(local_delivery_dir) {
        for entry in entries.flatten() {
            let src = entry.path();
            if src.is_file() {
                if let Some(name) = src.file_name() {
                    let dst = target.join(name);
                    if std::fs::copy(&src, &dst).is_ok() {
                        copied.push(dst.to_string_lossy().to_string());
                    }
                }
            }
        }
    }

    json!({
        "synced": true,
        "target_dir": target.to_string_lossy(),
        "copied_files": copied,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    async fn setup_test_runner() -> (TempDir, PipelineRunner) {
        let tmp = TempDir::new().unwrap();
        let channels_dir = tmp.path().join("channels");
        let jobs_dir = tmp.path().join("jobs");
        let ch_dir = channels_dir.join("scp-pov");
        let skills_dir = ch_dir.join("skills");
        std::fs::create_dir_all(&skills_dir).unwrap();
        std::fs::create_dir_all(&jobs_dir).unwrap();

        let drive_dir = tmp.path().join("drive_mock");
        std::fs::create_dir_all(&drive_dir).unwrap();

        let manifest = format!(
            r#"slug: scp-pov
name: POV SCP
drive_dir: "{}"
license_type: CC BY-SA 3.0
wpm_target: 145
max_job_cost_usd: 4.50
daily_budget_usd: 15.0
models:
  ideation: claude-sonnet-4-6
  dossier: claude-sonnet-4-6
  script: claude-opus-4-6
  risk_check: claude-haiku-4-5
  vision_filter: claude-haiku-4-5
  metadata: claude-haiku-4-5
  learning: claude-haiku-4-5
ingestion:
  firecrawl_url: http://localhost:3002/v2/scrape
  firecrawl_max_age_ms: 172800000
audio:
  provider: elevenlabs
  voice_id: test_voice
  target_lufs: -14.0
  preview_blocks: 1
visual:
  engine: blender_hyperframes
  worker_script: workers/blender_scp.py
  thumb_script: workers/thumb_pil.py
  flow_script: workers/flow_playwright.py
  vision_max_px: 512
  enable_fanart_scraper: true
checkpoints:
  - ideation
  - script_and_risk
  - voice_preview
  - thumbs
  - stills_preview
"#,
            drive_dir.to_string_lossy()
        );
        std::fs::write(ch_dir.join("channel.yaml"), manifest).unwrap();
        std::fs::write(skills_dir.join("ideation.md"), "# Ideation\nProponha 3 temas.").unwrap();
        std::fs::write(skills_dir.join("research.md"), "# Research\nMarque [A] e [I].").unwrap();
        std::fs::write(skills_dir.join("script.md"), "# Script\nEscreva em primeira pessoa.").unwrap();
        std::fs::write(skills_dir.join("monetization.md"), "# Monetization\nVerifique risco.").unwrap();
        std::fs::write(skills_dir.join("pitfalls.md"), "# Pitfalls\n- Evitar introduções genéricas.\n").unwrap();

        let mut runtime = RuntimeConfig::from_env();
        runtime.channels_dir = channels_dir;
        runtime.jobs_dir = jobs_dir;
        runtime.anthropic_api_key = None;
        runtime.openai_api_key = None;
        runtime.elevenlabs_api_key = None;
        runtime.monid_api_key = None;
        runtime.oraculo_api_key = None;

        let db = Database::connect_in_memory().await.unwrap();
        let clients = Clients::from_runtime(&runtime);
        let (event_tx, _) = broadcast::channel::<PipelineEvent>(256);

        let runner = PipelineRunner::new(db, runtime, clients, event_tx).with_dry_run(true);
        runner.sync_channels().await.unwrap();

        (tmp, runner)
    }

    #[tokio::test]
    async fn full_dry_run_pipeline_executes_parallel_5a_5b_5c_and_completes() {
        let (_tmp, runner) = setup_test_runner().await;

        // Create discovery job (no topic -> starts at Ideation)
        let job = runner
            .create_job(CreateJobRequest {
                channel_slug: "scp-pov".into(),
                topic: None,
                source_url: None,
                auto_run: Some(false),
            })
            .await
            .unwrap();

        // Run -> pauses at Ideation checkpoint
        let job = runner.run_job(&job.id).await.unwrap();
        assert_eq!(job.status, "waiting_approval");
        assert_eq!(
            runner
                .db()
                .get_job_stage(&job.id, StageId::Ideation)
                .await
                .unwrap()
                .status,
            "waiting_approval"
        );

        // Approve Ideation with chosen topic -> runs IngestDossier + ScriptAndRisk -> pauses at ScriptAndRisk
        let job = runner
            .approve_stage(
                &job.id,
                StageId::Ideation,
                ApproveStageRequest {
                    chosen_topic: Some("SCP-3008".into()),
                    chosen_source_url: Some("https://scp-wiki.wikidot.com/scp-3008".into()),
                    auto_continue: Some(true),
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        assert_eq!(job.topic, "SCP-3008");
        assert_eq!(job.status, "waiting_approval");
        assert_eq!(
            runner
                .db()
                .get_job_stage(&job.id, StageId::ScriptAndRisk)
                .await
                .unwrap()
                .status,
            "waiting_approval"
        );

        // Approve ScriptAndRisk with edited script -> runs VoicePreview -> pauses at VoicePreview
        let job = runner
            .approve_stage(
                &job.id,
                StageId::ScriptAndRisk,
                ApproveStageRequest {
                    edited_content: Some("[CENA 01]\nTexto revisado pelo operador.\n\n[CENA 02]\nContinuação revisada.".into()),
                    auto_continue: Some(true),
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        assert_eq!(job.status, "waiting_approval");
        assert_eq!(
            runner
                .db()
                .get_job_stage(&job.id, StageId::VoicePreview)
                .await
                .unwrap()
                .status,
            "waiting_approval"
        );

        // Approve VoicePreview -> executes 5A (AudioMaster), 5B (Thumbs), 5C (Metadata) in parallel!
        // AudioMaster & Metadata auto-approve; Thumbs pauses at checkpoint.
        let job = runner
            .approve_stage(
                &job.id,
                StageId::VoicePreview,
                ApproveStageRequest {
                    auto_continue: Some(true),
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        assert_eq!(job.status, "waiting_approval");
        assert_eq!(
            runner.db().get_job_stage(&job.id, StageId::AudioMaster).await.unwrap().status,
            "approved"
        );
        assert_eq!(
            runner.db().get_job_stage(&job.id, StageId::Metadata).await.unwrap().status,
            "approved"
        );
        assert_eq!(
            runner.db().get_job_stage(&job.id, StageId::Thumbs).await.unwrap().status,
            "waiting_approval"
        );
        // StillsPreview must still be pending until Thumbs is approved
        assert_eq!(
            runner.db().get_job_stage(&job.id, StageId::StillsPreview).await.unwrap().status,
            "pending"
        );

        // Approve Thumbs -> runs StillsPreview -> pauses at StillsPreview checkpoint
        let job = runner
            .approve_stage(
                &job.id,
                StageId::Thumbs,
                ApproveStageRequest {
                    auto_continue: Some(true),
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        assert_eq!(job.status, "waiting_approval");
        assert_eq!(
            runner.db().get_job_stage(&job.id, StageId::StillsPreview).await.unwrap().status,
            "waiting_approval"
        );

        // Approve StillsPreview -> runs FinalRender + Publish -> Completed!
        let job = runner
            .approve_stage(
                &job.id,
                StageId::StillsPreview,
                ApproveStageRequest {
                    auto_continue: Some(true),
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        assert_eq!(job.status, "completed");

        let detail = runner.get_job_detail(&job.id).await.unwrap();
        assert_eq!(detail.stages.len(), StageId::ALL.len());
        assert!(detail.artifacts.iter().all(|a| a.exists));
        assert!(!detail.cost_breakdown.is_empty());
    }

    #[tokio::test]
    async fn budget_circuit_breaker_pauses_paid_stage_without_executing() {
        let (_tmp, runner) = setup_test_runner().await;
        let mut rx = runner.subscribe_events();

        let job = runner
            .create_job(CreateJobRequest {
                channel_slug: "scp-pov".into(),
                topic: Some("SCP-173".into()),
                source_url: None,
                auto_run: Some(false),
            })
            .await
            .unwrap();

        // Simulate cost already >= max_job_cost_usd (4.50)
        runner
            .db()
            .record_usage(&NewUsageEntry {
                job_id: job.id.clone(),
                channel_slug: "scp-pov".into(),
                stage: "ideation".into(),
                provider: "anthropic".into(),
                model_or_endpoint: "claude-opus-4-6".into(),
                input_tokens: 10000,
                cached_tokens: 0,
                output_tokens: 5000,
                units: 0.0,
                cost_usd: 4.55,
            })
            .await
            .unwrap();

        let updated = runner.run_job(&job.id).await.unwrap();
        assert_eq!(updated.status, "waiting_approval");

        let ingest_stage = runner
            .db()
            .get_job_stage(&job.id, StageId::IngestDossier)
            .await
            .unwrap();
        assert_eq!(ingest_stage.status, "waiting_approval");
        assert_eq!(ingest_stage.attempts, 0); // Did not execute or burn credits!
        assert!(ingest_stage
            .error_message
            .as_deref()
            .unwrap_or("")
            .contains("Budget Circuit Breaker"));

        // Verify BudgetExceeded event was emitted
        let mut saw_budget_event = false;
        while let Ok(ev) = rx.try_recv() {
            if matches!(ev, PipelineEvent::BudgetExceeded { scope, .. } if scope == "job") {
                saw_budget_event = true;
            }
        }
        assert!(saw_budget_event);
    }

    #[tokio::test]
    async fn retry_stage_writes_note_and_only_resets_target_stage() {
        let (_tmp, runner) = setup_test_runner().await;

        let job = runner
            .create_job(CreateJobRequest {
                channel_slug: "scp-pov".into(),
                topic: Some("SCP-096".into()),
                source_url: None,
                auto_run: Some(false),
            })
            .await
            .unwrap();

        // Run until ScriptAndRisk checkpoint
        let job = runner.run_job(&job.id).await.unwrap();
        assert_eq!(job.status, "waiting_approval");

        // Retry only ScriptAndRisk with a custom note
        let job = runner
            .retry_stage(
                &job.id,
                StageId::ScriptAndRisk,
                RetryStageRequest {
                    note: Some("Aumentar tensão psicológica no primeiro bloco".into()),
                    auto_run: Some(true),
                },
            )
            .await
            .unwrap();

        assert_eq!(job.status, "waiting_approval");
        let note_path = PathBuf::from(&job.work_dir).join("script_and_risk_retry_note.txt");
        assert!(note_path.exists());
        assert_eq!(
            std::fs::read_to_string(note_path).unwrap(),
            "Aumentar tensão psicológica no primeiro bloco"
        );
        // Earlier stages remain untouched (attempts == 1 for IngestDossier)
        assert_eq!(
            runner
                .db()
                .get_job_stage(&job.id, StageId::IngestDossier)
                .await
                .unwrap()
                .attempts,
            1
        );
    }

    #[tokio::test]
    async fn consolidate_pitfall_appends_and_deduplicates() {
        let (_tmp, runner) = setup_test_runner().await;

        let resp1 = runner
            .consolidate_pitfall("scp-pov", "- Nunca usar título com clickbait genérico\n")
            .await
            .unwrap();
        assert_eq!(resp1.total_rules, 2);
        assert_eq!(
            resp1.consolidated_rule,
            "Nunca usar título com clickbait genérico"
        );

        // Duplicate (case-insensitive) should not increase rule count
        let resp2 = runner
            .consolidate_pitfall("scp-pov", "nunca usar título com clickbait genérico")
            .await
            .unwrap();
        assert_eq!(resp2.total_rules, 2);
    }
}
