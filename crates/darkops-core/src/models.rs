use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::fmt;
use std::path::PathBuf;
use std::str::FromStr;

use crate::error::AppError;

/// Runtime environment settings loaded from env vars / CLI flags.
#[derive(Debug, Clone)]
pub struct RuntimeConfig {
    pub db_url: String,
    pub channels_dir: PathBuf,
    pub skills_dir: PathBuf,
    pub jobs_dir: PathBuf,
    pub host: String,
    pub port: u16,
    pub anthropic_api_key: Option<String>,
    pub anthropic_base_url: String,
    pub openai_api_key: Option<String>,
    pub openai_base_url: String,
    pub llm_provider: Option<String>,
    pub default_model_override: Option<String>,
    pub firecrawl_api_key: Option<String>,
    pub firecrawl_url: String,
    pub monid_api_key: Option<String>,
    pub monid_base_url: String,
    pub elevenlabs_api_key: Option<String>,
    pub elevenlabs_base_url: String,
    pub oraculo_api_key: Option<String>,
    pub oraculo_base_url: String,
    pub python_bin: String,
}

impl RuntimeConfig {
    pub fn from_env() -> Self {
        let env_opt = |k: &str| {
            std::env::var(k)
                .ok()
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty())
        };

        let llm_provider = env_opt("DARKOPS_LLM_PROVIDER");
        let default_model_override = env_opt("DARKOPS_DEFAULT_MODEL");

        let (resolved_openai_key, resolved_openai_base) = match llm_provider.as_deref() {
            Some("openrouter") => (
                env_opt("OPENROUTER_API_KEY").or_else(|| env_opt("OPENAI_API_KEY")),
                env_opt("OPENAI_BASE_URL")
                    .unwrap_or_else(|| "https://openrouter.ai/api/v1".to_string()),
            ),
            Some("gemini") => (
                env_opt("GEMINI_API_KEY").or_else(|| env_opt("OPENAI_API_KEY")),
                env_opt("OPENAI_BASE_URL").unwrap_or_else(|| {
                    "https://generativelanguage.googleapis.com/v1beta/openai".to_string()
                }),
            ),
            Some("nous") => (
                env_opt("NOUS_API_KEY").or_else(|| env_opt("OPENAI_API_KEY")),
                env_opt("OPENAI_BASE_URL")
                    .unwrap_or_else(|| "https://inference-api.nousresearch.com/v1".to_string()),
            ),
            Some("hermes_server") => (
                env_opt("HERMES_API_KEY")
                    .or_else(|| env_opt("OPENAI_API_KEY"))
                    .or_else(|| Some("local-no-key".to_string())),
                env_opt("HERMES_SERVER_URL")
                    .or_else(|| env_opt("OPENAI_BASE_URL"))
                    .unwrap_or_else(|| "http://127.0.0.1:8642/v1".to_string()),
            ),
            Some("groq") => (
                env_opt("GROQ_API_KEY").or_else(|| env_opt("OPENAI_API_KEY")),
                env_opt("OPENAI_BASE_URL")
                    .unwrap_or_else(|| "https://api.groq.com/openai/v1".to_string()),
            ),
            Some("fireworks") => (
                env_opt("FIREWORKS_API_KEY").or_else(|| env_opt("OPENAI_API_KEY")),
                env_opt("OPENAI_BASE_URL")
                    .unwrap_or_else(|| "https://api.fireworks.ai/inference/v1".to_string()),
            ),
            Some("deepseek") => (
                env_opt("DEEPSEEK_API_KEY").or_else(|| env_opt("OPENAI_API_KEY")),
                env_opt("OPENAI_BASE_URL")
                    .unwrap_or_else(|| "https://api.deepseek.com/v1".to_string()),
            ),
            Some("ollama") => (
                env_opt("OLLAMA_API_KEY")
                    .or_else(|| env_opt("OPENAI_API_KEY"))
                    .or_else(|| Some("ollama".to_string())),
                env_opt("OPENAI_BASE_URL")
                    .unwrap_or_else(|| "http://127.0.0.1:11434/v1".to_string()),
            ),
            _ => (
                env_opt("OPENAI_API_KEY")
                    .or_else(|| env_opt("OPENROUTER_API_KEY"))
                    .or_else(|| env_opt("NOUS_API_KEY")),
                env_opt("OPENAI_BASE_URL")
                    .unwrap_or_else(|| "https://api.openai.com/v1".to_string()),
            ),
        };

