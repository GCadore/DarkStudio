use std::path::{Path, PathBuf};
use std::process::Command;
use std::str::FromStr;
use std::sync::Arc;

use darkops_core::clients::Clients;
use darkops_core::config::{ChannelConfig, MAX_PITFALL_RULES};
use darkops_core::db::Database;
use darkops_core::engine::PipelineRunner;
use darkops_core::models::{
    AddPitfallResponse, ApproveStageRequest, ChannelOverview, CreateJobRequest, JobDetailResponse,
    JobRow, JobStageRow, JobStatus, PipelineEvent, RetryStageRequest, RuntimeConfig, StageId,
    StageStatus,
};
use serde_json::{json, Value};
use tokio::runtime::{Builder as RuntimeBuilder, Runtime};
use tokio::sync::broadcast;
use tracing::{info, warn};

/// Active screen in the native DarkOps Studio shell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Kanban,
    TextCheckpoint,
    MediaCheckpoint,
}

/// Five-column Kanban mapping matching the DarkOps pipeline checklist.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KanbanColumn {
    Ideia,
    Pesquisa,
    Roteiro,
    MidiaStills,
    Publicar,
}

impl KanbanColumn {
    pub const ALL: &'static [KanbanColumn] = &[
        KanbanColumn::Ideia,
        KanbanColumn::Pesquisa,
        KanbanColumn::Roteiro,
        KanbanColumn::MidiaStills,
        KanbanColumn::Publicar,
    ];

    pub fn title(&self) -> &'static str {
        match self {
            KanbanColumn::Ideia => "Ideia",
            KanbanColumn::Pesquisa => "Pesquisa",
            KanbanColumn::Roteiro => "Roteiro",
            KanbanColumn::MidiaStills => "Mídia / Stills",
            KanbanColumn::Publicar => "Publicar",
        }
    }

    pub fn subtitle(&self) -> &'static str {
        match self {
            KanbanColumn::Ideia => "ideation",
            KanbanColumn::Pesquisa => "ingest_dossier",
            KanbanColumn::Roteiro => "script_and_risk",
            KanbanColumn::MidiaStills => "voice • audio • thumbs • stills",
            KanbanColumn::Publicar => "final_render • publish",
        }
    }

    pub fn from_stage_and_status(stage: StageId, job_status: &str) -> Self {
        if job_status == JobStatus::Completed.as_str() {
            return KanbanColumn::Publicar;
        }
        match stage {
            StageId::Ideation => KanbanColumn::Ideia,
            StageId::IngestDossier => KanbanColumn::Pesquisa,
            StageId::ScriptAndRisk => KanbanColumn::Roteiro,
            StageId::VoicePreview
            | StageId::AudioMaster
            | StageId::Thumbs
            | StageId::Metadata
            | StageId::StillsPreview => KanbanColumn::MidiaStills,
            StageId::FinalRender | StageId::Publish => KanbanColumn::Publicar,
        }
    }
}

