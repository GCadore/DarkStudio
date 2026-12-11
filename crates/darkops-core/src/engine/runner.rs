use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::sync::Arc;
use std::time::Duration;

use chrono::Utc;
use serde_json::{json, Value};
use tokio::sync::broadcast;
use tokio::task::JoinSet;
use tracing::{info, warn};
use uuid::Uuid;

use crate::clients::{Clients, LlmRequest, LlmResponse, VisionImage};
use crate::config::{
    delete_skill, discover_skills, resolve_allowed_skills, save_skill, AgentDefinition,
    AgentKind, AgentPipelineConfig, ChannelConfig, CreateChannelInput, SkillDefinition, SkillScope,
};
use crate::db::Database;
use crate::engine::context_manager::AgentContextManager;
use crate::engine::dag;
use crate::engine::file_bus::{BusInputFile, FileBus, BRIEF_FILENAME};
use crate::engine::prompt_compiler::{compile_agent_prompt, count_script_metrics, CompiledPrompt};
use crate::error::{AppError, Result};
use crate::models::{
    AddPitfallResponse, ApproveStageRequest, ArtifactSummary, CreateJobRequest,
    CycleContextCleanupReport, JobDetailResponse, JobRow, JobStatus, NewUsageEntry, PipelineEvent,
    RetryStageRequest, RuntimeConfig, StageStatus,
};
use crate::workers::{
    concat_audio_files, generate_flow_manifest, generate_thumbnail, mux_video_and_audio,
    normalize_loudnorm_two_pass, run_blender_render, BlenderOptions, FlowOptions, RenderProfile,
    ThumbOptions,
};

/// Hard cap on automatic retries per agent attempt (initial run + up to 2 retries).
pub const MAX_STAGE_RETRIES: u32 = 2;

const RETRY_BACKOFF_MS: [u64; 2] = [500, 1500];
const ARTIFACT_PREVIEW_MAX_CHARS: usize = 2000;
const CYCLE_MANIFEST_FILENAME: &str = "cycle_manifest.json";

struct RunnerInner {
    db: Database,
    runtime: RuntimeConfig,
    clients: Clients,
    event_tx: broadcast::Sender<PipelineEvent>,
    context_manager: AgentContextManager,
}