        Self {
            db_url: env_opt("DARKOPS_DB_URL")
                .unwrap_or_else(|| "sqlite://darkops.db?mode=rwc".to_string()),
            channels_dir: PathBuf::from(
                env_opt("DARKOPS_CHANNELS_DIR").unwrap_or_else(|| "./channels".to_string()),
            ),
            skills_dir: PathBuf::from(
                env_opt("DARKOPS_SKILLS_DIR").unwrap_or_else(|| "./skills".to_string()),
            ),
            jobs_dir: PathBuf::from(
                env_opt("DARKOPS_JOBS_DIR").unwrap_or_else(|| "./jobs".to_string()),
            ),
            host: env_opt("DARKOPS_HOST").unwrap_or_else(|| "127.0.0.1".to_string()),
            port: env_opt("DARKOPS_PORT")
                .and_then(|v| v.parse().ok())
                .unwrap_or(3080),
            anthropic_api_key: env_opt("ANTHROPIC_API_KEY"),
            anthropic_base_url: env_opt("ANTHROPIC_BASE_URL")
                .unwrap_or_else(|| "https://api.anthropic.com".to_string()),
            openai_api_key: resolved_openai_key,
            openai_base_url: resolved_openai_base,
            llm_provider,
            default_model_override,
            firecrawl_api_key: env_opt("FIRECRAWL_API_KEY"),
            firecrawl_url: env_opt("FIRECRAWL_URL")
                .unwrap_or_else(|| "http://localhost:3002/v2/scrape".to_string()),
            monid_api_key: env_opt("MONID_API_KEY"),
            monid_base_url: env_opt("MONID_BASE_URL")
                .unwrap_or_else(|| "https://api.monid.ai".to_string()),
            elevenlabs_api_key: env_opt("ELEVENLABS_API_KEY"),
            elevenlabs_base_url: env_opt("ELEVENLABS_BASE_URL")
                .unwrap_or_else(|| "https://api.elevenlabs.io".to_string()),
            oraculo_api_key: env_opt("ORACULO_API_KEY"),
            oraculo_base_url: env_opt("ORACULO_BASE_URL")
                .unwrap_or_else(|| "http://localhost:8080".to_string()),
            python_bin: env_opt("DARKOPS_PYTHON_BIN").unwrap_or_else(|| "python3".to_string()),
        }
    }
}

/// Deterministic pipeline stages matching Section 5 of the DarkOps spec.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StageId {
    /// 1. Market & Ideas (Monid + Oráculo -> LLM)
    Ideation,
    /// 2. Ingest & Dossier (Firecrawl 0-token -> Sonnet [A]/[I] + CC BY-SA)
    IngestDossier,
    /// 3. Script + Risk Check (Opus w/ cache -> Rust word/WPM count -> Haiku Monetization/Risk)
    ScriptAndRisk,
    /// 4. Voice Preview (ElevenLabs 1st block preview)
    VoicePreview,
    /// 5A. Audio Master (ElevenLabs scene by scene + SFX + ffmpeg -14 LUFS)
    AudioMaster,
    /// 5B. Visuals & Thumbs (FanArt + Flow + Vision 512px + PIL PT text)
    Thumbs,
    /// 5C. Metadata (Haiku/Sonnet 3 titles, description, CC BY-SA block)
    Metadata,
    /// 6. Stills & Anim Test (Blender + HyperFrames preview renders)
    StillsPreview,
    /// 7. Final Render & Sync (Final Blender + ffmpeg muxing)
    FinalRender,
    /// 8. Delivery (Copy to G: Drive + Oráculo YouTube upload queue)
    Publish,
}