#[derive(Debug, Clone)]
pub struct JobCardItem {
    pub job: JobRow,
    pub active_stage: StageId,
    pub active_stage_status: StageStatus,
    pub column: KanbanColumn,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CitationTag {
    ArquivoOficial,
    Inferencia,
    Both,
    None,
}

#[derive(Debug, Clone)]
pub struct TaggedLine {
    pub text: String,
    pub tag: CitationTag,
}

#[derive(Debug, Clone, Default)]
pub struct TextCheckpointData {
    pub dossier_lines: Vec<TaggedLine>,
    pub script_lines: Vec<TaggedLine>,
    pub dossier_exists: bool,
    pub script_exists: bool,
    pub arquivo_count: usize,
    pub inferencia_count: usize,
    pub word_count: Option<u64>,
    pub wpm_target: Option<u64>,
    pub estimated_duration_secs: Option<f64>,
    pub monetization_status: Option<String>,
    pub license_ok: Option<bool>,
    pub risk_notes: Option<String>,
    pub policy_flags: Vec<String>,
    pub scp173_alert: bool,
}

#[derive(Debug, Clone)]
pub struct MediaCandidate {
    pub label: String,
    pub path: String,
    pub exists: bool,
    pub is_recommended: bool,
    pub dimensions: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct MediaCheckpointData {
    pub thumbs: Vec<MediaCandidate>,
    pub stills: Vec<MediaCandidate>,
    pub selected_thumb_idx: Option<usize>,
    pub selected_still_idx: Option<usize>,
    pub vision_reason: Option<String>,
    pub audio_preview_path: Option<PathBuf>,
    pub audio_preview_exists: bool,
    pub audio_preview_is_dry_run: bool,
    pub audio_voice_id: Option<String>,
    pub audio_characters: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BannerTone {
    Info,
    Success,
    Warning,
    Error,
}

#[derive(Debug, Clone)]
pub struct StatusBanner {
    pub tone: BannerTone,
    pub message: String,
}

/// Preset editorial rules for the "Virou Regra" modal.
pub const PITFALL_PRESETS: &[(&str, &str)] = &[
    (
        "Sem gore explícito",
        "Evitar termos gráficos de sangue, mutilação ou violência explícita para manter monetização verde no YouTube.",
    ),
    (
        "Citar [A] e [I]",
        "Separar rigorosamente fatos do documento original com [A] e extrapolações narrativas com [I] em todo dossiê e roteiro.",
    ),
    (
        "Bloqueio SCP-173",
        "Nunca usar a escultura Untitled 2004 (Izumi Kato) em thumbnails ou stills de SCP-173; usar releitura original CC BY-SA.",
    ),
    (
        "Thumb <= 3 palavras",
        "Manter texto da thumbnail em português com no máximo 3 palavras de alto contraste legíveis em tela mobile.",
    ),
    (
        "Ritmo <= 145 WPM",
        "Manter frases curtas com pausas dramáticas para narração natural em até 145 palavras por minuto.",
    ),
    (
        "Gancho nos 15s",
        "Abrir o roteiro direto no conflito em primeira pessoa sem saudações genéricas ou introduções lentas.",
    ),
];

/// Quick topic presets for creating a new video directly from the UI.
pub const NEW_JOB_TOPIC_PRESETS: &[(&str, Option<&str>, Option<&str>)] = &[
    ("Modo Descoberta (Etapa 1: Ideation)", None, None),
    (
        "SCP-096 — O Homem Tímido",
        Some("SCP-096 — O Homem Tímido"),
        Some("https://scp-wiki.wikidot.com/scp-096"),
    ),
    (
        "SCP-3008 — A IKEA Infinita",
        Some("SCP-3008 — A IKEA Infinita"),
        Some("https://scp-wiki.wikidot.com/scp-3008"),
    ),
    (
        "SCP-173 — A Escultura (Alerta CC BY-SA)",
        Some("SCP-173 — A Escultura"),
        Some("https://scp-wiki.wikidot.com/scp-173"),
    ),
    (
        "SCP-049 — O Médico da Peste",
        Some("SCP-049 — O Médico da Peste"),
        Some("https://scp-wiki.wikidot.com/scp-049"),
    ),
];

pub struct DarkOpsState {
    pub runtime: Arc<Runtime>,
    pub runner: Option<PipelineRunner>,
    pub dry_run: bool,
    pub screen: Screen,
    pub channels: Vec<ChannelOverview>,
    pub selected_channel: Option<String>,
    pub jobs: Vec<JobCardItem>,
    pub selected_job_id: Option<String>,
    pub selected_job_detail: Option<JobDetailResponse>,
    pub text_checkpoint: TextCheckpointData,
    pub media_checkpoint: MediaCheckpointData,
    pub monid_wallet_usd: Option<f64>,
    pub total_daily_spent_usd: f64,
    pub show_pitfall_modal: bool,
    pub pitfall_channel_slug: String,
    pub pitfall_selected_preset: usize,
    pub pitfall_existing_rules: Vec<String>,
    pub pitfall_last_result: Option<AddPitfallResponse>,
    pub show_new_job_modal: bool,
    pub new_job_channel_slug: String,
    pub new_job_topic_preset_idx: usize,
    pub status_banner: Option<StatusBanner>,
}

impl DarkOpsState {
    /// Connects directly to `darkops_core` (`Database`, `Clients`, `PipelineRunner`) without any HTTP server.
    pub fn initialize(dry_run: bool) -> Self {
        let runtime = Arc::new(
            RuntimeBuilder::new_multi_thread()
                .enable_all()
                .thread_name("darkops-core-rt")
                .build()
                .expect("falha ao inicializar runtime Tokio para darkops-ui"),
        );

        let runtime_cfg = RuntimeConfig::from_env();
        let clients = Clients::from_runtime(&runtime_cfg);
        let (event_tx, _event_rx) = broadcast::channel::<PipelineEvent>(256);

        let connect_result = runtime.block_on(Database::connect(&runtime_cfg.db_url));

        let mut state = match connect_result {
            Ok(db) => {
                let runner = PipelineRunner::new(db, runtime_cfg, clients, event_tx)
                    .with_dry_run(dry_run);
                info!(dry_run = dry_run, "DarkOps UI conectado diretamente ao darkops-core");
                Self {
                    runtime,
                    runner: Some(runner),
                    dry_run,
                    screen: Screen::Kanban,
                    channels: Vec::new(),
                    selected_channel: None,
                    jobs: Vec::new(),
                    selected_job_id: None,
                    selected_job_detail: None,
                    text_checkpoint: TextCheckpointData::default(),
                    media_checkpoint: MediaCheckpointData::default(),
                    monid_wallet_usd: None,
                    total_daily_spent_usd: 0.0,
                    show_pitfall_modal: false,
                    pitfall_channel_slug: String::new(),
                    pitfall_selected_preset: 0,
                    pitfall_existing_rules: Vec::new(),
                    pitfall_last_result: None,
                    show_new_job_modal: false,
                    new_job_channel_slug: String::new(),
                    new_job_topic_preset_idx: 1,
                    status_banner: Some(StatusBanner {
                        tone: BannerTone::Info,
                        message: if dry_run {
                            "Modo DRY-RUN ativo — execução local segura sem custos em APIs pagas."
                                .to_string()
                        } else {
                            "Conectado diretamente ao motor darkops-core (SQLite WAL).".to_string()
                        },
                    }),
                }
            }
            Err(err) => {
                warn!(error = %err, "Falha ao conectar SQLite no startup da UI");
                Self {
                    runtime,
                    runner: None,
                    dry_run,
                    screen: Screen::Kanban,
                    channels: Vec::new(),
                    selected_channel: None,
                    jobs: Vec::new(),
                    selected_job_id: None,
                    selected_job_detail: None,
                    text_checkpoint: TextCheckpointData::default(),
                    media_checkpoint: MediaCheckpointData::default(),
                    monid_wallet_usd: None,
                    total_daily_spent_usd: 0.0,
                    show_pitfall_modal: false,
                    pitfall_channel_slug: String::new(),
                    pitfall_selected_preset: 0,
                    pitfall_existing_rules: Vec::new(),
                    pitfall_last_result: None,
                    show_new_job_modal: false,
                    new_job_channel_slug: String::new(),
                    new_job_topic_preset_idx: 1,
                    status_banner: Some(StatusBanner {
                        tone: BannerTone::Error,
                        message: format!("Erro ao conectar ao banco darkops-core: {err}"),
                    }),
                }
            }
        };

        state.refresh_all();
        state
    }

    pub fn refresh_all(&mut self) {
        let Some(runner) = self.runner.clone() else {
            return;
        };

        // 1. Sync channels from YAML manifests
        let configs = match self.runtime.block_on(runner.sync_channels()) {
            Ok(cfgs) => cfgs,
            Err(err) => {
                self.set_banner(
                    BannerTone::Error,
                    format!("Falha ao sincronizar canais: {err}"),
                );
                return;
            }
        };

        // 2. Fetch Monid wallet balance if configured and not in dry-run
        let wallet_usd = if !self.dry_run && runner.clients().monid.is_configured() {
            self.runtime
                .block_on(runner.clients().monid.get_wallet())
                .ok()
                .map(|w| w.balance_usd)
        } else {
            None
        };
        self.monid_wallet_usd = wallet_usd;

        // 3. Build channel overviews with daily spend
        let mut overviews = Vec::with_capacity(configs.len());
        let mut total_daily = 0.0;
        for cfg in &configs {
            let spent = self
                .runtime
                .block_on(runner.db().get_channel_daily_cost(&cfg.slug))
                .unwrap_or(0.0);
            total_daily += spent;
            overviews.push(ChannelOverview {
                slug: cfg.slug.clone(),
                name: cfg.name.clone(),
                config_path: cfg.base_dir.join("channel.yaml").to_string_lossy().to_string(),
                daily_budget_usd: cfg.daily_budget_usd,
                daily_spent_usd: spent,
                active: true,
                visual_engine: Some(cfg.visual.engine.clone()),
                max_job_cost_usd: Some(cfg.max_job_cost_usd),
                monid_wallet_usd: wallet_usd,
            });
        }
        self.total_daily_spent_usd = total_daily;
        self.channels = overviews;

        if self.pitfall_channel_slug.is_empty() {
            if let Some(first) = self.channels.first() {
                self.pitfall_channel_slug = first.slug.clone();
            }
        }
        if self.new_job_channel_slug.is_empty() {
            if let Some(first) = self.channels.first() {
                self.new_job_channel_slug = first.slug.clone();
            }
        }

        // 4. List all jobs and compute their active stage & Kanban column
        match self.runtime.block_on(runner.db().list_jobs(None)) {
            Ok(rows) => {
                let mut cards = Vec::with_capacity(rows.len());
                for job in rows {
                    let stages = self
                        .runtime
                        .block_on(runner.db().list_job_stages(&job.id))
                        .unwrap_or_default();
                    let (active_stage, active_stage_status) = resolve_active_stage(&stages);
                    let column = KanbanColumn::from_stage_and_status(active_stage, &job.status);
                    cards.push(JobCardItem {
                        job,
                        active_stage,
                        active_stage_status,
                        column,
                    });
                }
                self.jobs = cards;
            }
            Err(err) => {
                self.set_banner(BannerTone::Error, format!("Falha ao listar jobs: {err}"));
            }
        }

        // 5. Refresh selected job detail (or auto-select first job)
        let target_job_id = self
            .selected_job_id
            .clone()
            .filter(|id| self.jobs.iter().any(|j| &j.job.id == id))
            .or_else(|| self.jobs.first().map(|j| j.job.id.clone()));

        if let Some(job_id) = target_job_id {
            self.load_job_detail(&job_id);
        } else {
            self.selected_job_id = None;
            self.selected_job_detail = None;
            self.text_checkpoint = TextCheckpointData::default();
            self.media_checkpoint = MediaCheckpointData::default();
        }
    }

    pub fn filtered_jobs(&self) -> Vec<&JobCardItem> {
        match &self.selected_channel {
            Some(slug) => self
                .jobs
                .iter()
                .filter(|item| &item.job.channel_slug == slug)
                .collect(),
            None => self.jobs.iter().collect(),
        }
    }

    pub fn jobs_in_column(&self, col: KanbanColumn) -> Vec<&JobCardItem> {
        self.filtered_jobs()
            .into_iter()
            .filter(|item| item.column == col)
            .collect()
    }

    pub fn select_job(&mut self, job_id: &str, open_checkpoint: bool) {
        self.load_job_detail(job_id);
        if open_checkpoint {
            if let Some(card) = self.jobs.iter().find(|j| j.job.id == job_id) {
                self.screen = match card.active_stage {
                    StageId::VoicePreview
                    | StageId::AudioMaster
                    | StageId::Thumbs
                    | StageId::Metadata
                    | StageId::StillsPreview => Screen::MediaCheckpoint,
                    _ => Screen::TextCheckpoint,
                };
            }
        }
    }

    pub fn load_job_detail(&mut self, job_id: &str) {
        let Some(runner) = self.runner.clone() else {
            return;
        };

        match self.runtime.block_on(runner.get_job_detail(job_id)) {
            Ok(detail) => {
                let work_dir = PathBuf::from(&detail.job.work_dir);
                self.text_checkpoint = parse_text_checkpoint(&work_dir, &detail.job.topic);
                self.media_checkpoint = parse_media_checkpoint(&work_dir);
                self.pitfall_channel_slug = detail.job.channel_slug.clone();
                self.selected_job_id = Some(detail.job.id.clone());
                self.selected_job_detail = Some(detail);
            }
            Err(err) => {
                self.set_banner(
                    BannerTone::Error,
                    format!("Falha ao carregar detalhes do job '{job_id}': {err}"),
                );
            }
        }
    }

    pub fn create_and_run_preset_job(&mut self) {
        let Some(runner) = self.runner.clone() else {
            self.set_banner(BannerTone::Error, "Motor darkops-core indisponível.");
            return;
        };

        let channel_slug = if !self.new_job_channel_slug.is_empty() {
            self.new_job_channel_slug.clone()
        } else if let Some(first) = self.channels.first() {
            first.slug.clone()
        } else {
            self.set_banner(
                BannerTone::Warning,
                "Nenhum canal configurado em ./channels para criar vídeo.",
            );
            return;
        };

        let (_, topic, source_url) = NEW_JOB_TOPIC_PRESETS
            .get(self.new_job_topic_preset_idx)
            .copied()
            .unwrap_or(NEW_JOB_TOPIC_PRESETS[0]);

        let req = CreateJobRequest {
            channel_slug: channel_slug.clone(),
            topic: topic.map(ToString::to_string),
            source_url: source_url.map(ToString::to_string),
            auto_run: Some(true),
        };

        match self.runtime.block_on(runner.create_job(req)) {
            Ok(job) => {
                let job_id = job.id.clone();
                self.show_new_job_modal = false;
                match self.runtime.block_on(runner.run_job(&job_id)) {
                    Ok(updated) => {
                        self.selected_job_id = Some(job_id.clone());
                        self.refresh_all();
                        self.set_banner(
                            BannerTone::Success,
                            format!(
                                "Job '{}' criado em '{}' — status atual: {}.",
                                updated.id,
                                updated.channel_slug,
                                crate::theme::status_label(&updated.status)
                            ),
                        );
                    }
                    Err(err) => {
                        self.selected_job_id = Some(job_id);
                        self.refresh_all();
                        self.set_banner(
                            BannerTone::Warning,
                            format!("Job criado, mas execução pausou com erro: {err}"),
                        );
                    }
                }
            }
            Err(err) => {
                self.set_banner(BannerTone::Error, format!("Falha ao criar job: {err}"));
            }
        }
    }

    pub fn approve_current_checkpoint(&mut self, screen: Screen) {
        let Some(runner) = self.runner.clone() else {
            return;
        };
        let Some(detail) = self.selected_job_detail.clone() else {
            self.set_banner(BannerTone::Warning, "Selecione um job primeiro.");
            return;
        };

        let Some(stage) = self.resolve_action_stage(&detail.stages, screen) else {
            self.set_banner(
                BannerTone::Info,
                "Nenhuma etapa pendente ou aguardando aprovação neste job.",
            );
            return;
        };

        let selection = if screen == Screen::MediaCheckpoint {
            let chosen_thumb = self
                .media_checkpoint
                .selected_thumb_idx
                .and_then(|i| self.media_checkpoint.thumbs.get(i))
                .map(|c| c.path.clone());
            let chosen_still = self
                .media_checkpoint
                .selected_still_idx
                .and_then(|i| self.media_checkpoint.stills.get(i))
                .map(|c| c.path.clone());
            Some(json!({
                "selected_thumb": chosen_thumb,
                "selected_still": chosen_still,
            }))
        } else {
            None
        };

        let req = ApproveStageRequest {
            selection,
            auto_continue: Some(true),
            note: Some(format!("Aprovado via DarkOps Studio GPUI ({})", stage.as_str())),
            ..Default::default()
        };

        match self
            .runtime
            .block_on(runner.approve_stage(&detail.job.id, stage, req))
        {
            Ok(updated) => {
                self.refresh_all();
                self.set_banner(
                    BannerTone::Success,
                    format!(
                        "Etapa '{}' aprovada! Job '{}' agora está em '{}'.",
                        stage.display_name(),
                        updated.id,
                        crate::theme::status_label(&updated.status)
                    ),
                );
            }
            Err(err) => {
                self.set_banner(
                    BannerTone::Error,
                    format!("Erro ao aprovar '{}': {err}", stage.as_str()),
                );
            }
        }
    }

    pub fn retry_current_checkpoint(&mut self, screen: Screen) {
        let Some(runner) = self.runner.clone() else {
            return;
        };
        let Some(detail) = self.selected_job_detail.clone() else {
            self.set_banner(BannerTone::Warning, "Selecione um job primeiro.");
            return;
        };

        let Some(stage) = self.resolve_action_stage(&detail.stages, screen) else {
            self.set_banner(BannerTone::Info, "Nenhuma etapa disponível para refazer.");
            return;
        };

        let req = RetryStageRequest {
            note: Some("Refazer solicitado no checkpoint do painel GPUI".to_string()),
            auto_run: Some(true),
        };

        match self
            .runtime
            .block_on(runner.retry_stage(&detail.job.id, stage, req))
        {
            Ok(updated) => {
                self.refresh_all();
                self.set_banner(
                    BannerTone::Info,
                    format!(
                        "Etapa '{}' reexecutada. Status atual: '{}'.",
                        stage.display_name(),
                        crate::theme::status_label(&updated.status)
                    ),
                );
            }
            Err(err) => {
                self.set_banner(
                    BannerTone::Error,
                    format!("Erro ao refazer '{}': {err}", stage.as_str()),
                );
            }
        }
    }

    pub fn discard_current_job(&mut self, screen: Screen) {
        let Some(runner) = self.runner.clone() else {
            return;
        };
        let Some(detail) = self.selected_job_detail.clone() else {
            self.set_banner(BannerTone::Warning, "Selecione um job primeiro.");
            return;
        };

        let stage = self
            .resolve_action_stage(&detail.stages, screen)
            .unwrap_or(StageId::ScriptAndRisk);

        let req = ApproveStageRequest {
            discard: Some(true),
            discard_reason: Some("Descartado manualmente no DarkOps Studio GPUI".to_string()),
            auto_continue: Some(false),
            ..Default::default()
        };

        match self
            .runtime
            .block_on(runner.approve_stage(&detail.job.id, stage, req))
        {
            Ok(_) => {
                self.refresh_all();
                self.set_banner(
                    BannerTone::Warning,
                    format!("Job '{}' descartado com sucesso.", detail.job.id),
                );
            }
            Err(err) => {
                self.set_banner(BannerTone::Error, format!("Erro ao descartar job: {err}"));
            }
        }
    }

    pub fn play_audio_preview(&mut self) {
        let Some(path) = self.media_checkpoint.audio_preview_path.clone() else {
            self.set_banner(
                BannerTone::Warning,
                "Nenhuma prévia de áudio (audio/preview.mp3) encontrada para este job.",
            );
            return;
        };

        if !path.exists() {
            self.set_banner(
                BannerTone::Warning,
                format!(
                    "Arquivo de prévia ainda não foi gerado em {}. Execute a etapa Voice Preview.",
                    path.display()
                ),
            );
            return;
        }

        if self.media_checkpoint.audio_preview_is_dry_run {
            self.set_banner(
                BannerTone::Warning,
                format!(
                    "Modo dry-run detectado: {} contém apenas placeholder sem áudio real.",
                    path.display()
                ),
            );
            return;
        }

        match spawn_native_audio_player(&path) {
            Ok(player) => {
                self.set_banner(
                    BannerTone::Success,
                    format!("Reproduzindo prévia de áudio via {player}: {}", path.display()),
                );
            }
            Err(err) => {
                self.set_banner(
                    BannerTone::Error,
                    format!("Não foi possível abrir o player nativo de áudio: {err}"),
                );
            }
        }
    }

    pub fn open_pitfall_modal(&mut self) {
        if self.pitfall_channel_slug.is_empty() {
            if let Some(detail) = &self.selected_job_detail {
                self.pitfall_channel_slug = detail.job.channel_slug.clone();
            } else if let Some(first) = self.channels.first() {
                self.pitfall_channel_slug = first.slug.clone();
            }
        }
        self.reload_pitfalls_for_modal();
        self.pitfall_last_result = None;
        self.show_pitfall_modal = true;
    }

    pub fn select_pitfall_channel(&mut self, slug: String) {
        self.pitfall_channel_slug = slug;
        self.pitfall_last_result = None;
        self.reload_pitfalls_for_modal();
    }

    fn reload_pitfalls_for_modal(&mut self) {
        self.pitfall_existing_rules.clear();
        let Some(runner) = &self.runner else {
            return;
        };
        if let Ok(cfg) = runner.load_channel(&self.pitfall_channel_slug) {
            if let Ok(md) = cfg.load_pitfalls() {
                self.pitfall_existing_rules = ChannelConfig::parse_pitfall_rules(&md);
            }
        }
    }

    pub fn submit_pitfall_rule(&mut self) {
        let Some(runner) = self.runner.clone() else {
            self.set_banner(BannerTone::Error, "Motor darkops-core indisponível.");
            return;
        };

        let slug = self.pitfall_channel_slug.clone();
        if slug.is_empty() {
            self.set_banner(BannerTone::Warning, "Selecione um canal para salvar a regra.");
            return;
        }

        let (_, feedback) = PITFALL_PRESETS
            .get(self.pitfall_selected_preset)
            .copied()
            .unwrap_or(PITFALL_PRESETS[0]);

        match self
            .runtime
            .block_on(runner.consolidate_pitfall(&slug, feedback))
        {
            Ok(resp) => {
                let msg = format!(
                    "Regra consolidada em '{}' ({} / {} regras): {}",
                    resp.channel_slug, resp.total_rules, MAX_PITFALL_RULES, resp.consolidated_rule
                );
                self.pitfall_last_result = Some(resp);
                self.reload_pitfalls_for_modal();
                self.set_banner(BannerTone::Success, msg);
            }
            Err(err) => {
                self.set_banner(
                    BannerTone::Error,
                    format!("Falha ao consolidar regra em pitfalls.md: {err}"),
                );
            }
        }
    }

    pub fn set_banner(&mut self, tone: BannerTone, message: impl Into<String>) {
        self.status_banner = Some(StatusBanner {
            tone,
            message: message.into(),
        });
    }

    fn resolve_action_stage(&self, stages: &[JobStageRow], screen: Screen) -> Option<StageId> {
        let preferred: &[StageId] = match screen {
            Screen::TextCheckpoint => &[
                StageId::ScriptAndRisk,
                StageId::IngestDossier,
                StageId::Ideation,
            ],
            Screen::MediaCheckpoint => &[
                StageId::StillsPreview,
                StageId::Thumbs,
                StageId::VoicePreview,
                StageId::AudioMaster,
                StageId::Metadata,
            ],
            Screen::Kanban => StageId::ALL,
        };

        // 1. Prefer a waiting_approval stage matching the current screen
        for &target in preferred {
            if stages.iter().any(|s| {
                s.stage == target.as_str() && s.status == StageStatus::WaitingApproval.as_str()
            }) {
                return Some(target);
            }
        }

        // 2. Otherwise any waiting_approval stage on the job
        for row in stages {
            if row.status == StageStatus::WaitingApproval.as_str() {
                if let Ok(id) = StageId::from_str(&row.stage) {
                    return Some(id);
                }
            }
        }

        // 3. Otherwise any failed stage (for retry)
        for row in stages {
            if row.status == StageStatus::Failed.as_str() {
                if let Ok(id) = StageId::from_str(&row.stage) {
                    return Some(id);
                }
            }
        }

        // 4. Fallback to first preferred stage that exists
        preferred.first().copied()
    }
}

fn resolve_active_stage(stages: &[JobStageRow]) -> (StageId, StageStatus) {
    // Highest priority: waiting_approval, running, failed
    for priority in [
        StageStatus::WaitingApproval,
        StageStatus::Running,
        StageStatus::Failed,
    ] {
        if let Some(row) = stages.iter().find(|s| s.status == priority.as_str()) {
            if let Ok(stage_id) = StageId::from_str(&row.stage) {
                return (stage_id, priority);
            }
        }
    }

    // Next: first pending stage
    if let Some(row) = stages
        .iter()
        .find(|s| s.status == StageStatus::Pending.as_str())
    {
        if let Ok(stage_id) = StageId::from_str(&row.stage) {
            return (stage_id, StageStatus::Pending);
        }
    }

    // Otherwise last stage (completed)
    if let Some(last) = stages.last() {
        let id = StageId::from_str(&last.stage).unwrap_or(StageId::Publish);
        let st = StageStatus::from_str(&last.status).unwrap_or(StageStatus::Approved);
        return (id, st);
    }

    (StageId::Ideation, StageStatus::Pending)
}

fn classify_line_tag(line: &str) -> CitationTag {
    let has_a = line.contains("[A]");
    let has_i = line.contains("[I]");
    match (has_a, has_i) {
        (true, true) => CitationTag::Both,
        (true, false) => CitationTag::ArquivoOficial,
        (false, true) => CitationTag::Inferencia,
        (false, false) => CitationTag::None,
    }
}

fn parse_text_checkpoint(work_dir: &Path, topic: &str) -> TextCheckpointData {
    let mut data = TextCheckpointData::default();

    let dossier_path = work_dir.join(StageId::IngestDossier.artifact_filename());
    if let Ok(raw) = std::fs::read_to_string(&dossier_path) {
        data.dossier_exists = true;
        for line in raw.lines().take(180) {
            let tag = classify_line_tag(line);
            match tag {
                CitationTag::ArquivoOficial => data.arquivo_count += 1,
                CitationTag::Inferencia => data.inferencia_count += 1,
                CitationTag::Both => {
                    data.arquivo_count += 1;
                    data.inferencia_count += 1;
                }
                CitationTag::None => {}
            }
            data.dossier_lines.push(TaggedLine {
                text: line.to_string(),
                tag,
            });
        }
    }

    let script_path = work_dir.join("03_script.md");
    let mut combined_lower = topic.to_lowercase();
    if let Ok(raw) = std::fs::read_to_string(&script_path) {
        data.script_exists = true;
        combined_lower.push_str(&raw.to_lowercase());
        for line in raw.lines().take(220) {
            let tag = classify_line_tag(line);
            match tag {
                CitationTag::ArquivoOficial => data.arquivo_count += 1,
                CitationTag::Inferencia => data.inferencia_count += 1,
                CitationTag::Both => {
                    data.arquivo_count += 1;
                    data.inferencia_count += 1;
                }
                CitationTag::None => {}
            }
            data.script_lines.push(TaggedLine {
                text: line.to_string(),
                tag,
            });
        }
    }

    let risk_path = work_dir.join(StageId::ScriptAndRisk.artifact_filename());
    if let Ok(raw) = std::fs::read_to_string(&risk_path) {
        if let Ok(doc) = serde_json::from_str::<Value>(&raw) {
            data.word_count = doc.pointer("/metrics/word_count").and_then(Value::as_u64);
            data.wpm_target = doc.pointer("/metrics/wpm_target").and_then(Value::as_u64);
            data.estimated_duration_secs = doc
                .pointer("/metrics/estimated_duration_secs")
                .and_then(Value::as_f64);

            data.monetization_status = doc
                .pointer("/risk_assessment/monetization_status")
                .and_then(Value::as_str)
                .map(ToString::to_string);
            data.license_ok = doc
                .pointer("/risk_assessment/license_ok")
                .and_then(Value::as_bool);
            data.risk_notes = doc
                .pointer("/risk_assessment/notes")
                .or_else(|| doc.pointer("/risk_assessment/raw_assessment"))
                .and_then(Value::as_str)
                .map(ToString::to_string);

            if let Some(flags) = doc
                .pointer("/risk_assessment/policy_flags")
                .and_then(Value::as_array)
            {
                data.policy_flags = flags
                    .iter()
                    .filter_map(Value::as_str)
                    .map(ToString::to_string)
                    .collect();
            }

            if !data.script_exists {
                if let Some(preview) = doc.get("script_preview").and_then(Value::as_str) {
                    data.script_exists = true;
                    for line in preview.lines() {
                        data.script_lines.push(TaggedLine {
                            text: line.to_string(),
                            tag: classify_line_tag(line),
                        });
                    }
                }
            }
        }
    }

    data.scp173_alert = combined_lower.contains("scp-173")
        || combined_lower.contains("scp 173")
        || combined_lower.contains("izumi kato")
        || combined_lower.contains("untitled 2004");

    data
}

fn parse_media_checkpoint(work_dir: &Path) -> MediaCheckpointData {
    let mut data = MediaCheckpointData::default();

    // 1. Voice preview metadata & audio/preview.mp3
    let default_audio = work_dir.join("audio").join("preview.mp3");
    let voice_json_path = work_dir.join(StageId::VoicePreview.artifact_filename());
    let mut audio_path = default_audio;
    if let Ok(raw) = std::fs::read_to_string(&voice_json_path) {
        if let Ok(doc) = serde_json::from_str::<Value>(&raw) {
            if let Some(p) = doc.get("preview_audio_path").and_then(Value::as_str) {
                audio_path = PathBuf::from(p);
            }
            data.audio_voice_id = doc
                .get("voice_id")
                .and_then(Value::as_str)
                .map(ToString::to_string);
            data.audio_characters = doc.get("characters").and_then(Value::as_u64);
            if doc.get("dry_run").and_then(Value::as_bool).unwrap_or(false) {
                data.audio_preview_is_dry_run = true;
            }
        }
    }
    if audio_path.exists() {
        data.audio_preview_exists = true;
        if let Ok(bytes) = std::fs::read(&audio_path) {
            if bytes.starts_with(b"DRY_RUN_") || bytes.len() < 256 {
                data.audio_preview_is_dry_run = true;
            }
        }
    }
    data.audio_preview_path = Some(audio_path);

    // 2. Thumbs from 05b_thumbs.json + thumbs/ directory
    let thumbs_json_path = work_dir.join(StageId::Thumbs.artifact_filename());
    let mut recommended_idx: Option<usize> = None;
    if let Ok(raw) = std::fs::read_to_string(&thumbs_json_path) {
        if let Ok(doc) = serde_json::from_str::<Value>(&raw) {
            recommended_idx = doc
                .pointer("/vision_ranking/recommended_index")
                .and_then(Value::as_u64)
                .map(|i| i as usize);
            data.vision_reason = doc
                .pointer("/vision_ranking/reason")
                .and_then(Value::as_str)
                .map(ToString::to_string);

            if let Some(candidates) = doc.get("candidate_images").and_then(Value::as_array) {
                for (idx, val) in candidates.iter().enumerate() {
                    if let Some(path_str) = val.as_str() {
                        let p = PathBuf::from(path_str);
                        let label = p
                            .file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or("thumb.png")
                            .to_string();
                        data.thumbs.push(MediaCandidate {
                            label,
                            path: path_str.to_string(),
                            exists: p.exists(),
                            is_recommended: recommended_idx == Some(idx),
                            dimensions: None,
                        });
                    }
                }
            }
        }
    }

    collect_dir_images(&work_dir.join("thumbs"), &mut data.thumbs);
    if !data.thumbs.is_empty() {
        data.selected_thumb_idx = recommended_idx.filter(|&i| i < data.thumbs.len()).or(Some(0));
    }

    // 3. Stills from 06_stills_preview.json + renders/preview/ directory
    let stills_json_path = work_dir.join(StageId::StillsPreview.artifact_filename());
    if let Ok(raw) = std::fs::read_to_string(&stills_json_path) {
        if let Ok(doc) = serde_json::from_str::<Value>(&raw) {
            if let Some(artifacts) = doc
                .pointer("/worker_output/artifacts")
                .and_then(Value::as_array)
            {
                for val in artifacts {
                    if let Some(path_str) = val.as_str() {
                        let p = PathBuf::from(path_str);
                        let resolved = if p.is_absolute() || p.exists() {
                            p
                        } else {
                            work_dir.join(p)
                        };
                        let label = resolved
                            .file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or("still.png")
                            .to_string();
                        data.stills.push(MediaCandidate {
                            label,
                            path: resolved.to_string_lossy().to_string(),
                            exists: resolved.exists(),
                            is_recommended: false,
                            dimensions: Some("Blender Preview".to_string()),
                        });
                    }
                }
            }
        }
    }

    collect_dir_images(&work_dir.join("renders").join("preview"), &mut data.stills);
    collect_dir_images(&work_dir.join("render").join("preview"), &mut data.stills);
    if !data.stills.is_empty() {
        data.selected_still_idx = Some(0);
    }

    data
}

fn collect_dir_images(dir: &Path, out: &mut Vec<MediaCandidate>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut paths: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.is_file()
                && matches!(
                    p.extension()
                        .and_then(|e| e.to_str())
                        .map(|e| e.to_ascii_lowercase())
                        .as_deref(),
                    Some("png" | "jpg" | "jpeg" | "webp")
                )
        })
        .collect();
    paths.sort();