/// Motor de orquestração genérico baseado em DAG de agentes configuráveis,
/// skills com acesso restrito, barramento de comunicação por arquivos (`bus/`)
/// e limpeza obrigatória de contexto ao fim de cada ciclo.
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
                context_manager: AgentContextManager::new(),
            }),
            dry_run,
        }
    }

    pub fn with_dry_run(mut self, dry_run: bool) -> Self {
        self.dry_run = dry_run;
        self
    }

    pub fn is_dry_run(&self) -> bool {
        self.dry_run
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

    pub fn context_manager(&self) -> &AgentContextManager {
        &self.inner.context_manager
    }

    pub fn subscribe_events(&self) -> broadcast::Receiver<PipelineEvent> {
        self.inner.event_tx.subscribe()
    }

    fn emit(&self, event: PipelineEvent) {
        let _ = self.inner.event_tx.send(event);
    }

    // -------------------------------------------------------------------------
    // Gestão de Canais, Agentes e Skills
    // -------------------------------------------------------------------------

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

    pub async fn create_channel(&self, input: CreateChannelInput) -> Result<ChannelConfig> {
        let cfg = ChannelConfig::create_channel(&self.inner.runtime.channels_dir, input)?;
        let manifest_path = cfg.base_dir.join("channel.yaml");
        self.db()
            .sync_channel(&cfg, &manifest_path.to_string_lossy())
            .await?;
        Ok(cfg)
    }

    pub async fn delete_channel(&self, slug: &str) -> Result<()> {
        ChannelConfig::delete_channel(&self.inner.runtime.channels_dir, slug)?;
        self.db().delete_channel(slug).await?;
        Ok(())
    }

    pub fn list_channel_agents(&self, slug: &str) -> Result<Vec<AgentDefinition>> {
        let ch = self.load_channel(slug)?;
        ch.load_agents()
    }

    pub fn save_channel_agents(
        &self,
        slug: &str,
        agents: &[AgentDefinition],
    ) -> Result<Vec<AgentDefinition>> {
        let ch = self.load_channel(slug)?;
        ch.save_agents(agents)?;
        ch.load_agents()
    }

    pub fn list_skills(&self, channel_slug: Option<&str>) -> Result<Vec<SkillDefinition>> {
        discover_skills(
            &self.inner.runtime.skills_dir,
            &self.inner.runtime.channels_dir,
            channel_slug,
        )
    }

    pub fn save_skill(
        &self,
        scope: &SkillScope,
        slug: &str,
        name: &str,
        category: &str,
        description: &str,
        body: &str,
    ) -> Result<SkillDefinition> {
        save_skill(
            &self.inner.runtime.skills_dir,
            &self.inner.runtime.channels_dir,
            scope,
            slug,
            name,
            category,
            description,
            body,
        )
    }

    pub fn delete_skill(&self, path: &Path) -> Result<()> {
        delete_skill(path)
    }

    // -------------------------------------------------------------------------
    // Ciclo de Produção (Jobs + FileBus + DAG Dinâmico + Limpeza de Contexto)
    // -------------------------------------------------------------------------

    pub async fn create_job(&self, req: CreateJobRequest) -> Result<JobRow> {
        let channel = self.load_channel(&req.channel_slug)?;
        let manifest_path = channel.base_dir.join("channel.yaml");
        self.db()
            .sync_channel(&channel, &manifest_path.to_string_lossy())
            .await?;

        let agents = channel.load_agents()?;
        dag::validate_agent_dag(&agents)?;

        let enabled_agents: Vec<AgentDefinition> =
            agents.iter().filter(|a| a.enabled).cloned().collect();
        if enabled_agents.is_empty() {
            return Err(AppError::Config(format!(
                "Nenhum agente habilitado no canal '{}'. Configure ao menos um agente na aba Agentes.",
                channel.slug
            )));
        }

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
            .filter(|s| !s.is_empty())
            .map(ToString::to_string)
            .unwrap_or_else(|| format!("Novo vídeo — {}", channel.name));

        let brief = req
            .brief
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string);

        let source_url = req
            .source_url
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string);

        // Persiste o snapshot da equipe de agentes deste ciclo para garantir determinismo
        let cycle_manifest_path = work_dir.join(CYCLE_MANIFEST_FILENAME);
        let cycle_manifest = AgentPipelineConfig {
            agents: enabled_agents.clone(),
        };
        std::fs::write(&cycle_manifest_path, serde_json::to_string_pretty(&cycle_manifest)?)?;

        let stage_ids: Vec<String> = enabled_agents.iter().map(|a| a.id.clone()).collect();
        let job = self
            .db()
            .create_job(
                &job_id,
                &channel.slug,
                &topic,
                brief.as_deref(),
                source_url.as_deref(),
                &work_dir.to_string_lossy(),
                &stage_ids,
            )
            .await?;

        let first_agents: Vec<String> = enabled_agents
            .iter()
            .filter(|a| a.depends_on.is_empty())
            .map(|a| a.id.clone())
            .collect();

        let (_brief_path, brief_bytes) = FileBus::write_initial_brief(
            &work_dir,
            &job_id,
            &channel,
            &topic,
            brief.as_deref(),
            source_url.as_deref(),
            &first_agents,
        )?;

        self.emit(PipelineEvent::FileHandoff {
            job_id: job.id.clone(),
            channel_slug: channel.slug.clone(),
            from_agent: "usuario".to_string(),
            to_agents: first_agents,
            filename: BRIEF_FILENAME.to_string(),
            bytes: brief_bytes,
            timestamp: Utc::now(),
        });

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
        let work_dir = PathBuf::from(&initial_job.work_dir);
        let agents = self.load_cycle_agents(&work_dir, &channel)?;

        loop {
            let stage_rows = self.db().list_job_stages(job_id).await?;
            let mut status_map: HashMap<String, StageStatus> =
                HashMap::with_capacity(stage_rows.len());
            for row in &stage_rows {
                let stage_status = StageStatus::from_str(&row.status)?;
                status_map.insert(row.stage.clone(), stage_status);
            }

            if dag::is_agent_pipeline_complete(&agents, &status_map) {
                let _ = FileBus::package_deliverables(&work_dir);

                // Garantia obrigatória: limpar contexto de todos os agentes envolvidos ao concluir o ciclo
                self.clear_cycle_contexts_with_agents(
                    job_id,
                    &channel.slug,
                    &work_dir,
                    &agents,
                    "cycle_completed",
                )
                .await?;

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

            let ready = dag::ready_agents(&agents, &status_map);
            if ready.is_empty() {
                if dag::has_waiting_approval_map(&status_map) {
                    self.db()
                        .update_job_status(job_id, JobStatus::WaitingApproval)
                        .await?;
                    self.emit(PipelineEvent::JobStatusChanged {
                        job_id: job_id.to_string(),
                        channel_slug: channel.slug.clone(),
                        status: JobStatus::WaitingApproval.as_str().to_string(),
                        timestamp: Utc::now(),
                    });
                } else if dag::has_failed_map(&status_map) {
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

            let ready_ids: Vec<&str> = ready.iter().map(|a| a.id.as_str()).collect();
            info!(
                job_id = %job_id,
                channel = %channel.slug,
                agents = ?ready_ids,
                "Executando agente(s) pronto(s) do DAG"
            );

            let mut join_set = JoinSet::new();
            for agent in ready {
                let runner = self.clone();
                let ch = channel.clone();
                let jid = job_id.to_string();
                join_set.spawn(async move {
                    runner.execute_agent_with_guards(&jid, &ch, agent).await
                });
            }

            while let Some(res) = join_set.join_next().await {
                match res {
                    Ok(Ok(())) => {}
                    Ok(Err(err)) => {
                        warn!(job_id = %job_id, error = %err, "Agente encerrou com erro");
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
        agent_id: &str,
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

            // Garantia obrigatória: limpar contexto mesmo quando o ciclo é descartado
            self.clear_cycle_contexts(job_id, "cycle_discarded").await?;

            self.emit(PipelineEvent::JobStatusChanged {
                job_id: job_id.to_string(),
                channel_slug: job.channel_slug.clone(),
                status: JobStatus::Discarded.as_str().to_string(),
                timestamp: Utc::now(),
            });
            return self.db().get_job(job_id).await;
        }

        let approval_path = work_dir.join(format!("{agent_id}_approval.json"));
        let approval_payload = json!({
            "job_id": job_id,
            "agent_id": agent_id,
            "approved_at": Utc::now().to_rfc3339(),
            "selection": req.selection,
            "edited_content": req.edited_content,
            "chosen_topic": req.chosen_topic,
            "chosen_source_url": req.chosen_source_url,
            "note": req.note,
        });
        write_json_pretty(&approval_path, &approval_payload)?;

        if let Some(edited) = req.edited_content.as_deref() {
            if let Ok(channel) = self.load_channel(&job.channel_slug) {
                if let Ok(agents) = self.load_cycle_agents(&work_dir, &channel) {
                    if let Some(agent) = agents.iter().find(|a| a.id == agent_id) {
                        let _ = FileBus::write_bus_file_manual(&work_dir, &agent.output_file, edited);
                    }
                }
            }
        }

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

        self.db().mark_stage_approved(job_id, agent_id, None).await?;
        let stage_row = self.db().get_job_stage(job_id, agent_id).await?;
        self.emit(PipelineEvent::StageCompleted {
            job_id: job_id.to_string(),
            channel_slug: job.channel_slug,
            stage: agent_id.to_string(),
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
        agent_id: &str,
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
            let note_path = work_dir.join(format!("{agent_id}_retry_note.txt"));
            std::fs::write(&note_path, note)?;
        }

        self.db().reset_stage_for_retry(job_id, agent_id).await?;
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

    /// Limpa explicitamente todos os contextos dos agentes envolvidos em um ciclo.
    pub async fn clear_cycle_contexts(
        &self,
        job_id: &str,
        reason: &str,
    ) -> Result<CycleContextCleanupReport> {
        let job = self.db().get_job(job_id).await?;
        let work_dir = PathBuf::from(&job.work_dir);
        let agents = match self.load_channel(&job.channel_slug) {
            Ok(ch) => self.load_cycle_agents(&work_dir, &ch).unwrap_or_default(),
            Err(_) => Vec::new(),
        };
        self.clear_cycle_contexts_with_agents(job_id, &job.channel_slug, &work_dir, &agents, reason)
            .await
    }

    async fn clear_cycle_contexts_with_agents(
        &self,
        job_id: &str,
        channel_slug: &str,
        work_dir: &Path,
        agents: &[AgentDefinition],
        reason: &str,
    ) -> Result<CycleContextCleanupReport> {
        let involved: Vec<(String, String)> = agents
            .iter()
            .map(|a| (a.id.clone(), a.name.clone()))
            .collect();

        let report = self
            .inner
            .context_manager
            .clear_cycle_contexts(work_dir, job_id, channel_slug, &involved, reason)
            .await?;

        self.db()
            .mark_job_context_cleared(job_id, &report.cleared_at)
            .await?;

        let cleared_ids: Vec<String> = report
            .agents_cleared
            .iter()
            .map(|a| a.agent_id.clone())
            .collect();

        info!(
            job_id = %job_id,
            channel = %channel_slug,
            cleared_count = cleared_ids.len(),
            reason = %reason,
            "Contextos dos agentes limpos com sucesso ao fim do ciclo"
        );

        self.emit(PipelineEvent::CycleContextCleared {
            job_id: job_id.to_string(),
            channel_slug: channel_slug.to_string(),
            cleared_agents: cleared_ids,
            reason: reason.to_string(),
            timestamp: Utc::now(),
        });

        Ok(report)
    }

    pub async fn update_bus_file(
        &self,
        job_id: &str,
        filename: &str,
        content: &str,
    ) -> Result<PathBuf> {
        let job = self.db().get_job(job_id).await?;
        let work_dir = PathBuf::from(&job.work_dir);
        FileBus::write_bus_file_manual(&work_dir, filename, content)
    }

    pub async fn consolidate_pitfall(
        &self,
        channel_slug: &str,
        feedback: &str,
    ) -> Result<AddPitfallResponse> {
        let trimmed_feedback = feedback.trim();
        if trimmed_feedback.is_empty() {
            return Err(AppError::BadRequest(
                "Feedback para regra do canal não pode ser vazio".into(),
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
                model: channel.effective_default_model(),
                system_cached_prefix: "Você é um editor de diretrizes editoriais. Destile o feedback humano em UMA ÚNICA regra curta, clara e acionável (máximo 160 caracteres, sem marcador de lista, sem aspas). Se repetir uma regra existente, refine-a sem duplicar.".to_string(),
                user_message: format!(
                    "Canal: {} ({})\n\nRegras existentes:\n{}\n\nNovo feedback:\n{}\n\nResponda apenas com a regra consolidada em uma linha.",
                    channel.name, channel.slug, existing_list, trimmed_feedback
                ),
                images: Vec::new(),
                max_tokens: 180,
                temperature: Some(0.2),
                session_id: Some(format!("pitfall_{}", Uuid::new_v4().simple())),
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
            let fallback_path = work_dir.join("bus").join(format!("{}.md", st.stage));
            let path = st
                .artifact_path
                .as_deref()
                .map(PathBuf::from)
                .unwrap_or(fallback_path);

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

        let bus_files = FileBus::list_bus_files(&work_dir).unwrap_or_default();
        let handoff_log = FileBus::read_handoff_log(&work_dir).unwrap_or_default();
        let active_contexts = self
            .inner
            .context_manager
            .list_active_for_cycle(&work_dir, job_id)
            .await;
        let context_cleanup = AgentContextManager::read_cleanup_report(&work_dir);

        Ok(JobDetailResponse {
            job,
            stages,
            cost_breakdown,
            artifacts,
            bus_files,
            handoff_log,
            active_contexts,
            context_cleanup,
        })
    }

    // -------------------------------------------------------------------------
    // Execução Individual de Agente (Budget Guard + Retries + FileBus + Contexto)
    // -------------------------------------------------------------------------

    fn load_cycle_agents(&self, work_dir: &Path, channel: &ChannelConfig) -> Result<Vec<AgentDefinition>> {
        let manifest_path = work_dir.join(CYCLE_MANIFEST_FILENAME);
        if manifest_path.is_file() {
            if let Ok(raw) = std::fs::read_to_string(&manifest_path) {
                if let Ok(cfg) = serde_json::from_str::<AgentPipelineConfig>(&raw) {
                    if !cfg.agents.is_empty() {
                        return Ok(cfg.agents);
                    }
                }
            }
        }
        channel.load_agents()
    }

    async fn execute_agent_with_guards(
        &self,
        job_id: &str,
        channel: &ChannelConfig,
        agent: AgentDefinition,
    ) -> Result<()> {
        // 1. Budget Circuit Breaker before paid agents
        if agent.kind.is_paid() {
            let job_spent = self.db().get_job_total_cost(job_id).await?;
            if job_spent >= channel.max_job_cost_usd {
                let reason = format!(
                    "Budget Circuit Breaker: custo do ciclo (${job_spent:.4}) atingiu o limite máximo (${:.4}). Aprove manualmente ou descarte.",
                    channel.max_job_cost_usd
                );
                warn!(
                    job_id = %job_id,
                    agent = %agent.id,
                    spent = job_spent,
                    limit = channel.max_job_cost_usd,
                    "Budget circuit breaker acionado (escopo: job)"
                );
                self.emit(PipelineEvent::BudgetExceeded {
                    job_id: job_id.to_string(),
                    channel_slug: channel.slug.clone(),
                    stage: agent.id.clone(),
                    scope: "job".to_string(),
                    spent_usd: job_spent,
                    limit_usd: channel.max_job_cost_usd,
                    timestamp: Utc::now(),
                });
                self.db()
                    .mark_stage_waiting_approval(job_id, &agent.id, None, Some(&reason))
                    .await?;
                self.emit(PipelineEvent::StageWaitingApproval {
                    job_id: job_id.to_string(),
                    channel_slug: channel.slug.clone(),
                    stage: agent.id.clone(),
                    reason,
                    artifact_path: None,
                    timestamp: Utc::now(),
                });
                return Ok(());
            }

            let daily_spent = self.db().get_channel_daily_cost(&channel.slug).await?;
            if daily_spent >= channel.daily_budget_usd {
                let reason = format!(
                    "Budget Circuit Breaker: gasto diário do canal '{}' (${daily_spent:.4}) atingiu o teto diário (${:.4}). Aprove manualmente ou aguarde.",
                    channel.slug, channel.daily_budget_usd
                );
                warn!(
                    job_id = %job_id,
                    agent = %agent.id,
                    spent = daily_spent,
                    limit = channel.daily_budget_usd,
                    "Budget circuit breaker acionado (escopo: channel_daily)"
                );
                self.emit(PipelineEvent::BudgetExceeded {
                    job_id: job_id.to_string(),
                    channel_slug: channel.slug.clone(),
                    stage: agent.id.clone(),
                    scope: "channel_daily".to_string(),
                    spent_usd: daily_spent,
                    limit_usd: channel.daily_budget_usd,
                    timestamp: Utc::now(),
                });
                self.db()
                    .mark_stage_waiting_approval(job_id, &agent.id, None, Some(&reason))
                    .await?;
                self.emit(PipelineEvent::StageWaitingApproval {
                    job_id: job_id.to_string(),
                    channel_slug: channel.slug.clone(),
                    stage: agent.id.clone(),
                    reason,
                    artifact_path: None,
                    timestamp: Utc::now(),
                });
                return Ok(());
            }
        }

        // 2. Retries with exponential backoff
        let mut last_err: Option<AppError> = None;
        let mut artifact_path: Option<PathBuf> = None;

        for retry_idx in 0..=MAX_STAGE_RETRIES {
            let attempt = self.db().mark_stage_running(job_id, &agent.id).await?;
            self.emit(PipelineEvent::StageStarted {
                job_id: job_id.to_string(),
                channel_slug: channel.slug.clone(),
                stage: agent.id.clone(),
                attempt,
                timestamp: Utc::now(),
            });

            let job = self.db().get_job(job_id).await?;
            match self.run_agent_logic(&job, channel, &agent).await {
                Ok(path) => {
                    artifact_path = Some(path);
                    last_err = None;
                    break;
                }
                Err(err) => {
                    let retryable = is_retryable_error(&err);
                    warn!(
                        job_id = %job_id,
                        agent = %agent.id,
                        attempt = attempt,
                        retryable = retryable,
                        error = %err,
                        "Falha na execução do agente"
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
                .mark_stage_failed(job_id, &agent.id, &err_msg)
                .await?;
            self.emit(PipelineEvent::StageFailed {
                job_id: job_id.to_string(),
                channel_slug: channel.slug.clone(),
                stage: agent.id.clone(),
                error: err_msg,
                timestamp: Utc::now(),
            });
            return Err(err);
        }

        let artifact_str = artifact_path.map(|p| p.to_string_lossy().to_string());

        // 3. Checkpoint pause vs automatic approval
        if agent.requires_approval {
            let reason = format!(
                "Aguardando aprovação humana do arquivo '{}' ({})",
                agent.output_file, agent.name
            );
            self.db()
                .mark_stage_waiting_approval(
                    job_id,
                    &agent.id,
                    artifact_str.as_deref(),
                    Some(&reason),
                )
                .await?;
            self.emit(PipelineEvent::StageWaitingApproval {
                job_id: job_id.to_string(),
                channel_slug: channel.slug.clone(),
                stage: agent.id.clone(),
                reason,
                artifact_path: artifact_str,
                timestamp: Utc::now(),
            });
        } else {
            self.db()
                .mark_stage_approved(job_id, &agent.id, artifact_str.as_deref())
                .await?;
            self.emit(PipelineEvent::StageCompleted {
                job_id: job_id.to_string(),
                channel_slug: channel.slug.clone(),
                stage: agent.id.clone(),
                artifact_path: artifact_str,
                timestamp: Utc::now(),
            });
        }

        Ok(())
    }

    async fn run_agent_logic(
        &self,
        job: &JobRow,
        channel: &ChannelConfig,
        agent: &AgentDefinition,
    ) -> Result<PathBuf> {
        let work_dir = PathBuf::from(&job.work_dir);
        std::fs::create_dir_all(&work_dir)?;

        // 1. Strict Skills Allowlist
        let catalog = self.list_skills(Some(&channel.slug))?;
        let allowed_skills = resolve_allowed_skills(&agent.allowed_skills, &catalog);
        let allowed_skill_ids: Vec<String> =
            allowed_skills.iter().map(|(def, _)| def.id.clone()).collect();

        // 2. Exclusive file-based communication inputs from `bus/`
        let input_files = FileBus::read_agent_inputs(&work_dir, agent)?;
        let loaded_filenames: Vec<String> =
            input_files.iter().map(|f| f.filename.clone()).collect();

        // 3. Isolated per-cycle context session
        let session_id = self
            .inner
            .context_manager
            .begin_agent_session(
                &work_dir,
                &job.id,
                &channel.slug,
                &agent.id,
                &agent.name,
                &allowed_skill_ids,
                &loaded_filenames,
                agent.kind.as_str(),
            )
            .await?;

        let retry_note = read_retry_note(&work_dir, &agent.id);
        let model_to_use = agent
            .model
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string)
            .unwrap_or_else(|| channel.effective_default_model());

        match agent.kind {
            AgentKind::Llm => {
                let history = if agent.depends_on.is_empty() {
                    Some(self.db().list_topic_history(&channel.slug, 20).await?)
                } else {
                    None
                };

                let compiled = compile_agent_prompt(
                    channel,
                    agent,
                    &allowed_skills,
                    &input_files,
                    history.as_deref(),
                    retry_note.as_deref(),
                )?;

                let synthetic = build_generic_synthetic_output(
                    channel,
                    job,
                    agent,
                    &allowed_skill_ids,
                    &input_files,
                );

                let resp = self
                    .complete_llm_agent(
                        job,
                        channel,
                        agent,
                        &model_to_use,
                        &compiled,
                        Vec::new(),
                        Some(session_id),
                        &synthetic,
                    )
                    .await?;

                self.inner
                    .context_manager
                    .record_exchange(
                        &work_dir,
                        &job.id,
                        &agent.id,
                        compiled.system_cached_prefix.len(),
                        compiled.user_message.len(),
                        resp.text.len(),
                    )
                    .await?;

                let (out_path, bytes) = FileBus::write_agent_output(
                    &work_dir,
                    &job.id,
                    &channel.slug,
                    agent,
                    &resp.text,
                    &allowed_skill_ids,
                    Some(&resp.model),
                    Some(&resp.provider),
                )?;

                self.emit(PipelineEvent::FileHandoff {
                    job_id: job.id.clone(),
                    channel_slug: channel.slug.clone(),
                    from_agent: agent.id.clone(),
                    to_agents: agent.handoff_to.clone(),
                    filename: agent.output_file.clone(),
                    bytes,
                    timestamp: Utc::now(),
                });

                Ok(out_path)
            }

            AgentKind::WebIngest => {
                let target_url = job
                    .source_url
                    .clone()
                    .or_else(|| extract_first_url_from_inputs(&input_files));

                let body = if let Some(ref url) = target_url {
                    if self.dry_run {
                        self.record_and_emit_usage(NewUsageEntry {
                            job_id: job.id.clone(),
                            channel_slug: channel.slug.clone(),
                            stage: agent.id.clone(),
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
                            "# Conteúdo Coletado (Dry-Run)\n\n- **Fonte:** {url}\n- **Tema:** {}\n\nResumo simulado da página fonte pronto para leitura do próximo agente.\n",
                            job.topic
                        )
                    } else {
                        let endpoint_override = if channel.ingestion.firecrawl_url.trim().is_empty()
                        {
                            None
                        } else {
                            Some(channel.ingestion.firecrawl_url.as_str())
                        };
                        let scraped = self
                            .clients()
                            .firecrawl
                            .scrape(
                                endpoint_override,
                                url,
                                channel.ingestion.firecrawl_max_age_ms,
                            )
                            .await?;
                        self.record_and_emit_usage(NewUsageEntry {
                            job_id: job.id.clone(),
                            channel_slug: channel.slug.clone(),
                            stage: agent.id.clone(),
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
                            "# Fonte Coletada via Firecrawl\n\n- **URL:** {}\n- **Título:** {}\n\n{}\n",
                            scraped.url,
                            scraped.title.as_deref().unwrap_or("(sem título)"),
                            scraped.markdown
                        )
                    }
                } else {
                    format!(
                        "# Coleta Web — {}\n\nNenhuma URL foi fornecida no briefing; encaminhando contexto disponível dos arquivos de entrada ({}).\n",
                        job.topic,
                        loaded_filenames.join(", ")
                    )
                };

                self.inner
                    .context_manager
                    .record_exchange(&work_dir, &job.id, &agent.id, 0, 0, body.len())
                    .await?;

                let (out_path, bytes) = FileBus::write_agent_output(
                    &work_dir,
                    &job.id,
                    &channel.slug,
                    agent,
                    &body,
                    &allowed_skill_ids,
                    None,
                    Some("firecrawl"),
                )?;

                self.emit(PipelineEvent::FileHandoff {
                    job_id: job.id.clone(),
                    channel_slug: channel.slug.clone(),
                    from_agent: agent.id.clone(),
                    to_agents: agent.handoff_to.clone(),
                    filename: agent.output_file.clone(),
                    bytes,
                    timestamp: Utc::now(),
                });

                Ok(out_path)
            }

            AgentKind::AudioTts => {
                let script_text = pick_script_text_from_inputs(&input_files, &job.topic);
                let metrics = count_script_metrics(&script_text, channel.wpm_target);
                let audio_dir = work_dir.join("audio");
                std::fs::create_dir_all(&audio_dir)?;
                let preview_path = audio_dir.join("preview.mp3");
                let normalized_path = audio_dir.join("master_loudnorm.wav");

                let mut scene_files = Vec::new();
                let mut total_chars = 0usize;
                let mut total_cost = 0.0f64;

                if !self.dry_run && self.clients().elevenlabs.is_configured() {
                    if channel.audio.voice_id.trim().is_empty() {
                        return Err(AppError::Config(
                            "voice_id do canal não configurado em channel.yaml".into(),
                        ));
                    }
                    for (idx, block) in metrics.blocks.iter().enumerate() {
                        let tts = self
                            .clients()
                            .elevenlabs
                            .synthesize_with_timestamps(&channel.audio.voice_id, block, None)
                            .await?;
                        let scene_path = audio_dir.join(format!("scene_{:03}.mp3", idx + 1));
                        std::fs::write(&scene_path, &tts.audio_bytes)?;
                        if idx == 0 {
                            std::fs::write(&preview_path, &tts.audio_bytes)?;
                        }
                        total_chars += tts.characters;
                        total_cost += tts.estimated_cost_usd;

                        self.record_and_emit_usage(NewUsageEntry {
                            job_id: job.id.clone(),
                            channel_slug: channel.slug.clone(),
                            stage: agent.id.clone(),
                            provider: "elevenlabs".to_string(),
                            model_or_endpoint: format!("tts_scene_{:03}", idx + 1),
                            input_tokens: 0,
                            cached_tokens: 0,
                            output_tokens: 0,
                            units: tts.characters as f64,
                            cost_usd: tts.estimated_cost_usd,
                        })
                        .await?;
                        scene_files.push(scene_path);
                    }
                    if !scene_files.is_empty() {
                        let raw_master = audio_dir.join("master_raw.mp3");
                        concat_audio_files(&scene_files, &raw_master).await?;
                        let _ = normalize_loudnorm_two_pass(
                            &raw_master,
                            &normalized_path,
                            channel.audio.target_lufs,
                        )
                        .await?;
                    }
                } else if self.dry_run {
                    for (idx, block) in metrics.blocks.iter().enumerate() {
                        total_chars += block.chars().count();
                        let scene_path = audio_dir.join(format!("scene_{:03}.mp3", idx + 1));
                        std::fs::write(&scene_path, format!("DRY_RUN_AUDIO_{:03}", idx + 1))?;
                        scene_files.push(scene_path);
                    }
                    std::fs::write(&preview_path, b"DRY_RUN_PREVIEW_MP3")?;
                    std::fs::write(&normalized_path, b"DRY_RUN_LOUDNORM_MASTER")?;
                    self.record_and_emit_usage(NewUsageEntry {
                        job_id: job.id.clone(),
                        channel_slug: channel.slug.clone(),
                        stage: agent.id.clone(),
                        provider: "dry_run".to_string(),
                        model_or_endpoint: "elevenlabs_tts".to_string(),
                        input_tokens: 0,
                        cached_tokens: 0,
                        output_tokens: 0,
                        units: total_chars as f64,
                        cost_usd: 0.0,
                    })
                    .await?;
                } else {
                    return Err(AppError::Config(
                        "ELEVENLABS_API_KEY não configurada para geração de áudio (ou ative Dry-Run)".into(),
                    ));
                }

                let body = format!(
                    "# Manifesto de Áudio — {}\n\n\
                     - **Blocos narrados:** {}\n\
                     - **Palavras contadas:** {}\n\
                     - **Duração estimada:** {:.1}s ({} WPM)\n\
                     - **Caracteres sintetizados:** {}\n\
                     - **Custo estimado:** ${:.4}\n\
                     - **Prévia:** `{}`\n\
                     - **Áudio Master:** `{}`\n",
                    job.topic,
                    scene_files.len(),
                    metrics.word_count,
                    metrics.estimated_duration_secs,
                    metrics.wpm_target,
                    total_chars,
                    total_cost,
                    preview_path.to_string_lossy(),
                    normalized_path.to_string_lossy()
                );

                self.inner
                    .context_manager
                    .record_exchange(&work_dir, &job.id, &agent.id, 0, script_text.len(), body.len())
                    .await?;

                let (out_path, bytes) = FileBus::write_agent_output(
                    &work_dir,
                    &job.id,
                    &channel.slug,
                    agent,
                    &body,
                    &allowed_skill_ids,
                    None,
                    Some(if self.dry_run { "dry_run" } else { "elevenlabs" }),
                )?;

                self.emit(PipelineEvent::FileHandoff {
                    job_id: job.id.clone(),
                    channel_slug: channel.slug.clone(),
                    from_agent: agent.id.clone(),
                    to_agents: agent.handoff_to.clone(),
                    filename: agent.output_file.clone(),
                    bytes,
                    timestamp: Utc::now(),
                });

                Ok(out_path)
            }

            AgentKind::Thumbnail => {
                let overlay = pick_headline_from_inputs(&input_files, &job.topic);
                let opts = ThumbOptions {
                    overlay_text: Some(overlay.clone()),
                    badge_text: Some(channel.name.to_uppercase()),
                    ..Default::default()
                };
                let wd = work_dir.clone();
                let thumb_out = tokio::task::spawn_blocking(move || generate_thumbnail(&wd, &opts))
                    .await
                    .map_err(|e| AppError::Worker {
                        worker: "thumb_native".to_string(),
                        message: format!("Falha na task thumb_native: {e}"),
                    })??;

                let body = format!(
                    "# Thumbnail Gerada — {}\n\n\
                     - **Texto de capa:** {}\n\
                     - **Arquivos gerados:**\n{}\n",
                    job.topic,
                    overlay,
                    thumb_out
                        .artifacts
                        .iter()
                        .map(|a| format!("  - `{a}`"))
                        .collect::<Vec<_>>()
                        .join("\n")
                );

                self.inner
                    .context_manager
                    .record_exchange(&work_dir, &job.id, &agent.id, 0, 0, body.len())
                    .await?;

                let (out_path, bytes) = FileBus::write_agent_output(
                    &work_dir,
                    &job.id,
                    &channel.slug,
                    agent,
                    &body,
                    &allowed_skill_ids,
                    None,
                    Some("thumb_native"),
                )?;

                self.emit(PipelineEvent::FileHandoff {
                    job_id: job.id.clone(),
                    channel_slug: channel.slug.clone(),
                    from_agent: agent.id.clone(),
                    to_agents: agent.handoff_to.clone(),
                    filename: agent.output_file.clone(),
                    bytes,
                    timestamp: Utc::now(),
                });

                Ok(out_path)
            }

            AgentKind::VideoRender => {
                let wd = work_dir.clone();
                let flow_out = tokio::task::spawn_blocking(move || {
                    generate_flow_manifest(&wd, &FlowOptions::default())
                })
                .await
                .map_err(|e| AppError::Worker {
                    worker: "flow_native".to_string(),
                    message: format!("Falha na task flow_native: {e}"),
                })??;

                let render_out = run_blender_render(
                    &work_dir,
                    &BlenderOptions {
                        mode: RenderProfile::Final,
                        blend_file: None,
                        fps: 24,
                    },
                )
                .await?;

                let master_audio = work_dir.join("audio").join("master_loudnorm.wav");
                let rendered_video = render_out
                    .artifacts
                    .iter()
                    .map(PathBuf::from)
                    .find(|p| is_video_path(p) && is_non_empty_file(p));

                let mut final_video = rendered_video
                    .clone()
                    .unwrap_or_else(|| work_dir.join("renders").join("final").join("final_video.mp4"));

                if !self.dry_run {
                    if let (Some(v), true) = (&rendered_video, is_non_empty_file(&master_audio)) {
                        let muxed = work_dir.join("renders").join("final").join("final_muxed.mp4");
                        mux_video_and_audio(v, &master_audio, &muxed).await?;
                        final_video = muxed;
                    }
                } else {
                    if let Some(parent) = final_video.parent() {
                        std::fs::create_dir_all(parent)?;
                    }
                    if !final_video.exists() {
                        std::fs::write(&final_video, b"DRY_RUN_FINAL_VIDEO_MP4")?;
                    }
                }

                let body = format!(
                    "# Plano & Renderização Final — {}\n\n\
                     - **Manifesto de cenas:** `{}`\n\
                     - **Saída de vídeo:** `{}`\n\
                     - **Artefatos do render:**\n{}\n",
                    job.topic,
                    flow_out.artifacts.first().map(String::as_str).unwrap_or("-"),
                    final_video.to_string_lossy(),
                    render_out
                        .artifacts
                        .iter()
                        .map(|a| format!("  - `{a}`"))
                        .collect::<Vec<_>>()
                        .join("\n")
                );

                self.inner
                    .context_manager
                    .record_exchange(&work_dir, &job.id, &agent.id, 0, 0, body.len())
                    .await?;

                let (out_path, bytes) = FileBus::write_agent_output(
                    &work_dir,
                    &job.id,
                    &channel.slug,
                    agent,
                    &body,
                    &allowed_skill_ids,
                    None,
                    Some("video_render"),
                )?;

                self.emit(PipelineEvent::FileHandoff {
                    job_id: job.id.clone(),
                    channel_slug: channel.slug.clone(),
                    from_agent: agent.id.clone(),
                    to_agents: agent.handoff_to.clone(),
                    filename: agent.output_file.clone(),
                    bytes,
                    timestamp: Utc::now(),
                });

                Ok(out_path)
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    async fn complete_llm_agent(
        &self,
        job: &JobRow,
        channel: &ChannelConfig,
        agent: &AgentDefinition,
        model: &str,
        compiled: &CompiledPrompt,
        images: Vec<VisionImage>,
        session_id: Option<String>,
        dry_run_response: &str,
    ) -> Result<LlmResponse> {
        if !self.dry_run && self.clients().llm.is_configured() {
            let req = LlmRequest {
                model: model.to_string(),
                system_cached_prefix: compiled.system_cached_prefix.clone(),
                user_message: compiled.user_message.clone(),
                images,
                max_tokens: agent.max_tokens.max(256),
                temperature: agent.temperature,
                session_id,
            };
            let resp = self.clients().llm.complete(&req).await?;
            self.record_and_emit_usage(NewUsageEntry {
                job_id: job.id.clone(),
                channel_slug: channel.slug.clone(),
                stage: agent.id.clone(),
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
                stage: agent.id.clone(),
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
                "Nenhum provedor LLM configurado para executar o agente '{}' (modelo '{}'). Configure uma chave na aba Integrações ou ative Dry-Run.",
                agent.name, model
            )))
        }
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

fn build_generic_synthetic_output(
    channel: &ChannelConfig,
    job: &JobRow,
    agent: &AgentDefinition,
    allowed_skills: &[String],
    input_files: &[BusInputFile],
) -> String {
    let skills_txt = if allowed_skills.is_empty() {
        "nenhuma skill vinculada".to_string()
    } else {
        allowed_skills.join(", ")
    };
    let inputs_txt = if input_files.is_empty() {
        "nenhum arquivo de entrada".to_string()
    } else {
        input_files
            .iter()
            .map(|f| f.filename.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    };

    if agent.id.contains("roteir") || agent.output_file.contains("roteiro") {
        format!(
            "# Roteiro — {}\n\n\
             > Canal: {} | Skills aplicadas: {} | Lido de: {}\n\n\
             [CENA 01 - Gancho Inicial]\n\
             Imagine descobrir em poucos segundos por que '{}' muda completamente a forma como entendemos esse tema. Vamos direto ao ponto principal sem rodeios.\n\n\
             [CENA 02 - Desenvolvimento Principal]\n\
             Ao analisar os dados levantados para o canal {}, fica claro como cada etapa se conecta de maneira prática e envolvente.\n\n\
             [CENA 03 - Conclusão]\n\
             Com esses pontos organizados, fechamos a narrativa com clareza para o público aplicar ou refletir sobre o próximo passo.\n",
            job.topic, channel.name, skills_txt, inputs_txt, job.topic, channel.name
        )
    } else {
        format!(
            "# {} — {}\n\n\
             - **Canal:** {} (`{}`)\n\
             - **Agente:** {} (`{}`)\n\
             - **Arquivos lidos (`bus/`):** {}\n\
             - **Skills autorizadas aplicadas:** {}\n\n\
             ## Entrega Estruturada\n\n\
             Conteúdo gerado em modo Dry-Run para o tema **{}**, seguindo as instruções configuradas do agente.\n",
            agent.name,
            job.topic,
            channel.name,
            channel.slug,
            agent.name,
            agent.id,
            inputs_txt,
            skills_txt,
            job.topic
        )
    }
}

fn extract_first_url_from_inputs(inputs: &[BusInputFile]) -> Option<String> {
    for f in inputs {
        for word in f.content.split_whitespace() {
            let trimmed = word.trim_matches(|c: char| matches!(c, '(' | ')' | '[' | ']' | '<' | '>' | '"' | '\'' | ','));
            if trimmed.starts_with("https://") || trimmed.starts_with("http://") {
                return Some(trimmed.to_string());
            }
        }
    }
    None
}

fn pick_script_text_from_inputs(inputs: &[BusInputFile], fallback_topic: &str) -> String {
    if let Some(script) = inputs
        .iter()
        .find(|f| f.filename != BRIEF_FILENAME && !f.content.trim().is_empty())
    {
        return script.content.clone();
    }
    if let Some(first) = inputs.iter().find(|f| !f.content.trim().is_empty()) {
        return first.content.clone();
    }
    format!("[CENA 01]\nApresentação sobre {fallback_topic}.")
}

fn pick_headline_from_inputs(inputs: &[BusInputFile], fallback_topic: &str) -> String {
    for f in inputs {
        if f.filename != BRIEF_FILENAME {
            for line in f.content.lines() {
                let clean = line.trim().trim_start_matches(['#', '-', '*', ' ']).trim();
                if clean.len() >= 4 && clean.len() <= 48 {
                    return clean.to_string();
                }
            }
        }
    }
    fallback_topic
        .chars()
        .take(36)
        .collect::<String>()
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

fn read_retry_note(work_dir: &Path, agent_id: &str) -> Option<String> {
    let path = work_dir.join(format!("{agent_id}_retry_note.txt"));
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

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    async fn setup_generic_runner() -> (TempDir, PipelineRunner) {
        let tmp = TempDir::new().unwrap();
        let channels_dir = tmp.path().join("channels");
        let skills_dir = tmp.path().join("skills");
        let jobs_dir = tmp.path().join("jobs");
        std::fs::create_dir_all(&channels_dir).unwrap();
        std::fs::create_dir_all(&skills_dir).unwrap();
        std::fs::create_dir_all(&jobs_dir).unwrap();

        let mut runtime = RuntimeConfig::from_env();
        runtime.channels_dir = channels_dir;
        runtime.skills_dir = skills_dir;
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

        // Criar skills globais e por canal
        runner
            .save_skill(
                &SkillScope::Global,
                "pesquisa-estruturada",
                "Pesquisa Estruturada",
                "pesquisa",
                "Organiza dados",
                "Organize o briefing em tópicos verificáveis.",
            )
            .unwrap();
        runner
            .save_skill(
                &SkillScope::Global,
                "roteiro-alta-retencao",
                "Roteiro Alta Retenção",
                "roteiro",
                "Escreve roteiro",
                "Use gancho forte nos primeiros 15s.",
            )
            .unwrap();
        runner
            .save_skill(
                &SkillScope::Global,
                "seo-youtube",
                "SEO YouTube",
                "seo",
                "Metadados",
                "Crie 3 títulos e tags.",
            )
            .unwrap();

        runner
            .create_channel(CreateChannelInput {
                name: "Canal Tech Didático".into(),
                slug: Some("tech-didatico".into()),
                description: Some("Explicações visuais sobre computação e ciência.".into()),
                language: Some("pt-BR".into()),
                daily_budget_usd: Some(15.0),
                max_job_cost_usd: Some(4.5),
                default_model: Some("claude-sonnet-4-6".into()),
            })
            .await
            .unwrap();

        (tmp, runner)
    }

    #[tokio::test]
    async fn full_cycle_communicates_via_files_enforces_skill_access_and_clears_context() {
        let (_tmp, runner) = setup_generic_runner().await;
        let mut rx = runner.subscribe_events();

        // Criar canal customizado com skill exclusiva para um único agente
        runner
            .save_skill(
                &SkillScope::Channel("tech-didatico".into()),
                "segredo-visual",
                "Direção Visual Minimalista",
                "visual",
                "Guia visual exclusivo",
                "Use paleta minimalista de alto contraste.",
            )
            .unwrap();

        let mut agents = runner.list_channel_agents("tech-didatico").unwrap();
        assert_eq!(agents.len(), 4);
        // Dar acesso à skill `segredo-visual` SOMENTE ao diretor_visual
        agents[2].allowed_skills = vec!["channel:tech-didatico:segredo-visual".into()];
        runner.save_channel_agents("tech-didatico", &agents).unwrap();

        // Iniciar Ciclo 1
        let job = runner
            .create_job(CreateJobRequest {
                channel_slug: "tech-didatico".into(),
                topic: Some("Como funciona uma CPU moderna".into()),
                brief: Some("Explicar ciclos de clock e pipeline de instruções.".into()),
                source_url: None,
                auto_run: Some(false),
            })
            .await
            .unwrap();

        assert_eq!(job.context_cleared, 0);

        // Executa pesquisador -> roteirista (pausa no checkpoint `roteirista`)
        let job = runner.run_job(&job.id).await.unwrap();
        assert_eq!(job.status, "waiting_approval");
        assert_eq!(job.context_cleared, 0);

        // Durante o ciclo ativo, sessões existem em memória e em disco
        let work_dir = PathBuf::from(&job.work_dir);
        assert!(work_dir.join("sessions/pesquisador.context.json").is_file());
        assert!(work_dir.join("sessions/roteirista.context.json").is_file());
        assert_eq!(
            runner.context_manager().active_count_for_cycle(&job.id).await,
            2
        );

        // Validar estrita isolação de skills gravada no envelope dos arquivos `bus/`
        let detail_mid = runner.get_job_detail(&job.id).await.unwrap();
        let pesquisa_bus = detail_mid
            .bus_files
            .iter()
            .find(|f| f.filename == "01_pesquisa.md")
            .unwrap();
        assert_eq!(pesquisa_bus.from_agent.as_deref(), Some("pesquisador"));
        assert_eq!(
            pesquisa_bus.skills_used,
            vec!["global:pesquisa-estruturada".to_string()]
        );

        // Aprovar roteiro editado -> executa diretor_visual + seo_empacotamento em paralelo -> pausa em `seo_empacotamento`
        let job = runner
            .approve_stage(
                &job.id,
                "roteirista",
                ApproveStageRequest {
                    edited_content: Some(
                        "[CENA 01]\nTexto revisado pelo operador para a CPU.\n".into(),
                    ),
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
                .get_job_stage(&job.id, "diretor_visual")
                .await
                .unwrap()
                .status,
            "approved"
        );
        assert_eq!(
            runner
                .db()
                .get_job_stage(&job.id, "seo_empacotamento")
                .await
                .unwrap()
                .status,
            "waiting_approval"
        );

        // Aprovar `seo_empacotamento` -> ciclo completo -> LIMPEZA AUTOMÁTICA GARANTIDA DE CONTEXTO!
        let job = runner
            .approve_stage(
                &job.id,
                "seo_empacotamento",
                ApproveStageRequest {
                    auto_continue: Some(true),
                    ..Default::default()
                },
            )
            .await
            .unwrap();

        assert_eq!(job.status, "completed");
        assert_eq!(job.context_cleared, 1);
        assert!(job.context_cleared_at.is_some());

        // Zero contextos ativos em memória e zero arquivos em `sessions/`
        assert_eq!(
            runner.context_manager().active_count_for_cycle(&job.id).await,
            0
        );
        let sessions_remaining = std::fs::read_dir(work_dir.join("sessions"))
            .unwrap()
            .count();
        assert_eq!(sessions_remaining, 0);

        let detail_final = runner.get_job_detail(&job.id).await.unwrap();
        let cleanup = detail_final
            .context_cleanup
            .expect("context_cleanup.json deve existir ao fim do ciclo");
        assert!(cleanup.all_contexts_clean);
        assert_eq!(cleanup.remaining_active_contexts, 0);
        assert_eq!(cleanup.remaining_session_files, 0);
        assert_eq!(cleanup.agents_cleared.len(), 4);

        // Todos os 5 arquivos no barramento (00_brief + 4 entregas)
        assert_eq!(detail_final.bus_files.len(), 5);
        let visual_file = detail_final
            .bus_files
            .iter()
            .find(|f| f.filename == "03_plano_visual.md")
            .unwrap();
        assert_eq!(
            visual_file.skills_used,
            vec!["channel:tech-didatico:segredo-visual".to_string()]
        );
        let seo_file = detail_final
            .bus_files
            .iter()
            .find(|f| f.filename == "04_seo_metadados.md")
            .unwrap();
        assert_eq!(seo_file.skills_used, vec!["global:seo-youtube".to_string()]);

        // Evento CycleContextCleared emitido
        let mut saw_clear_event = false;
        while let Ok(ev) = rx.try_recv() {
            if let PipelineEvent::CycleContextCleared { cleared_agents, .. } = ev {
                assert_eq!(cleared_agents.len(), 4);
                saw_clear_event = true;
            }
        }
        assert!(saw_clear_event);

        // Ciclo 2 no mesmo canal começa completamente isolado
        let job2 = runner
            .create_job(CreateJobRequest {
                channel_slug: "tech-didatico".into(),
                topic: Some("Como funciona memória SSD".into()),
                brief: Some("Explicar células NAND.".into()),
                source_url: None,
                auto_run: Some(false),
            })
            .await
            .unwrap();
        assert_ne!(job.id, job2.id);
        let detail2 = runner.get_job_detail(&job2.id).await.unwrap();
        assert_eq!(detail2.bus_files.len(), 1);
        assert_eq!(detail2.bus_files[0].filename, "00_brief.md");
        assert!(detail2.bus_files[0].preview.contains("memória SSD"));
        assert!(!detail2.bus_files[0].preview.contains("CPU moderna"));
    }

    #[tokio::test]
    async fn budget_circuit_breaker_pauses_paid_agent_without_executing() {
        let (_tmp, runner) = setup_generic_runner().await;
        let mut rx = runner.subscribe_events();

        let job = runner
            .create_job(CreateJobRequest {
                channel_slug: "tech-didatico".into(),
                topic: Some("Tema com orçamento estourado".into()),
                brief: None,
                source_url: None,
                auto_run: Some(false),
            })
            .await
            .unwrap();

        runner
            .db()
            .record_usage(&NewUsageEntry {
                job_id: job.id.clone(),
                channel_slug: "tech-didatico".into(),
                stage: "setup".into(),
                provider: "anthropic".into(),
                model_or_endpoint: "claude-sonnet-4-6".into(),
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

        let first_agent = runner
            .db()
            .get_job_stage(&job.id, "pesquisador")
            .await
            .unwrap();
        assert_eq!(first_agent.status, "waiting_approval");
        assert_eq!(first_agent.attempts, 0);
        assert!(first_agent
            .error_message
            .as_deref()
            .unwrap_or("")
            .contains("Budget Circuit Breaker"));

        let mut saw_budget_event = false;
        while let Ok(ev) = rx.try_recv() {
            if matches!(ev, PipelineEvent::BudgetExceeded { scope, .. } if scope == "job") {
                saw_budget_event = true;
            }
        }
        assert!(saw_budget_event);
    }

    #[tokio::test]
    async fn consolidate_pitfall_appends_and_deduplicates() {
        let (_tmp, runner) = setup_generic_runner().await;

        let resp1 = runner
            .consolidate_pitfall("tech-didatico", "- Sempre falar com linguagem clara e acessível\n")
            .await
            .unwrap();
        assert_eq!(resp1.total_rules, 1);

        let resp2 = runner
            .consolidate_pitfall("tech-didatico", "sempre falar com linguagem clara e acessível")
            .await
            .unwrap();
        assert_eq!(resp2.total_rules, 1);
    }
}