impl StageId {
    pub const ALL: &'static [StageId] = &[
        StageId::Ideation,
        StageId::IngestDossier,
        StageId::ScriptAndRisk,
        StageId::VoicePreview,
        StageId::AudioMaster,
        StageId::Thumbs,
        StageId::Metadata,
        StageId::StillsPreview,
        StageId::FinalRender,
        StageId::Publish,
    ];

    pub fn as_str(&self) -> &'static str {
        match self {
            StageId::Ideation => "ideation",
            StageId::IngestDossier => "ingest_dossier",
            StageId::ScriptAndRisk => "script_and_risk",
            StageId::VoicePreview => "voice_preview",
            StageId::AudioMaster => "audio_master",
            StageId::Thumbs => "thumbs",
            StageId::Metadata => "metadata",
            StageId::StillsPreview => "stills_preview",
            StageId::FinalRender => "final_render",
            StageId::Publish => "publish",
        }
    }

    pub fn display_name(&self) -> &'static str {
        match self {
            StageId::Ideation => "1. Market & Ideas",
            StageId::IngestDossier => "2. Ingest & Dossier",
            StageId::ScriptAndRisk => "3. Script + Risk Check",
            StageId::VoicePreview => "4. Voice Preview",
            StageId::AudioMaster => "5A. Audio Master",
            StageId::Thumbs => "5B. Visuals & Thumbs",
            StageId::Metadata => "5C. Metadata",
            StageId::StillsPreview => "6. Stills & Anim Test",
            StageId::FinalRender => "7. Final Render & Sync",
            StageId::Publish => "8. Delivery & Publish",
        }
    }

    /// Primary artifact filename persisted inside `jobs/<channel>/<job_id>/`.
    pub fn artifact_filename(&self) -> &'static str {
        match self {
            StageId::Ideation => "01_ideas.json",
            StageId::IngestDossier => "02_dossier.md",
            StageId::ScriptAndRisk => "03_script_and_risk.json",
            StageId::VoicePreview => "04_voice_preview.json",
            StageId::AudioMaster => "05a_audio_master.json",
            StageId::Thumbs => "05b_thumbs.json",
            StageId::Metadata => "05c_metadata.json",
            StageId::StillsPreview => "06_stills_preview.json",
            StageId::FinalRender => "07_final_render.json",
            StageId::Publish => "08_delivery.json",
        }
    }

    /// Whether this stage incurs paid external API costs (triggers Budget Circuit Breaker).
    pub fn is_paid(&self) -> bool {
        matches!(
            self,
            StageId::Ideation
                | StageId::IngestDossier
                | StageId::ScriptAndRisk
                | StageId::VoicePreview
                | StageId::AudioMaster
                | StageId::Thumbs
                | StageId::Metadata
        )
    }
}

impl fmt::Display for StageId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for StageId {
    type Err = AppError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_lowercase().as_str() {
            "ideation" | "market_and_ideas" | "1" => Ok(StageId::Ideation),
            "ingest_dossier" | "dossier" | "research" | "2" => Ok(StageId::IngestDossier),
            "script_and_risk" | "script" | "3" => Ok(StageId::ScriptAndRisk),
            "voice_preview" | "4" => Ok(StageId::VoicePreview),
            "audio_master" | "5a" => Ok(StageId::AudioMaster),
            "thumbs" | "visuals_and_thumbs" | "5b" => Ok(StageId::Thumbs),
            "metadata" | "5c" => Ok(StageId::Metadata),
            "stills_preview" | "stills" | "6" => Ok(StageId::StillsPreview),
            "final_render" | "render" | "7" => Ok(StageId::FinalRender),
            "publish" | "delivery" | "8" => Ok(StageId::Publish),
            other => Err(AppError::BadRequest(format!("Stage inválido: '{other}'"))),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobStatus {
    Queued,
    Running,
    WaitingApproval,
    Completed,
    Failed,
    Discarded,
}

impl JobStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            JobStatus::Queued => "queued",
            JobStatus::Running => "running",
            JobStatus::WaitingApproval => "waiting_approval",
            JobStatus::Completed => "completed",
            JobStatus::Failed => "failed",
            JobStatus::Discarded => "discarded",
        }
    }
}