    for p in paths {
        let path_str = p.to_string_lossy().to_string();
        if out.iter().any(|existing| existing.path == path_str) {
            continue;
        }
        let label = p
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("image.png")
            .to_string();
        out.push(MediaCandidate {
            label,
            path: path_str,
            exists: true,
            is_recommended: false,
            dimensions: None,
        });
    }
}

fn spawn_native_audio_player(path: &Path) -> Result<&'static str, String> {
    let path_str = path.to_string_lossy().to_string();

    #[cfg(target_os = "linux")]
    {
        if Command::new("ffplay")
            .args(["-nodisp", "-autoexit", &path_str])
            .spawn()
            .is_ok()
        {
            return Ok("ffplay");
        }
        if Command::new("xdg-open").arg(&path_str).spawn().is_ok() {
            return Ok("xdg-open");
        }
        if Command::new("aplay").arg(&path_str).spawn().is_ok() {
            return Ok("aplay");
        }
        Err("Nenhum player encontrado (tente instalar ffplay, xdg-open ou aplay)".to_string())
    }

    #[cfg(target_os = "macos")]
    {
        Command::new("open")
            .arg(&path_str)
            .spawn()
            .map(|_| "open")
            .map_err(|e| e.to_string())
    }

    #[cfg(target_os = "windows")]
    {
        Command::new("cmd")
            .args(["/C", "start", "", &path_str])
            .spawn()
            .map(|_| "cmd /C start")
            .map_err(|e| e.to_string())
    }
}