impl fmt::Display for JobStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for JobStatus {
    type Err = AppError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "queued" => Ok(JobStatus::Queued),
            "running" => Ok(JobStatus::Running),
            "waiting_approval" => Ok(JobStatus::WaitingApproval),
            "completed" => Ok(JobStatus::Completed),
            "failed" => Ok(JobStatus::Failed),
            "discarded" => Ok(JobStatus::Discarded),
            other => Err(AppError::Internal(format!("JobStatus inválido: '{other}'"))),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StageStatus {
    Pending,
    Running,
    WaitingApproval,
    Approved,
    Failed,
    Skipped,
}

impl StageStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            StageStatus::Pending => "pending",
            StageStatus::Running => "running",
            StageStatus::WaitingApproval => "waiting_approval",
            StageStatus::Approved => "approved",
            StageStatus::Failed => "failed",
            StageStatus::Skipped => "skipped",
        }
    }

    pub fn is_terminal_done(&self) -> bool {
        matches!(self, StageStatus::Approved | StageStatus::Skipped)
    }
}

impl fmt::Display for StageStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for StageStatus {
    type Err = AppError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "pending" => Ok(StageStatus::Pending),
            "running" => Ok(StageStatus::Running),
            "waiting_approval" => Ok(StageStatus::WaitingApproval),
            "approved" => Ok(StageStatus::Approved),
            "failed" => Ok(StageStatus::Failed),
            "skipped" => Ok(StageStatus::Skipped),
            other => Err(AppError::Internal(format!(
                "StageStatus inválido: '{other}'"
            ))),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct ChannelRow {
    pub slug: String,
    pub name: String,
    pub config_path: String,
    pub daily_budget_usd: f64,
    pub active: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct JobRow {
    pub id: String,
    pub channel_slug: String,
    pub topic: String,
    pub brief: Option<String>,
    pub source_url: Option<String>,
    pub status: String,
    pub discard_reason: Option<String>,
    pub work_dir: String,
    pub total_cost_usd: f64,
    pub context_cleared: i64,
    pub context_cleared_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct JobStageRow {
    pub id: i64,
    pub job_id: String,
    pub stage: String,
    pub status: String,
    pub artifact_path: Option<String>,
    pub error_message: Option<String>,
    pub attempts: i64,
    pub started_at: Option<String>,
    pub finished_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct UsageLedgerRow {
    pub id: i64,
    pub job_id: String,
    pub channel_slug: String,
    pub stage: String,
    pub provider: String,
    pub model_or_endpoint: String,
    pub input_tokens: i64,
    pub cached_tokens: i64,
    pub output_tokens: i64,
    pub units: f64,
    pub cost_usd: f64,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NewUsageEntry {
    pub job_id: String,
    pub channel_slug: String,
    pub stage: String,
    pub provider: String,
    pub model_or_endpoint: String,
    pub input_tokens: i64,
    pub cached_tokens: i64,
    pub output_tokens: i64,
    pub units: f64,
    pub cost_usd: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct StageCostSummary {
    pub stage: String,
    pub provider: String,
    pub input_tokens: i64,
    pub cached_tokens: i64,
    pub output_tokens: i64,
    pub units: f64,
    pub cost_usd: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChannelOverview {
    pub slug: String,
    pub name: String,
    pub description: Option<String>,
    pub config_path: String,
    pub daily_budget_usd: f64,
    pub daily_spent_usd: f64,
    pub active: bool,
    pub agent_count: usize,
    pub default_model: Option<String>,
    pub visual_engine: Option<String>,
    pub max_job_cost_usd: Option<f64>,
    pub monid_wallet_usd: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BusFileEntry {
    pub filename: String,
    pub path: String,
    pub from_agent: Option<String>,
    pub to_agents: Vec<String>,
    pub skills_used: Vec<String>,
    pub bytes: u64,
    pub updated_at: Option<String>,
    pub preview: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HandoffLogEntry {
    pub timestamp: String,
    pub event: String,
    pub from_agent: String,
    pub to_agents: Vec<String>,
    pub filename: String,
    pub bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClearedAgentRecord {
    pub agent_id: String,
    pub agent_name: String,
    pub session_id_invalidated: String,
    pub messages_cleared: usize,
    pub temp_session_file_removed: bool,
    pub remote_session_reset: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CycleContextCleanupReport {
    pub cycle_id: String,
    pub channel_slug: String,
    pub reason: String,
    pub cleared_at: String,
    pub agents_cleared: Vec<ClearedAgentRecord>,
    pub remaining_active_contexts: usize,
    pub remaining_session_files: usize,
    pub all_contexts_clean: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActiveAgentContextSummary {
    pub agent_id: String,
    pub session_id: String,
    pub messages_count: usize,
    pub loaded_skills: Vec<String>,
    pub loaded_files: Vec<String>,
    pub status: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JobDetailResponse {
    pub job: JobRow,
    pub stages: Vec<JobStageRow>,
    pub cost_breakdown: Vec<StageCostSummary>,
    pub artifacts: Vec<ArtifactSummary>,
    pub bus_files: Vec<BusFileEntry>,
    pub handoff_log: Vec<HandoffLogEntry>,
    pub active_contexts: Vec<ActiveAgentContextSummary>,
    pub context_cleanup: Option<CycleContextCleanupReport>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ArtifactSummary {
    pub stage: String,
    pub path: String,
    pub exists: bool,
    pub preview: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateJobRequest {
    pub channel_slug: String,
    /// Optional topic; if omitted or empty, uses a generic cycle brief or discovery mode.
    pub topic: Option<String>,
    /// Optional detailed brief/instructions written to `bus/00_brief.md`.
    pub brief: Option<String>,
    pub source_url: Option<String>,
    /// If true, starts executing immediately in background. Defaults to true.
    pub auto_run: Option<bool>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ApproveStageRequest {
    /// Selected idea / thumb / title / edited script or arbitrary checkpoint decision payload.
    pub selection: Option<serde_json::Value>,
    /// Optional edited text (e.g. edited script markdown or chosen title).
    pub edited_content: Option<String>,
    /// Optional topic override when approving ideation.
    pub chosen_topic: Option<String>,
    /// Optional source URL override when approving ideation.
    pub chosen_source_url: Option<String>,
    /// Optional operator note stored alongside approval.
    pub note: Option<String>,
    /// If true, discards the job instead of approving.
    pub discard: Option<bool>,
    pub discard_reason: Option<String>,
    /// Continue DAG execution automatically after approval (default: true).
    pub auto_continue: Option<bool>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RetryStageRequest {
    /// Optional adjustment note injected on retry.
    pub note: Option<String>,
    /// Whether to automatically run the DAG after resetting the stage (default: true).
    pub auto_run: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AddPitfallRequest {
    pub feedback: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AddPitfallResponse {
    pub channel_slug: String,
    pub consolidated_rule: String,
    pub total_rules: usize,
    pub pitfalls_path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum PipelineEvent {
    JobStatusChanged {
        job_id: String,
        channel_slug: String,
        status: String,
        timestamp: DateTime<Utc>,
    },
    StageStarted {
        job_id: String,
        channel_slug: String,
        stage: String,
        attempt: i64,
        timestamp: DateTime<Utc>,
    },
    StageCompleted {
        job_id: String,
        channel_slug: String,
        stage: String,
        artifact_path: Option<String>,
        timestamp: DateTime<Utc>,
    },
    StageWaitingApproval {
        job_id: String,
        channel_slug: String,
        stage: String,
        reason: String,
        artifact_path: Option<String>,
        timestamp: DateTime<Utc>,
    },
    StageFailed {
        job_id: String,
        channel_slug: String,
        stage: String,
        error: String,
        timestamp: DateTime<Utc>,
    },
    BudgetExceeded {
        job_id: String,
        channel_slug: String,
        stage: String,
        scope: String,
        spent_usd: f64,
        limit_usd: f64,
        timestamp: DateTime<Utc>,
    },
    UsageRecorded {
        job_id: String,
        channel_slug: String,
        stage: String,
        provider: String,
        model_or_endpoint: String,
        input_tokens: i64,
        cached_tokens: i64,
        output_tokens: i64,
        cost_usd: f64,
        timestamp: DateTime<Utc>,
    },
    WorkerLog {
        job_id: String,
        stage: String,
        worker: String,
        message: String,
        timestamp: DateTime<Utc>,
    },
    FileHandoff {
        job_id: String,
        channel_slug: String,
        from_agent: String,
        to_agents: Vec<String>,
        filename: String,
        bytes: u64,
        timestamp: DateTime<Utc>,
    },
    CycleContextCleared {
        job_id: String,
        channel_slug: String,
        cleared_agents: Vec<String>,
        reason: String,
        timestamp: DateTime<Utc>,
    },
}
