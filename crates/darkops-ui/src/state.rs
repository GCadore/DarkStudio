use std::path::PathBuf;
use std::str::FromStr;
use std::sync::{mpsc, Arc};

use darkops_core::clients::Clients;
use darkops_core::config::{
    sanitize_slug, AgentDefinition, AgentKind, ChannelConfig, CreateChannelInput, SkillDefinition,
    SkillScope, MAX_PITFALL_RULES,
};
use darkops_core::db::Database;
use darkops_core::engine::{FileBus, PipelineRunner};
use darkops_core::hermes::{
    import_from_hermes, scan_hermes_installation, test_hermes_server, HermesImportOptions,
    HermesImportResult, HermesScanReport, HermesServerStatus,
};
use darkops_core::models::{
    AddPitfallResponse, ApproveStageRequest, ChannelOverview, CreateJobRequest, JobDetailResponse,
    JobRow, JobStageRow, PipelineEvent, RetryStageRequest, RuntimeConfig, StageStatus,
};
use darkops_core::providers::{
    activate_ai_provider, inspect_ai_providers, inspect_service_apis, save_service_api_config,
    test_ai_provider_connection, test_service_api_connection, AiProviderStatus, ServiceApiStatus,
    AI_PROVIDER_PRESETS,
};
use darkops_core::tools::{
    diagnose_environment, install_blender, install_ffmpeg_portable, save_env_key,
    EnvironmentReport, API_ENV_KEYS,
};
use tokio::runtime::{Builder as RuntimeBuilder, Runtime};
use tokio::sync::broadcast;
use tracing::{info, warn};

use crate::audio::NativeAudioPlayer;
use crate::notify::send_native_notification;

const MAX_LIVE_EVENTS: usize = 250;

pub enum BgMessage {
    JobActionDone {
        select_job_id: Option<String>,
        tone: BannerTone,
        message: String,
    },
    ToolInstallDone {
        tone: BannerTone,
        message: String,
    },
    HermesPingDone {
        status: HermesServerStatus,
    },
}

/// 5 telas simples e intuitivas do DarkStudio.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Productions,
    Agents,
    Skills,
    Integrations,
    Settings,
}

/// Sub-tabs inside "Integrações (APIs, IA & Hermes)".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum IntegrationsTab {
    #[default]
    AiProviders,
    ServiceApis,
    HermesBridge,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SkillScopeFilter {
    #[default]
    All,
    Global,
    Channel,
    Hermes,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EventFilter {
    #[default]
    All,
    Checkpoints,
    Handoffs,
    ContextCleanup,
    Errors,
    Costs,
}

/// Campo de texto atualmente focado no aplicativo GPUI.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActiveInput {
    None,
    Search,
    // Modal Novo Vídeo
    NewJobTopic,
    NewJobBrief,
    NewJobUrl,
    // Modal Novo Canal
    NewChannelName,
    NewChannelSlug,
    NewChannelDesc,
    NewChannelBudget,
    NewChannelMaxJob,
    // Modal Regra do Canal
    PitfallCustom,
    // Produções & FileBus
    RetryNote,
    BusFileEditor,
    // Editor de Agentes
    AgentName,
    AgentId,
    AgentRole,
    AgentModel,
    AgentOutputFile,
    AgentInstructions,
    // Biblioteca de Skills
    SkillName,
    SkillSlug,
    SkillCategory,
    SkillDesc,
    SkillBody,
    // Sistema & Integrações
    EnvKeyValue,
    ProviderApiKey,
    ProviderBaseUrl,
    ProviderModel,
    ServiceApiKey,
    ServiceBaseUrl,
    HermesDirInput,
    HermesServerUrl,
    HermesServerKey,
}

impl ActiveInput {
    pub fn is_multiline(&self) -> bool {
        matches!(
            self,
            ActiveInput::NewJobBrief
                | ActiveInput::BusFileEditor
                | ActiveInput::AgentInstructions
                | ActiveInput::SkillBody
        )
    }
}

#[derive(Debug, Clone)]
pub struct IntegrationsState {
    pub tab: IntegrationsTab,
    pub ai_providers: Vec<AiProviderStatus>,
    pub selected_provider_idx: usize,
    pub provider_key_input: String,
    pub provider_url_input: String,
    pub provider_model_input: String,
    pub sync_provider_models_to_channels: bool,
    pub service_apis: Vec<ServiceApiStatus>,
    pub selected_service_idx: usize,
    pub service_key_input: String,
    pub service_url_input: String,
    pub hermes_scan: HermesScanReport,
    pub hermes_dir_input: String,
    pub hermes_server_url_input: String,
    pub hermes_server_key_input: String,
    pub hermes_server_status: Option<HermesServerStatus>,
    pub hermes_import_secrets: bool,
    pub hermes_import_models: bool,
    pub hermes_import_skills: bool,
    pub hermes_import_soul: bool,
    pub hermes_last_import: Option<HermesImportResult>,
}

impl IntegrationsState {
    pub fn load() -> Self {
        let ai_providers = inspect_ai_providers();
        let selected_provider_idx = ai_providers
            .iter()
            .position(|p| p.is_active)
            .unwrap_or(0);
        let sel_prov = ai_providers.get(selected_provider_idx);
        let provider_url_input = sel_prov.map(|p| p.base_url.clone()).unwrap_or_default();
        let provider_model_input = sel_prov
            .map(|p| p.primary_model.clone())
            .unwrap_or_default();

        let service_apis = inspect_service_apis();
        let service_url_input = service_apis
            .first()
            .map(|s| s.current_url.clone())
            .unwrap_or_default();

        let hermes_scan = scan_hermes_installation(None);
        let hermes_dir_input = hermes_scan.hermes_dir.clone();
        let hermes_server_url_input = hermes_scan.server_url.clone();

        Self {
            tab: IntegrationsTab::AiProviders,
            ai_providers,
            selected_provider_idx,
            provider_key_input: String::new(),
            provider_url_input,
            provider_model_input,
            sync_provider_models_to_channels: true,
            service_apis,
            selected_service_idx: 0,
            service_key_input: String::new(),
            service_url_input,
            hermes_scan,
            hermes_dir_input,
            hermes_server_url_input,
            hermes_server_key_input: String::new(),
            hermes_server_status: None,
            hermes_import_secrets: true,
            hermes_import_models: true,
            hermes_import_skills: true,
            hermes_import_soul: false,
            hermes_last_import: None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct JobCardItem {
    pub job: JobRow,
    pub stages: Vec<JobStageRow>,
    pub active_agent_id: String,
    pub active_agent_status: StageStatus,
    pub completed_agents: usize,
    pub total_agents: usize,
    pub thumb_preview_path: Option<PathBuf>,
}

#[derive(Debug, Clone, Default)]
pub struct AgentsEditorState {
    pub channel_slug: String,
    pub agents: Vec<AgentDefinition>,
    pub selected_idx: Option<usize>,
    pub is_new: bool,
    pub draft_id: String,
    pub draft_name: String,
    pub draft_role: String,
    pub draft_kind: AgentKind,
    pub draft_enabled: bool,
    pub draft_depends_on: Vec<String>,
    pub draft_instructions: String,
    pub draft_allowed_skills: Vec<String>,
    pub draft_model: String,
    pub draft_output_file: String,
    pub draft_input_files: Vec<String>,
    pub draft_handoff_to: Vec<String>,
    pub draft_requires_approval: bool,
    pub draft_include_channel_rules: bool,
}

#[derive(Debug, Clone)]
pub struct SkillsEditorState {
    pub skills: Vec<SkillDefinition>,
    pub scope_filter: SkillScopeFilter,
    pub selected_idx: Option<usize>,
    pub is_new: bool,
    pub draft_scope: SkillScope,
    pub draft_slug: String,
    pub draft_name: String,
    pub draft_category: String,
    pub draft_description: String,
    pub draft_body: String,
}

impl Default for SkillsEditorState {
    fn default() -> Self {
        Self {
            skills: Vec::new(),
            scope_filter: SkillScopeFilter::All,
            selected_idx: None,
            is_new: false,
            draft_scope: SkillScope::Global,
            draft_slug: String::new(),
            draft_name: String::new(),
            draft_category: "geral".to_string(),
            draft_description: String::new(),
            draft_body: String::new(),
        }
    }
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

/// Diretrizes editoriais genéricas (agnósticas de nicho) para o modal "+ Regra do Canal".
pub const GENERIC_RULE_PRESETS: &[(&str, &str)] = &[
    (
        "Gancho nos 15s",
        "Abrir o conteúdo direto no ponto de maior interesse sem saudações longas ou introduções genéricas.",
    ),
    (
        "Linguagem para áudio",
        "Usar frases curtas e pontuação natural para facilitar a leitura e locução.",
    ),
    (
        "Clareza e objetividade",
        "Explicar termos complexos com exemplos práticos e evitar repetições desnecessárias.",
    ),
    (
        "Segurança & monetização",
        "Evitar linguagem gráfica ou tópicos sensíveis que comprometam a monetização da plataforma.",
    ),
    (
        "Thumb <= 3 palavras",
        "Manter o texto de capa curto (até 3 palavras) com foco em contraste e legibilidade mobile.",
    ),
];

pub struct DarkOpsState {
    pub runtime: Arc<Runtime>,
    pub runner: Option<PipelineRunner>,
    pub event_tx: broadcast::Sender<PipelineEvent>,
    pub event_rx: broadcast::Receiver<PipelineEvent>,
    pub events: Vec<PipelineEvent>,
    pub bg_tx: mpsc::Sender<BgMessage>,
    pub bg_rx: mpsc::Receiver<BgMessage>,
    pub is_busy: bool,
    pub busy_label: Option<String>,
    pub env_report: EnvironmentReport,
    pub integrations: IntegrationsState,
    pub selected_env_key_idx: usize,
    pub env_key_input: String,
    pub audio_player: NativeAudioPlayer,
    pub dry_run: bool,
    pub screen: Screen,
    pub active_input: ActiveInput,
    pub event_filter: EventFilter,
    pub search_query: String,
    pub channels: Vec<ChannelOverview>,
    pub selected_channel: Option<String>,
    pub jobs: Vec<JobCardItem>,
    pub selected_job_id: Option<String>,
    pub selected_job_detail: Option<JobDetailResponse>,
    pub selected_job_agents: Vec<AgentDefinition>,
    pub selected_bus_filename: Option<String>,
    pub bus_file_raw: String,
    pub bus_file_editor: String,
    pub bus_file_editing: bool,
    pub retry_note_input: String,
    pub audio_preview_path: Option<PathBuf>,
    pub audio_preview_is_dry_run: bool,
    pub thumb_preview_path: Option<PathBuf>,
    pub agents_editor: AgentsEditorState,
    pub skills_editor: SkillsEditorState,
    pub total_daily_spent_usd: f64,
    // Modal: Regra do Canal
    pub show_pitfall_modal: bool,
    pub pitfall_channel_slug: String,
    pub pitfall_selected_preset: usize,
    pub pitfall_custom_text: String,
    pub pitfall_existing_rules: Vec<String>,
    pub pitfall_last_result: Option<AddPitfallResponse>,
    // Modal: Novo Vídeo
    pub show_new_job_modal: bool,
    pub new_job_channel_slug: String,
    pub new_job_topic: String,
    pub new_job_brief: String,
    pub new_job_url: String,
    // Modal: Novo Canal
    pub show_new_channel_modal: bool,
    pub new_channel_name: String,
    pub new_channel_slug: String,
    pub new_channel_desc: String,
    pub new_channel_budget: String,
    pub new_channel_max_job: String,
    pub status_banner: Option<StatusBanner>,
}

impl DarkOpsState {
    pub fn initialize(dry_run: bool) -> Self {
        let runtime = Arc::new(
            RuntimeBuilder::new_multi_thread()
                .enable_all()
                .thread_name("darkstudio-core-rt")
                .build()
                .expect("falha ao inicializar runtime Tokio"),
        );

        let runtime_cfg = RuntimeConfig::from_env();
        let clients = Clients::from_runtime(&runtime_cfg);
        let (event_tx, event_rx) = broadcast::channel::<PipelineEvent>(256);
        let (bg_tx, bg_rx) = mpsc::channel::<BgMessage>();
        let audio_player = NativeAudioPlayer::new();
        let env_report = diagnose_environment();
        let integrations = IntegrationsState::load();

        let connect_result = runtime.block_on(Database::connect(&runtime_cfg.db_url));

        let mut state = match connect_result {
            Ok(db) => {
                let runner = PipelineRunner::new(db, runtime_cfg, clients, event_tx.clone())
                    .with_dry_run(dry_run);
                info!(dry_run = dry_run, "DarkStudio conectado ao motor darkops-core");
                Self {
                    runtime,
                    runner: Some(runner),
                    event_tx,
                    event_rx,
                    events: Vec::new(),
                    bg_tx,
                    bg_rx,
                    is_busy: false,
                    busy_label: None,
                    env_report,
                    integrations,
                    selected_env_key_idx: 0,
                    env_key_input: String::new(),
                    audio_player,
                    dry_run,
                    screen: Screen::Productions,
                    active_input: ActiveInput::None,
                    event_filter: EventFilter::All,
                    search_query: String::new(),
                    channels: Vec::new(),
                    selected_channel: None,
                    jobs: Vec::new(),
                    selected_job_id: None,
                    selected_job_detail: None,
                    selected_job_agents: Vec::new(),
                    selected_bus_filename: None,
                    bus_file_raw: String::new(),
                    bus_file_editor: String::new(),
                    bus_file_editing: false,
                    retry_note_input: String::new(),
                    audio_preview_path: None,
                    audio_preview_is_dry_run: false,
                    thumb_preview_path: None,
                    agents_editor: AgentsEditorState::default(),
                    skills_editor: SkillsEditorState::default(),
                    total_daily_spent_usd: 0.0,
                    show_pitfall_modal: false,
                    pitfall_channel_slug: String::new(),
                    pitfall_selected_preset: 0,
                    pitfall_custom_text: String::new(),
                    pitfall_existing_rules: Vec::new(),
                    pitfall_last_result: None,
                    show_new_job_modal: false,
                    new_job_channel_slug: String::new(),
                    new_job_topic: String::new(),
                    new_job_brief: String::new(),
                    new_job_url: String::new(),
                    show_new_channel_modal: false,
                    new_channel_name: String::new(),
                    new_channel_slug: String::new(),
                    new_channel_desc: String::new(),
                    new_channel_budget: "15.0".to_string(),
                    new_channel_max_job: "4.5".to_string(),
                    status_banner: Some(StatusBanner {
                        tone: BannerTone::Info,
                        message: if dry_run {
                            "Modo DRY-RUN ativo — crie canais, personalize agentes/skills e teste ciclos completos sem gastar API."
                                .to_string()
                        } else {
                            "DarkStudio pronto — comunicação por arquivos (bus/) e limpeza automática de contexto por ciclo ativa."
                                .to_string()
                        },
                    }),
                }
            }
            Err(err) => {
                warn!(error = %err, "Falha ao conectar SQLite no startup da UI");
                Self {
                    runtime,
                    runner: None,
                    event_tx,
                    event_rx,
                    events: Vec::new(),
                    bg_tx,
                    bg_rx,
                    is_busy: false,
                    busy_label: None,
                    env_report,
                    integrations,
                    selected_env_key_idx: 0,
                    env_key_input: String::new(),
                    audio_player,
                    dry_run,
                    screen: Screen::Settings,
                    active_input: ActiveInput::None,
                    event_filter: EventFilter::All,
                    search_query: String::new(),
                    channels: Vec::new(),
                    selected_channel: None,
                    jobs: Vec::new(),
                    selected_job_id: None,
                    selected_job_detail: None,
                    selected_job_agents: Vec::new(),
                    selected_bus_filename: None,
                    bus_file_raw: String::new(),
                    bus_file_editor: String::new(),
                    bus_file_editing: false,
                    retry_note_input: String::new(),
                    audio_preview_path: None,
                    audio_preview_is_dry_run: false,
                    thumb_preview_path: None,
                    agents_editor: AgentsEditorState::default(),
                    skills_editor: SkillsEditorState::default(),
                    total_daily_spent_usd: 0.0,
                    show_pitfall_modal: false,
                    pitfall_channel_slug: String::new(),
                    pitfall_selected_preset: 0,
                    pitfall_custom_text: String::new(),
                    pitfall_existing_rules: Vec::new(),
                    pitfall_last_result: None,
                    show_new_job_modal: false,
                    new_job_channel_slug: String::new(),
                    new_job_topic: String::new(),
                    new_job_brief: String::new(),
                    new_job_url: String::new(),
                    show_new_channel_modal: false,
                    new_channel_name: String::new(),
                    new_channel_slug: String::new(),
                    new_channel_desc: String::new(),
                    new_channel_budget: "15.0".to_string(),
                    new_channel_max_job: "4.5".to_string(),
                    status_banner: Some(StatusBanner {
                        tone: BannerTone::Error,
                        message: format!("Erro ao conectar ao banco darkops.db: {err}"),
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

        let mut overviews = Vec::with_capacity(configs.len());
        let mut total_daily = 0.0;
        for cfg in &configs {
            let spent = self
                .runtime
                .block_on(runner.db().get_channel_daily_cost(&cfg.slug))
                .unwrap_or(0.0);
            total_daily += spent;
            let agent_count = cfg
                .load_agents()
                .map(|a| a.into_iter().filter(|ag| ag.enabled).count())
                .unwrap_or(0);
            overviews.push(ChannelOverview {
                slug: cfg.slug.clone(),
                name: cfg.name.clone(),
                description: (!cfg.description.trim().is_empty())
                    .then(|| cfg.description.trim().to_string()),
                config_path: cfg.base_dir.join("channel.yaml").to_string_lossy().to_string(),
                daily_budget_usd: cfg.daily_budget_usd,
                daily_spent_usd: spent,
                active: true,
                agent_count,
                default_model: Some(cfg.effective_default_model()),
                visual_engine: Some(cfg.visual.engine.clone()),
                max_job_cost_usd: Some(cfg.max_job_cost_usd),
                monid_wallet_usd: None,
            });
        }
        self.total_daily_spent_usd = total_daily;
        self.channels = overviews;

        if self
            .selected_channel
            .as_ref()
            .map(|s| !self.channels.iter().any(|c| &c.slug == s))
            .unwrap_or(false)
        {
            self.selected_channel = None;
        }

        if self.pitfall_channel_slug.is_empty()
            || !self
                .channels
                .iter()
                .any(|c| c.slug == self.pitfall_channel_slug)
        {
            self.pitfall_channel_slug = self
                .channels
                .first()
                .map(|c| c.slug.clone())
                .unwrap_or_default();
        }
        if self.new_job_channel_slug.is_empty()
            || !self
                .channels
                .iter()
                .any(|c| c.slug == self.new_job_channel_slug)
        {
            self.new_job_channel_slug = self
                .selected_channel
                .clone()
                .or_else(|| self.channels.first().map(|c| c.slug.clone()))
                .unwrap_or_default();
        }

        // Refresh skills & agents editor
        self.refresh_skills();
        let editor_slug = if !self.agents_editor.channel_slug.is_empty()
            && self
                .channels
                .iter()
                .any(|c| c.slug == self.agents_editor.channel_slug)
        {
            self.agents_editor.channel_slug.clone()
        } else {
            self.selected_channel
                .clone()
                .or_else(|| self.channels.first().map(|c| c.slug.clone()))
                .unwrap_or_default()
        };
        if !editor_slug.is_empty() {
            self.load_agents_for_channel(&editor_slug);
        } else {
            self.agents_editor = AgentsEditorState::default();
        }

        // List jobs
        match self.runtime.block_on(runner.db().list_jobs(None)) {
            Ok(rows) => {
                let mut cards = Vec::with_capacity(rows.len());
                for job in rows {
                    let stages = self
                        .runtime
                        .block_on(runner.db().list_job_stages(&job.id))
                        .unwrap_or_default();
                    let (active_agent_id, active_agent_status) = resolve_active_agent(&stages);
                    let total_agents = stages.len().max(1);
                    let completed_agents = stages
                        .iter()
                        .filter(|s| s.status == "approved" || s.status == "skipped")
                        .count();
                    let thumb_candidate =
                        PathBuf::from(&job.work_dir).join("thumbs").join("thumb_01.png");
                    let thumb_preview_path = thumb_candidate.is_file().then_some(thumb_candidate);
                    cards.push(JobCardItem {
                        job,
                        stages,
                        active_agent_id,
                        active_agent_status,
                        completed_agents,
                        total_agents,
                        thumb_preview_path,
                    });
                }
                self.jobs = cards;
            }
            Err(err) => {
                self.set_banner(BannerTone::Error, format!("Falha ao listar ciclos: {err}"));
            }
        }

        let target_job_id = self
            .selected_job_id
            .clone()
            .filter(|id| self.jobs.iter().any(|j| &j.job.id == id))
            .or_else(|| {
                self.filtered_jobs()
                    .first()
                    .map(|j| j.job.id.clone())
            });

        if let Some(job_id) = target_job_id {
            self.load_job_detail(&job_id);
        } else {
            self.selected_job_id = None;
            self.selected_job_detail = None;
            self.selected_job_agents.clear();
            self.selected_bus_filename = None;
            self.bus_file_raw.clear();
            self.bus_file_editor.clear();
            self.bus_file_editing = false;
            self.audio_preview_path = None;
            self.thumb_preview_path = None;
        }
    }

    pub fn select_channel_filter(&mut self, slug: Option<String>) {
        self.selected_channel = slug.clone();
        if let Some(ref s) = slug {
            self.new_job_channel_slug = s.clone();
            self.pitfall_channel_slug = s.clone();
            self.load_agents_for_channel(s);
        }
        self.refresh_skills();
        if let Some(first) = self.filtered_jobs().first().map(|j| j.job.id.clone()) {
            self.load_job_detail(&first);
        } else {
            self.selected_job_id = None;
            self.selected_job_detail = None;
            self.selected_job_agents.clear();
            self.selected_bus_filename = None;
            self.bus_file_raw.clear();
            self.bus_file_editor.clear();
        }
    }

    pub fn poll_background(&mut self) -> bool {
        let mut changed = false;

        loop {
            match self.event_rx.try_recv() {
                Ok(ev) => {
                    match &ev {
                        PipelineEvent::StageWaitingApproval {
                            channel_slug,
                            stage,
                            reason,
                            ..
                        } => {
                            send_native_notification(
                                &format!("Revisão: #{channel_slug} ({stage})"),
                                reason,
                            );
                        }
                        PipelineEvent::CycleContextCleared {
                            channel_slug,
                            cleared_agents,
                            ..
                        } => {
                            send_native_notification(
                                &format!("Contexto Limpo: #{channel_slug}"),
                                &format!(
                                    "{} agente(s) tiveram o contexto limpo ao fim do ciclo.",
                                    cleared_agents.len()
                                ),
                            );
                        }
                        PipelineEvent::JobStatusChanged {
                            channel_slug,
                            status,
                            job_id,
                            ..
                        } if status == "completed" || status == "failed" => {
                            send_native_notification(
                                &format!(
                                    "DarkStudio #{channel_slug}: {}",
                                    crate::theme::status_label(status)
                                ),
                                &format!("Ciclo {job_id} finalizado."),
                            );
                        }
                        _ => {}
                    }
                    self.events.insert(0, ev);
                    if self.events.len() > MAX_LIVE_EVENTS {
                        self.events.truncate(MAX_LIVE_EVENTS);
                    }
                    changed = true;
                }
                Err(broadcast::error::TryRecvError::Lagged(_)) => continue,
                Err(_) => break,
            }
        }

        let mut need_refresh_jobs = false;
        let mut need_refresh_env = false;
        while let Ok(msg) = self.bg_rx.try_recv() {
            self.is_busy = false;
            self.busy_label = None;
            match msg {
                BgMessage::JobActionDone {
                    select_job_id,
                    tone,
                    message,
                } => {
                    if let Some(id) = select_job_id {
                        self.selected_job_id = Some(id);
                    }
                    self.set_banner(tone, message);
                    need_refresh_jobs = true;
                }
                BgMessage::ToolInstallDone { tone, message } => {
                    self.set_banner(tone, message);
                    need_refresh_env = true;
                }
                BgMessage::HermesPingDone { status } => {
                    let tone = if status.reachable {
                        BannerTone::Success
                    } else {
                        BannerTone::Warning
                    };
                    self.set_banner(tone, status.message.clone());
                    self.integrations.hermes_server_status = Some(status);
                }
            }
            changed = true;
        }

        if need_refresh_jobs {
            self.refresh_all();
        }
        if need_refresh_env {
            self.refresh_env_report();
        }
        if let Some(err) = self.audio_player.take_last_error() {
            self.set_banner(BannerTone::Error, err);
            changed = true;
        }

        changed
    }

    pub fn waiting_approval_count(&self) -> usize {
        self.jobs
            .iter()
            .filter(|j| j.job.status == "waiting_approval")
            .count()
    }

    pub fn filtered_jobs(&self) -> Vec<&JobCardItem> {
        let q = self.search_query.trim().to_lowercase();
        self.jobs
            .iter()
            .filter(|item| match &self.selected_channel {
                Some(slug) => &item.job.channel_slug == slug,
                None => true,
            })
            .filter(|item| {
                if q.is_empty() {
                    return true;
                }
                item.job.topic.to_lowercase().contains(&q)
                    || item.job.id.to_lowercase().contains(&q)
                    || item.job.channel_slug.to_lowercase().contains(&q)
                    || item.job.status.to_lowercase().contains(&q)
            })
            .collect()
    }

    pub fn select_job(&mut self, job_id: &str) {
        self.load_job_detail(job_id);
    }

    pub fn load_job_detail(&mut self, job_id: &str) {
        let Some(runner) = self.runner.clone() else {
            return;
        };

        match self.runtime.block_on(runner.get_job_detail(job_id)) {
            Ok(detail) => {
                let work_dir = PathBuf::from(&detail.job.work_dir);

                // Load agents from cycle_manifest.json or channel
                let manifest_path = work_dir.join("cycle_manifest.json");
                let agents = if manifest_path.is_file() {
                    std::fs::read_to_string(&manifest_path)
                        .ok()
                        .and_then(|raw| {
                            serde_json::from_str::<darkops_core::config::AgentPipelineConfig>(&raw)
                                .ok()
                        })
                        .map(|c| c.agents)
                        .unwrap_or_default()
                } else {
                    runner
                        .list_channel_agents(&detail.job.channel_slug)
                        .unwrap_or_default()
                };
                self.selected_job_agents = agents;

                // Audio / thumb previews if generated by any agent
                let audio_p = work_dir.join("audio").join("preview.mp3");
                if audio_p.is_file() {
                    let is_dry = std::fs::read(&audio_p)
                        .map(|b| b.starts_with(b"DRY_RUN_") || b.len() < 256)
                        .unwrap_or(true);
                    self.audio_preview_path = Some(audio_p);
                    self.audio_preview_is_dry_run = is_dry;
                } else {
                    self.audio_preview_path = None;
                    self.audio_preview_is_dry_run = false;
                }

                let thumb_p = work_dir.join("thumbs").join("thumb_01.png");
                self.thumb_preview_path = thumb_p.is_file().then_some(thumb_p);

                let target_file = self
                    .selected_bus_filename
                    .clone()
                    .filter(|f| detail.bus_files.iter().any(|bf| &bf.filename == f))
                    .or_else(|| {
                        detail
                            .bus_files
                            .last()
                            .map(|bf| bf.filename.clone())
                    });

                self.selected_job_id = Some(detail.job.id.clone());
                self.selected_job_detail = Some(detail);
                self.bus_file_editing = false;

                if let Some(fname) = target_file {
                    self.load_bus_file_content(&fname);
                } else {
                    self.selected_bus_filename = None;
                    self.bus_file_raw.clear();
                    self.bus_file_editor.clear();
                }
            }
            Err(err) => {
                self.set_banner(
                    BannerTone::Error,
                    format!("Falha ao carregar ciclo '{job_id}': {err}"),
                );
            }
        }
    }

    pub fn load_bus_file_content(&mut self, filename: &str) {
        let Some(detail) = &self.selected_job_detail else {
            return;
        };
        let work_dir = PathBuf::from(&detail.job.work_dir);
        match FileBus::read_bus_file(&work_dir, filename) {
            Ok(raw) => {
                let body = FileBus::read_bus_file_body(&work_dir, filename).unwrap_or_else(|_| raw.clone());
                self.selected_bus_filename = Some(filename.to_string());
                self.bus_file_raw = raw;
                self.bus_file_editor = body;
                self.bus_file_editing = false;
            }
            Err(err) => {
                self.set_banner(BannerTone::Warning, format!("Falha ao abrir arquivo: {err}"));
            }
        }
    }

    pub fn save_bus_file_edit(&mut self) {
        let (Some(runner), Some(detail), Some(fname)) = (
            self.runner.clone(),
            self.selected_job_detail.clone(),
            self.selected_bus_filename.clone(),
        ) else {
            return;
        };
        let content = self.bus_file_editor.clone();
        match self
            .runtime
            .block_on(runner.update_bus_file(&detail.job.id, &fname, &content))
        {
            Ok(_) => {
                self.bus_file_editing = false;
                self.active_input = ActiveInput::None;
                self.load_job_detail(&detail.job.id);
                self.set_banner(
                    BannerTone::Success,
                    format!("Arquivo '{fname}' atualizado no barramento bus/!"),
                );
            }
            Err(err) => {
                self.set_banner(BannerTone::Error, format!("Erro ao salvar arquivo: {err}"));
            }
        }
    }

    // -------------------------------------------------------------------------
    // Canais: Criar & Excluir
    // -------------------------------------------------------------------------

    pub fn open_new_channel_modal(&mut self) {
        self.new_channel_name.clear();
        self.new_channel_slug.clear();
        self.new_channel_desc.clear();
        self.new_channel_budget = "15.0".to_string();
        self.new_channel_max_job = "4.5".to_string();
        self.show_new_channel_modal = true;
        self.active_input = ActiveInput::NewChannelName;
    }

    pub fn create_new_channel(&mut self) {
        let Some(runner) = self.runner.clone() else {
            return;
        };
        let name = self.new_channel_name.trim().to_string();
        if name.is_empty() {
            self.set_banner(BannerTone::Warning, "Informe um nome para o canal.");
            return;
        }
        let slug_opt = Some(self.new_channel_slug.trim())
            .filter(|s| !s.is_empty())
            .map(ToString::to_string);
        let desc_opt = Some(self.new_channel_desc.trim())
            .filter(|s| !s.is_empty())
            .map(ToString::to_string);
        let daily_budget = self.new_channel_budget.trim().parse::<f64>().ok();
        let max_job = self.new_channel_max_job.trim().parse::<f64>().ok();

        let input = CreateChannelInput {
            name,
            slug: slug_opt,
            description: desc_opt,
            language: Some("pt-BR".to_string()),
            daily_budget_usd: daily_budget,
            max_job_cost_usd: max_job,
            default_model: None,
        };

        match self.runtime.block_on(runner.create_channel(input)) {
            Ok(cfg) => {
                let slug = cfg.slug.clone();
                self.show_new_channel_modal = false;
                self.active_input = ActiveInput::None;
                self.selected_channel = Some(slug.clone());
                self.new_job_channel_slug = slug.clone();
                self.agents_editor.channel_slug = slug.clone();
                self.refresh_all();
                self.set_banner(
                    BannerTone::Success,
                    format!("Canal '{}' (#{}) criado com equipe padrão de 4 agentes!", cfg.name, slug),
                );
            }
            Err(err) => {
                self.set_banner(BannerTone::Error, format!("Erro ao criar canal: {err}"));
            }
        }
    }

    pub fn delete_channel(&mut self, slug: &str) {
        let Some(runner) = self.runner.clone() else {
            return;
        };
        match self.runtime.block_on(runner.delete_channel(slug)) {
            Ok(()) => {
                if self.selected_channel.as_deref() == Some(slug) {
                    self.selected_channel = None;
                }
                self.refresh_all();
                self.set_banner(
                    BannerTone::Warning,
                    format!("Canal '#{slug}' removido."),
                );
            }
            Err(err) => {
                self.set_banner(BannerTone::Error, format!("Erro ao excluir canal: {err}"));
            }
        }
    }

    // -------------------------------------------------------------------------
    // Ciclos: Criar, Rodar, Aprovar, Refazer, Descartar & Limpar Contexto
    // -------------------------------------------------------------------------

    pub fn open_new_job_modal(&mut self) {
        if self.new_job_channel_slug.is_empty() {
            self.new_job_channel_slug = self
                .selected_channel
                .clone()
                .or_else(|| self.channels.first().map(|c| c.slug.clone()))
                .unwrap_or_default();
        }
        self.new_job_topic.clear();
        self.new_job_brief.clear();
        self.new_job_url.clear();
        self.show_new_job_modal = true;
        self.active_input = ActiveInput::NewJobTopic;
    }

    pub fn create_and_run_job(&mut self) {
        let Some(runner) = self.runner.clone() else {
            return;
        };

        let channel_slug = if !self.new_job_channel_slug.is_empty() {
            self.new_job_channel_slug.clone()
        } else if let Some(first) = self.channels.first() {
            first.slug.clone()
        } else {
            self.set_banner(
                BannerTone::Warning,
                "Crie um canal primeiro antes de iniciar um vídeo.",
            );
            return;
        };

        let topic = Some(self.new_job_topic.trim())
            .filter(|s| !s.is_empty())
            .map(ToString::to_string);
        let brief = Some(self.new_job_brief.trim())
            .filter(|s| !s.is_empty())
            .map(ToString::to_string);
        let source_url = Some(self.new_job_url.trim())
            .filter(|s| !s.is_empty())
            .map(ToString::to_string);

        let req = CreateJobRequest {
            channel_slug: channel_slug.clone(),
            topic,
            brief,
            source_url,
            auto_run: Some(true),
        };

        self.show_new_job_modal = false;
        self.new_job_topic.clear();
        self.new_job_brief.clear();
        self.new_job_url.clear();
        self.active_input = ActiveInput::None;
        self.is_busy = true;
        self.busy_label = Some(format!("Iniciando ciclo em #{channel_slug}..."));
        self.screen = Screen::Productions;

        let tx = self.bg_tx.clone();
        self.runtime.spawn(async move {
            let msg = match runner.create_job(req).await {
                Ok(job) => {
                    let job_id = job.id.clone();
                    match runner.run_job(&job_id).await {
                        Ok(updated) => BgMessage::JobActionDone {
                            select_job_id: Some(job_id),
                            tone: BannerTone::Success,
                            message: format!(
                                "Ciclo '{}' — status: {}.",
                                updated.id,
                                crate::theme::status_label(&updated.status)
                            ),
                        },
                        Err(err) => BgMessage::JobActionDone {
                            select_job_id: Some(job_id),
                            tone: BannerTone::Warning,
                            message: format!("Ciclo pausou com erro: {err}"),
                        },
                    }
                }
                Err(err) => BgMessage::JobActionDone {
                    select_job_id: None,
                    tone: BannerTone::Error,
                    message: format!("Falha ao criar ciclo: {err}"),
                },
            };
            let _ = tx.send(msg);
        });
    }

    pub fn run_job_by_id(&mut self, job_id: &str) {
        let Some(runner) = self.runner.clone() else {
            return;
        };
        if self.is_busy {
            self.set_banner(BannerTone::Warning, "Já existe uma operação em andamento.");
            return;
        }
        let job_id_owned = job_id.to_string();
        self.is_busy = true;
        self.busy_label = Some(format!("Executando ciclo {job_id_owned}..."));
        let tx = self.bg_tx.clone();
        self.runtime.spawn(async move {
            let msg = match runner.run_job(&job_id_owned).await {
                Ok(updated) => BgMessage::JobActionDone {
                    select_job_id: Some(updated.id.clone()),
                    tone: BannerTone::Success,
                    message: format!(
                        "Ciclo '{}' — {}.",
                        updated.id,
                        crate::theme::status_label(&updated.status)
                    ),
                },
                Err(err) => BgMessage::JobActionDone {
                    select_job_id: Some(job_id_owned),
                    tone: BannerTone::Warning,
                    message: format!("Execução pausou com erro: {err}"),
                },
            };
            let _ = tx.send(msg);
        });
    }

    pub fn approve_current_checkpoint(&mut self) {
        let Some(runner) = self.runner.clone() else {
            return;
        };
        let Some(detail) = self.selected_job_detail.clone() else {
            self.set_banner(BannerTone::Warning, "Selecione um ciclo primeiro.");
            return;
        };
        let Some(agent_id) = resolve_action_agent_id(&detail.stages) else {
            self.set_banner(BannerTone::Info, "Nenhum agente aguardando aprovação.");
            return;
        };

        // Se o arquivo do agente estiver aberto/editado no editor, grava junto
        let edited_content = if self.bus_file_editing {
            let target_output = self
                .selected_job_agents
                .iter()
                .find(|a| a.id == agent_id)
                .map(|a| a.output_file.as_str());
            if target_output.is_some() && target_output == self.selected_bus_filename.as_deref() {
                Some(self.bus_file_editor.clone())
            } else {
                None
            }
        } else {
            None
        };

        let req = ApproveStageRequest {
            edited_content,
            auto_continue: Some(true),
            note: Some("Aprovado no DarkStudio".to_string()),
            ..Default::default()
        };

        self.bus_file_editing = false;
        self.is_busy = true;
        self.busy_label = Some(format!("Aprovando '{agent_id}' e avançando ciclo..."));
        let job_id = detail.job.id.clone();
        let tx = self.bg_tx.clone();
        self.runtime.spawn(async move {
            let msg = match runner.approve_stage(&job_id, &agent_id, req).await {
                Ok(updated) => BgMessage::JobActionDone {
                    select_job_id: Some(updated.id.clone()),
                    tone: BannerTone::Success,
                    message: format!(
                        "Agente '{agent_id}' aprovado! Ciclo em '{}'.",
                        crate::theme::status_label(&updated.status)
                    ),
                },
                Err(err) => BgMessage::JobActionDone {
                    select_job_id: Some(job_id),
                    tone: BannerTone::Error,
                    message: format!("Erro ao aprovar '{agent_id}': {err}"),
                },
            };
            let _ = tx.send(msg);
        });
    }

    pub fn retry_current_checkpoint(&mut self) {
        let Some(runner) = self.runner.clone() else {
            return;
        };
        let Some(detail) = self.selected_job_detail.clone() else {
            return;
        };
        let Some(agent_id) = resolve_action_agent_id(&detail.stages) else {
            self.set_banner(BannerTone::Info, "Nenhum agente disponível para refazer.");
            return;
        };
        let note = Some(self.retry_note_input.trim())
            .filter(|s| !s.is_empty())
            .map(ToString::to_string);

        let req = RetryStageRequest {
            note,
            auto_run: Some(true),
        };
        self.retry_note_input.clear();
        self.is_busy = true;
        self.busy_label = Some(format!("Reexecutando agente '{agent_id}'..."));
        let job_id = detail.job.id.clone();
        let tx = self.bg_tx.clone();
        self.runtime.spawn(async move {
            let msg = match runner.retry_stage(&job_id, &agent_id, req).await {
                Ok(updated) => BgMessage::JobActionDone {
                    select_job_id: Some(updated.id.clone()),
                    tone: BannerTone::Info,
                    message: format!(
                        "Agente '{agent_id}' reexecutado ({}).",
                        crate::theme::status_label(&updated.status)
                    ),
                },
                Err(err) => BgMessage::JobActionDone {
                    select_job_id: Some(job_id),
                    tone: BannerTone::Error,
                    message: format!("Erro ao refazer '{agent_id}': {err}"),
                },
            };
            let _ = tx.send(msg);
        });
    }

    pub fn discard_current_job(&mut self) {
        let Some(runner) = self.runner.clone() else {
            return;
        };
        let Some(detail) = self.selected_job_detail.clone() else {
            return;
        };
        let agent_id = resolve_action_agent_id(&detail.stages)
            .unwrap_or_else(|| "ciclo".to_string());

        let req = ApproveStageRequest {
            discard: Some(true),
            discard_reason: Some("Descartado manualmente pelo usuário".to_string()),
            auto_continue: Some(false),
            ..Default::default()
        };

        self.is_busy = true;
        self.busy_label = Some("Descartando ciclo e limpando contexto...".to_string());
        let job_id = detail.job.id.clone();
        let tx = self.bg_tx.clone();
        self.runtime.spawn(async move {
            let msg = match runner.approve_stage(&job_id, &agent_id, req).await {
                Ok(_) => BgMessage::JobActionDone {
                    select_job_id: Some(job_id.clone()),
                    tone: BannerTone::Warning,
                    message: format!("Ciclo '{job_id}' descartado e contextos limpos."),
                },
                Err(err) => BgMessage::JobActionDone {
                    select_job_id: Some(job_id),
                    tone: BannerTone::Error,
                    message: format!("Erro ao descartar ciclo: {err}"),
                },
            };
            let _ = tx.send(msg);
        });
    }

    pub fn clear_current_cycle_context(&mut self) {
        let Some(runner) = self.runner.clone() else {
            return;
        };
        let Some(detail) = self.selected_job_detail.clone() else {
            self.set_banner(BannerTone::Warning, "Selecione um ciclo para limpar o contexto.");
            return;
        };

        match self
            .runtime
            .block_on(runner.clear_cycle_contexts(&detail.job.id, "manual_ui"))
        {
            Ok(report) => {
                self.refresh_all();
                self.set_banner(
                    BannerTone::Success,
                    format!(
                        "Contexto limpo para {} agente(s)! Restantes: {} ativos, {} arquivos temporários.",
                        report.agents_cleared.len(),
                        report.remaining_active_contexts,
                        report.remaining_session_files
                    ),
                );
            }
            Err(err) => {
                self.set_banner(BannerTone::Error, format!("Erro ao limpar contexto: {err}"));
            }
        }
    }

    // -------------------------------------------------------------------------
    // Editor de Agentes (CRUD + Skills Permitidas + Arquivos `bus/` + DAG)
    // -------------------------------------------------------------------------

    pub fn load_agents_for_channel(&mut self, channel_slug: &str) {
        let Some(runner) = &self.runner else {
            return;
        };
        let agents = runner.list_channel_agents(channel_slug).unwrap_or_default();
        self.agents_editor.channel_slug = channel_slug.to_string();
        self.agents_editor.agents = agents;
        let idx = self
            .agents_editor
            .selected_idx
            .filter(|&i| i < self.agents_editor.agents.len())
            .or_else(|| (!self.agents_editor.agents.is_empty()).then_some(0));
        if let Some(i) = idx {
            self.select_agent_in_editor(i);
        } else {
            self.agents_editor.selected_idx = None;
        }
    }

    pub fn select_agent_in_editor(&mut self, idx: usize) {
        if let Some(ag) = self.agents_editor.agents.get(idx).cloned() {
            self.agents_editor.selected_idx = Some(idx);
            self.agents_editor.is_new = false;
            self.agents_editor.draft_id = ag.id;
            self.agents_editor.draft_name = ag.name;
            self.agents_editor.draft_role = ag.role;
            self.agents_editor.draft_kind = ag.kind;
            self.agents_editor.draft_enabled = ag.enabled;
            self.agents_editor.draft_depends_on = ag.depends_on;
            self.agents_editor.draft_instructions = ag.instructions;
            self.agents_editor.draft_allowed_skills = ag.allowed_skills;
            self.agents_editor.draft_model = ag.model.unwrap_or_default();
            self.agents_editor.draft_output_file = ag.output_file;
            self.agents_editor.draft_input_files = ag.input_files;
            self.agents_editor.draft_handoff_to = ag.handoff_to;
            self.agents_editor.draft_requires_approval = ag.requires_approval;
            self.agents_editor.draft_include_channel_rules = ag.include_channel_rules;
            self.active_input = ActiveInput::None;
        }
    }

    pub fn start_new_agent_in_editor(&mut self) {
        let next_num = self.agents_editor.agents.len() + 1;
        let prev_agent = self.agents_editor.agents.last().cloned();
        let default_inputs = match &prev_agent {
            Some(prev) => vec!["00_brief.md".to_string(), prev.output_file.clone()],
            None => vec!["00_brief.md".to_string()],
        };
        let default_deps = match &prev_agent {
            Some(prev) => vec![prev.id.clone()],
            None => Vec::new(),
        };

        self.agents_editor.selected_idx = None;
        self.agents_editor.is_new = true;
        self.agents_editor.draft_id = format!("agente_{next_num}");
        self.agents_editor.draft_name = format!("Novo Agente {next_num}");
        self.agents_editor.draft_role = "Etapa personalizada do fluxo".to_string();
        self.agents_editor.draft_kind = AgentKind::Llm;
        self.agents_editor.draft_enabled = true;
        self.agents_editor.draft_depends_on = default_deps;
        self.agents_editor.draft_instructions =
            "Leia os arquivos recebidos e gere sua entrega estruturada em Markdown.".to_string();
        self.agents_editor.draft_allowed_skills.clear();
        self.agents_editor.draft_model.clear();
        self.agents_editor.draft_output_file = format!("{next_num:02}_entrega.md");
        self.agents_editor.draft_input_files = default_inputs;
        self.agents_editor.draft_handoff_to.clear();
        self.agents_editor.draft_requires_approval = false;
        self.agents_editor.draft_include_channel_rules = true;
        self.active_input = ActiveInput::AgentName;
    }

    pub fn toggle_agent_draft_skill(&mut self, skill_id: &str) {
        if let Some(pos) = self
            .agents_editor
            .draft_allowed_skills
            .iter()
            .position(|s| s == skill_id)
        {
            self.agents_editor.draft_allowed_skills.remove(pos);
        } else {
            self.agents_editor
                .draft_allowed_skills
                .push(skill_id.to_string());
        }
    }

    pub fn toggle_agent_draft_dep(&mut self, dep_id: &str) {
        if dep_id == self.agents_editor.draft_id {
            return;
        }
        if let Some(pos) = self
            .agents_editor
            .draft_depends_on
            .iter()
            .position(|d| d == dep_id)
        {
            self.agents_editor.draft_depends_on.remove(pos);
        } else {
            self.agents_editor.draft_depends_on.push(dep_id.to_string());
        }
    }

    pub fn toggle_agent_draft_input_file(&mut self, filename: &str) {
        if let Some(pos) = self
            .agents_editor
            .draft_input_files
            .iter()
            .position(|f| f == filename)
        {
            self.agents_editor.draft_input_files.remove(pos);
        } else {
            self.agents_editor
                .draft_input_files
                .push(filename.to_string());
        }
    }

    pub fn toggle_agent_draft_handoff(&mut self, recipient_id: &str) {
        if recipient_id == self.agents_editor.draft_id {
            return;
        }
        if let Some(pos) = self
            .agents_editor
            .draft_handoff_to
            .iter()
            .position(|h| h == recipient_id)
        {
            self.agents_editor.draft_handoff_to.remove(pos);
        } else {
            self.agents_editor
                .draft_handoff_to
                .push(recipient_id.to_string());
        }
    }

    pub fn save_current_agent_in_editor(&mut self) {
        let Some(runner) = self.runner.clone() else {
            return;
        };
        let channel_slug = self.agents_editor.channel_slug.clone();
        if channel_slug.is_empty() {
            self.set_banner(BannerTone::Warning, "Selecione um canal para salvar o agente.");
            return;
        }

        let clean_name = self.agents_editor.draft_name.trim().to_string();
        let clean_id = {
            let s = sanitize_slug(&self.agents_editor.draft_id);
            if s.is_empty() {
                sanitize_slug(&clean_name)
            } else {
                s
            }
        };
        if clean_name.is_empty() || clean_id.is_empty() {
            self.set_banner(BannerTone::Warning, "Nome e ID do agente são obrigatórios.");
            return;
        }

        let order = if let Some(idx) = self.agents_editor.selected_idx {
            self.agents_editor
                .agents
                .get(idx)
                .map(|a| a.order)
                .unwrap_or(idx + 1)
        } else {
            self.agents_editor.agents.len() + 1
        };

        let existing_meta = self
            .agents_editor
            .selected_idx
            .and_then(|idx| self.agents_editor.agents.get(idx));

        let updated_agent = AgentDefinition {
            id: clean_id.clone(),
            name: clean_name.clone(),
            role: self.agents_editor.draft_role.trim().to_string(),
            kind: self.agents_editor.draft_kind,
            enabled: self.agents_editor.draft_enabled,
            order,
            depends_on: self.agents_editor.draft_depends_on.clone(),
            instructions: self.agents_editor.draft_instructions.trim().to_string(),
            allowed_skills: self.agents_editor.draft_allowed_skills.clone(),
            model: Some(self.agents_editor.draft_model.trim())
                .filter(|s| !s.is_empty())
                .map(ToString::to_string),
            max_tokens: existing_meta.map(|a| a.max_tokens).unwrap_or(3072),
            temperature: existing_meta.and_then(|a| a.temperature).or(Some(0.6)),
            input_files: self.agents_editor.draft_input_files.clone(),
            output_file: self.agents_editor.draft_output_file.trim().to_string(),
            handoff_to: self.agents_editor.draft_handoff_to.clone(),
            requires_approval: self.agents_editor.draft_requires_approval,
            include_channel_rules: self.agents_editor.draft_include_channel_rules,
        };

        let mut list = self.agents_editor.agents.clone();
        if let Some(idx) = self.agents_editor.selected_idx {
            if idx < list.len() {
                list[idx] = updated_agent;
            }
        } else {
            list.push(updated_agent);
        }

        match runner.save_channel_agents(&channel_slug, &list) {
            Ok(saved) => {
                self.agents_editor.agents = saved;
                if let Some(new_idx) = self
                    .agents_editor
                    .agents
                    .iter()
                    .position(|a| a.id == clean_id)
                {
                    self.select_agent_in_editor(new_idx);
                }
                self.refresh_all();
                self.set_banner(
                    BannerTone::Success,
                    format!("Agente '{clean_name}' salvo em #{channel_slug}!"),
                );
            }
            Err(err) => {
                self.set_banner(BannerTone::Error, format!("Falha ao salvar agente: {err}"));
            }
        }
    }

    pub fn delete_selected_agent_in_editor(&mut self) {
        let Some(runner) = self.runner.clone() else {
            return;
        };
        let Some(idx) = self.agents_editor.selected_idx else {
            return;
        };
        if self.agents_editor.agents.len() <= 1 {
            self.set_banner(
                BannerTone::Warning,
                "O canal precisa manter pelo menos 1 agente configurado.",
            );
            return;
        }
        let removed_id = self.agents_editor.agents[idx].id.clone();
        let mut list = self.agents_editor.agents.clone();
        list.remove(idx);
        // Clean dangling dependency/handoff references automatically
        for (i, ag) in list.iter_mut().enumerate() {
            ag.order = i + 1;
            ag.depends_on.retain(|d| d != &removed_id);
            ag.handoff_to.retain(|h| h != &removed_id);
        }

        let slug = self.agents_editor.channel_slug.clone();
        match runner.save_channel_agents(&slug, &list) {
            Ok(saved) => {
                self.agents_editor.agents = saved;
                self.agents_editor.selected_idx = Some(0);
                self.select_agent_in_editor(0);
                self.refresh_all();
                self.set_banner(
                    BannerTone::Warning,
                    format!("Agente '{removed_id}' removido de #{slug}."),
                );
            }
            Err(err) => {
                self.set_banner(BannerTone::Error, format!("Erro ao remover agente: {err}"));
            }
        }
    }

    pub fn move_selected_agent(&mut self, delta: isize) {
        let Some(runner) = self.runner.clone() else {
            return;
        };
        let Some(idx) = self.agents_editor.selected_idx else {
            return;
        };
        let target = idx as isize + delta;
        if target < 0 || target >= self.agents_editor.agents.len() as isize {
            return;
        }
        let target_idx = target as usize;
        let mut list = self.agents_editor.agents.clone();
        list.swap(idx, target_idx);
        for (i, ag) in list.iter_mut().enumerate() {
            ag.order = i + 1;
        }
        let slug = self.agents_editor.channel_slug.clone();
        match runner.save_channel_agents(&slug, &list) {
            Ok(saved) => {
                self.agents_editor.agents = saved;
                self.select_agent_in_editor(target_idx);
            }
            Err(err) => {
                self.set_banner(BannerTone::Error, format!("Erro ao reordenar: {err}"));
            }
        }
    }

    // -------------------------------------------------------------------------
    // Biblioteca de Skills (CRUD + Atribuição direta por Agente)
    // -------------------------------------------------------------------------

    pub fn refresh_skills(&mut self) {
        let Some(runner) = &self.runner else {
            return;
        };
        let skills = runner.list_skills(None).unwrap_or_default();
        self.skills_editor.skills = skills;

        if !self.skills_editor.is_new {
            let filtered = self.filtered_skill_indices();
            let idx = self
                .skills_editor
                .selected_idx
                .filter(|i| *i < self.skills_editor.skills.len() && filtered.contains(i))
                .or_else(|| filtered.first().copied());
            if let Some(i) = idx {
                self.select_skill_in_editor(i);
            } else {
                self.skills_editor.selected_idx = None;
            }
        }
    }

    pub fn filtered_skill_indices(&self) -> Vec<usize> {
        self.skills_editor
            .skills
            .iter()
            .enumerate()
            .filter(|(_, s)| {
                let channel_ok = match (&self.selected_channel, &s.scope) {
                    (Some(sel), SkillScope::Channel(ch)) => ch == sel,
                    _ => true,
                };
                if !channel_ok {
                    return false;
                }
                match self.skills_editor.scope_filter {
                    SkillScopeFilter::All => true,
                    SkillScopeFilter::Global => matches!(s.scope, SkillScope::Global),
                    SkillScopeFilter::Channel => matches!(s.scope, SkillScope::Channel(_)),
                    SkillScopeFilter::Hermes => matches!(s.scope, SkillScope::Hermes),
                }
            })
            .map(|(i, _)| i)
            .collect()
    }

    pub fn select_skill_in_editor(&mut self, idx: usize) {
        if let Some(sk) = self.skills_editor.skills.get(idx).cloned() {
            let body = darkops_core::config::read_skill_body(&sk.path).unwrap_or_default();
            self.skills_editor.selected_idx = Some(idx);
            self.skills_editor.is_new = false;
            self.skills_editor.draft_scope = sk.scope;
            self.skills_editor.draft_slug = sk.slug;
            self.skills_editor.draft_name = sk.name;
            self.skills_editor.draft_category = sk.category;
            self.skills_editor.draft_description = sk.description;
            self.skills_editor.draft_body = body;
            self.active_input = ActiveInput::None;
        }
    }

    pub fn start_new_skill(&mut self, scope: SkillScope) {
        self.skills_editor.selected_idx = None;
        self.skills_editor.is_new = true;
        self.skills_editor.draft_scope = scope;
        self.skills_editor.draft_slug.clear();
        self.skills_editor.draft_name.clear();
        self.skills_editor.draft_category = "geral".to_string();
        self.skills_editor.draft_description.clear();
        self.skills_editor.draft_body = "# Nova Skill\n\nDescreva aqui as regras, formato de saída e boas práticas que o agente autorizado deve seguir.".to_string();
        self.active_input = ActiveInput::SkillName;
    }

    pub fn save_current_skill(&mut self) {
        let Some(runner) = self.runner.clone() else {
            return;
        };
        let scope = self.skills_editor.draft_scope.clone();
        let slug = self.skills_editor.draft_slug.clone();
        let name = self.skills_editor.draft_name.clone();
        let category = self.skills_editor.draft_category.clone();
        let desc = self.skills_editor.draft_description.clone();
        let body = self.skills_editor.draft_body.clone();

        match runner.save_skill(&scope, &slug, &name, &category, &desc, &body) {
            Ok(saved) => {
                self.skills_editor.is_new = false;
                self.active_input = ActiveInput::None;
                self.refresh_skills();
                if let Some(pos) = self
                    .skills_editor
                    .skills
                    .iter()
                    .position(|s| s.id == saved.id)
                {
                    self.select_skill_in_editor(pos);
                }
                self.set_banner(
                    BannerTone::Success,
                    format!("Skill '{}' ({}) salva!", saved.name, saved.id),
                );
            }
            Err(err) => {
                self.set_banner(BannerTone::Error, format!("Erro ao salvar skill: {err}"));
            }
        }
    }

    pub fn delete_selected_skill(&mut self) {
        let Some(runner) = self.runner.clone() else {
            return;
        };
        let Some(idx) = self.skills_editor.selected_idx else {
            return;
        };
        let Some(sk) = self.skills_editor.skills.get(idx).cloned() else {
            return;
        };

        match runner.delete_skill(&sk.path) {
            Ok(()) => {
                self.skills_editor.selected_idx = None;
                self.refresh_skills();
                self.set_banner(
                    BannerTone::Warning,
                    format!("Skill '{}' removida do disco.", sk.name),
                );
            }
            Err(err) => {
                self.set_banner(BannerTone::Error, format!("Erro ao excluir skill: {err}"));
            }
        }
    }

    pub fn toggle_skill_access_for_agent(&mut self, agent_idx: usize, skill_id: &str) {
        let Some(runner) = self.runner.clone() else {
            return;
        };
        let slug = self.agents_editor.channel_slug.clone();
        let mut list = self.agents_editor.agents.clone();
        let Some(ag) = list.get_mut(agent_idx) else {
            return;
        };

        if let Some(pos) = ag.allowed_skills.iter().position(|s| s == skill_id) {
            ag.allowed_skills.remove(pos);
        } else {
            ag.allowed_skills.push(skill_id.to_string());
        }

        match runner.save_channel_agents(&slug, &list) {
            Ok(saved) => {
                self.agents_editor.agents = saved;
                if self.agents_editor.selected_idx == Some(agent_idx) {
                    self.select_agent_in_editor(agent_idx);
                }
            }
            Err(err) => {
                self.set_banner(
                    BannerTone::Error,
                    format!("Erro ao atualizar permissão da skill: {err}"),
                );
            }
        }
    }

    // -------------------------------------------------------------------------
    // Integrações, Doctor, Áudio, Regras do Canal & Atalhos de Teclado
    // -------------------------------------------------------------------------

    pub fn toggle_dry_run(&mut self) {
        self.dry_run = !self.dry_run;
        if let Some(old_runner) = &self.runner {
            let db = old_runner.db().clone();
            let cfg = RuntimeConfig::from_env();
            let clients = Clients::from_runtime(&cfg);
            self.runner = Some(
                PipelineRunner::new(db, cfg, clients, self.event_tx.clone())
                    .with_dry_run(self.dry_run),
            );
        }
        if self.dry_run {
            self.set_banner(
                BannerTone::Info,
                "Modo DRY-RUN ativado — execução simulada sem gastar créditos de API.",
            );
        } else {
            self.set_banner(
                BannerTone::Warning,
                "Modo PRODUÇÃO ativado — chamadas reais às APIs configuradas no .env.",
            );
        }
    }

    pub fn open_selected_job_folder(&mut self) {
        let Some(detail) = &self.selected_job_detail else {
            self.set_banner(BannerTone::Warning, "Nenhum ciclo selecionado.");
            return;
        };
        let path = PathBuf::from(&detail.job.work_dir);
        if !path.exists() {
            let _ = std::fs::create_dir_all(&path);
        }
        #[cfg(windows)]
        let res = std::process::Command::new("explorer").arg(&path).spawn();
        #[cfg(target_os = "macos")]
        let res = std::process::Command::new("open").arg(&path).spawn();
        #[cfg(all(unix, not(target_os = "macos")))]
        let res = std::process::Command::new("xdg-open").arg(&path).spawn();

        match res {
            Ok(_) => self.set_banner(BannerTone::Info, format!("Pasta aberta: {}", path.display())),
            Err(err) => self.set_banner(BannerTone::Error, format!("Falha ao abrir pasta: {err}")),
        }
    }

    pub fn play_audio_preview(&mut self) {
        if self.audio_player.is_playing() {
            self.audio_player.stop();
            self.set_banner(BannerTone::Info, "Áudio interrompido.");
            return;
        }
        let Some(path) = self.audio_preview_path.clone() else {
            self.set_banner(BannerTone::Warning, "Nenhuma prévia de áudio gerada neste ciclo.");
            return;
        };
        if self.audio_preview_is_dry_run {
            self.set_banner(
                BannerTone::Warning,
                "Modo Dry-Run: áudio gerado é apenas placeholder sem faixa MP3 real.",
            );
            return;
        }
        self.audio_player.play(path.clone());
        self.set_banner(BannerTone::Success, format!("Reproduzindo: {}", path.display()));
    }

    pub fn is_audio_playing(&self) -> bool {
        self.audio_player.is_playing()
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
            return;
        };
        let slug = self.pitfall_channel_slug.clone();
        if slug.is_empty() {
            self.set_banner(BannerTone::Warning, "Selecione um canal primeiro.");
            return;
        }
        let custom = self.pitfall_custom_text.trim().to_string();
        let feedback = if !custom.is_empty() {
            custom
        } else {
            GENERIC_RULE_PRESETS
                .get(self.pitfall_selected_preset)
                .copied()
                .unwrap_or(GENERIC_RULE_PRESETS[0])
                .1
                .to_string()
        };

        match self
            .runtime
            .block_on(runner.consolidate_pitfall(&slug, &feedback))
        {
            Ok(resp) => {
                self.pitfall_custom_text.clear();
                self.active_input = ActiveInput::None;
                let msg = format!(
                    "Regra salva em #{} ({}/{}): {}",
                    resp.channel_slug, resp.total_rules, MAX_PITFALL_RULES, resp.consolidated_rule
                );
                self.pitfall_last_result = Some(resp);
                self.reload_pitfalls_for_modal();
                self.set_banner(BannerTone::Success, msg);
            }
            Err(err) => {
                self.set_banner(BannerTone::Error, format!("Erro ao salvar regra: {err}"));
            }
        }
    }

    pub fn refresh_env_report(&mut self) {
        self.env_report = diagnose_environment();
        self.integrations.ai_providers = inspect_ai_providers();
        self.integrations.service_apis = inspect_service_apis();
    }

    pub fn reload_runner_clients(&mut self) {
        if let Some(old_runner) = &self.runner {
            let db = old_runner.db().clone();
            let cfg = RuntimeConfig::from_env();
            let clients = Clients::from_runtime(&cfg);
            self.runner = Some(
                PipelineRunner::new(db, cfg, clients, self.event_tx.clone())
                    .with_dry_run(self.dry_run),
            );
        }
        self.refresh_env_report();
    }

    pub fn select_ai_provider(&mut self, idx: usize) {
        if let Some(prov) = self.integrations.ai_providers.get(idx) {
            self.integrations.selected_provider_idx = idx;
            self.integrations.provider_key_input.clear();
            self.integrations.provider_url_input = prov.base_url.clone();
            self.integrations.provider_model_input = prov.primary_model.clone();
            self.active_input = ActiveInput::None;
        }
    }

    pub fn save_and_activate_ai_provider(&mut self) {
        let Some(preset) = AI_PROVIDER_PRESETS.get(self.integrations.selected_provider_idx) else {
            return;
        };
        let key_opt = Some(self.integrations.provider_key_input.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let url_opt = Some(self.integrations.provider_url_input.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let model_opt = Some(self.integrations.provider_model_input.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty());

        let env_path = PathBuf::from(".env");
        let ch_dir = self
            .integrations
            .sync_provider_models_to_channels
            .then(|| PathBuf::from("./channels"));

        match activate_ai_provider(
            &env_path,
            preset.id,
            key_opt,
            url_opt,
            model_opt,
            ch_dir.as_deref(),
        ) {
            Ok(msg) => {
                self.integrations.provider_key_input.clear();
                self.active_input = ActiveInput::None;
                self.reload_runner_clients();
                self.refresh_all();
                self.set_banner(BannerTone::Success, msg);
            }
            Err(err) => {
                self.set_banner(BannerTone::Error, format!("Falha ao salvar provedor: {err}"));
            }
        }
    }

    pub fn test_selected_ai_provider_async(&mut self) {
        let Some(prov) = self
            .integrations
            .ai_providers
            .get(self.integrations.selected_provider_idx)
        else {
            return;
        };
        if self.is_busy {
            return;
        }
        let provider_id = prov.id.clone();
        let env_key_name = prov.env_key.clone();
        let base_url = if self.integrations.provider_url_input.trim().is_empty() {
            prov.base_url.clone()
        } else {
            self.integrations.provider_url_input.trim().to_string()
        };
        let typed_key = self.integrations.provider_key_input.trim().to_string();
        let resolved_key = if !typed_key.is_empty() {
            Some(typed_key)
        } else {
            std::env::var(&env_key_name)
                .ok()
                .filter(|s| !s.trim().is_empty())
        };

        self.is_busy = true;
        self.busy_label = Some(format!("Testando {}...", prov.name));
        let tx = self.bg_tx.clone();
        self.runtime.spawn(async move {
            let (ok, message) =
                test_ai_provider_connection(&provider_id, &base_url, resolved_key.as_deref()).await;
            let _ = tx.send(BgMessage::ToolInstallDone {
                tone: if ok {
                    BannerTone::Success
                } else {
                    BannerTone::Warning
                },
                message,
            });
        });
    }

    pub fn select_service_api(&mut self, idx: usize) {
        if let Some(svc) = self.integrations.service_apis.get(idx) {
            self.integrations.selected_service_idx = idx;
            self.integrations.service_key_input.clear();
            self.integrations.service_url_input = svc.current_url.clone();
            self.active_input = ActiveInput::None;
        }
    }

    pub fn apply_service_alt_url(&mut self) {
        if let Some(svc) = self
            .integrations
            .service_apis
            .get(self.integrations.selected_service_idx)
        {
            if let Some(alt) = &svc.alt_url_value {
                self.integrations.service_url_input = alt.clone();
            }
        }
    }

    pub fn save_selected_service_api(&mut self) {
        let Some(svc) = self
            .integrations
            .service_apis
            .get(self.integrations.selected_service_idx)
            .cloned()
        else {
            return;
        };
        let key_opt = Some(self.integrations.service_key_input.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let url_opt = Some(self.integrations.service_url_input.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty());

        match save_service_api_config(&PathBuf::from(".env"), &svc.id, key_opt, url_opt) {
            Ok(msg) => {
                self.integrations.service_key_input.clear();
                self.active_input = ActiveInput::None;
                self.reload_runner_clients();
                self.set_banner(BannerTone::Success, msg);
            }
            Err(err) => {
                self.set_banner(BannerTone::Error, format!("Erro ao salvar API: {err}"));
            }
        }
    }

    pub fn test_selected_service_api_async(&mut self) {
        let Some(svc) = self
            .integrations
            .service_apis
            .get(self.integrations.selected_service_idx)
        else {
            return;
        };
        if self.is_busy {
            return;
        }
        let svc_id = svc.id.clone();
        let key_env = svc.key_env.clone();
        let url = if self.integrations.service_url_input.trim().is_empty() {
            svc.current_url.clone()
        } else {
            self.integrations.service_url_input.trim().to_string()
        };
        let typed_key = self.integrations.service_key_input.trim().to_string();
        let resolved_key = if !typed_key.is_empty() {
            Some(typed_key)
        } else {
            std::env::var(&key_env).ok().filter(|s| !s.trim().is_empty())
        };

        self.is_busy = true;
        self.busy_label = Some(format!("Testando {}...", svc.name));
        let tx = self.bg_tx.clone();
        self.runtime.spawn(async move {
            let (ok, message) =
                test_service_api_connection(&svc_id, &url, resolved_key.as_deref()).await;
            let _ = tx.send(BgMessage::ToolInstallDone {
                tone: if ok {
                    BannerTone::Success
                } else {
                    BannerTone::Warning
                },
                message,
            });
        });
    }

    pub fn rescan_hermes_dir(&mut self) {
        let dir_str = self.integrations.hermes_dir_input.trim();
        let explicit = (!dir_str.is_empty()).then(|| PathBuf::from(dir_str));
        let scan = scan_hermes_installation(explicit.as_deref());
        if self.integrations.hermes_server_url_input.trim().is_empty() {
            self.integrations.hermes_server_url_input = scan.server_url.clone();
        }
        let msg = if scan.exists {
            format!(
                "Perfil Hermes detectado: {} chave(s), {} skill(s).",
                scan.secrets.len(),
                scan.skills.len()
            )
        } else {
            format!("Pasta '{}' não encontrada.", scan.hermes_dir)
        };
        let tone = if scan.exists {
            BannerTone::Success
        } else {
            BannerTone::Warning
        };
        self.integrations.hermes_scan = scan;
        self.set_banner(tone, msg);
    }

    pub fn ping_hermes_server_async(&mut self) {
        if self.is_busy {
            return;
        }
        let url = self.integrations.hermes_server_url_input.trim().to_string();
        let typed_key = self.integrations.hermes_server_key_input.trim().to_string();
        let key_opt = if !typed_key.is_empty() {
            Some(typed_key)
        } else {
            std::env::var("HERMES_API_KEY")
                .ok()
                .filter(|s| !s.trim().is_empty())
        };

        self.is_busy = true;
        self.busy_label = Some("Conectando ao servidor Hermes...".to_string());
        let tx = self.bg_tx.clone();
        self.runtime.spawn(async move {
            let status = test_hermes_server(&url, key_opt.as_deref()).await;
            let _ = tx.send(BgMessage::HermesPingDone { status });
        });
    }

    pub fn connect_to_hermes_server(&mut self) {
        let url = self.integrations.hermes_server_url_input.trim().to_string();
        let key = self.integrations.hermes_server_key_input.trim().to_string();
        let discovered_model = self
            .integrations
            .hermes_server_status
            .as_ref()
            .and_then(|st| st.models.first().cloned())
            .or_else(|| self.integrations.hermes_scan.default_model.clone());

        match activate_ai_provider(
            &PathBuf::from(".env"),
            "hermes_server",
            (!key.is_empty()).then_some(key.as_str()),
            (!url.is_empty()).then_some(url.as_str()),
            discovered_model.as_deref(),
            None,
        ) {
            Ok(_) => {
                self.integrations.hermes_server_key_input.clear();
                self.active_input = ActiveInput::None;
                self.reload_runner_clients();
                self.set_banner(
                    BannerTone::Success,
                    format!("DarkStudio conectado ao servidor Hermes ({url})!"),
                );
            }
            Err(err) => {
                self.set_banner(BannerTone::Error, format!("Falha ao conectar ao Hermes: {err}"));
            }
        }
    }

    pub fn execute_hermes_import(&mut self) {
        let dir_str = self.integrations.hermes_dir_input.trim().to_string();
        let explicit = (!dir_str.is_empty()).then(|| PathBuf::from(&dir_str));
        let skills_dir = self
            .runner
            .as_ref()
            .map(|r| r.runtime().skills_dir.clone())
            .unwrap_or_else(|| PathBuf::from("./skills"));

        let opts = HermesImportOptions {
            import_secrets_and_provider: self.integrations.hermes_import_secrets,
            import_models_to_channels: self.integrations.hermes_import_models,
            import_skills: self.integrations.hermes_import_skills,
            import_soul_to_pitfalls: self.integrations.hermes_import_soul,
            target_channel_slug: self.selected_channel.clone(),
            skills_dir: Some(skills_dir),
        };

        match import_from_hermes(
            explicit.as_deref(),
            &PathBuf::from(".env"),
            &PathBuf::from("./channels"),
            &opts,
        ) {
            Ok(res) => {
                let summary = res.summary.clone();
                self.integrations.hermes_last_import = Some(res);
                self.reload_runner_clients();
                self.refresh_all();
                self.set_banner(BannerTone::Success, summary);
            }
            Err(err) => {
                self.set_banner(BannerTone::Error, format!("Falha ao importar do Hermes: {err}"));
            }
        }
    }

    pub fn install_ffmpeg_async(&mut self) {
        if self.is_busy {
            return;
        }
        self.is_busy = true;
        self.busy_label = Some("Baixando FFmpeg portátil...".to_string());
        let tx = self.bg_tx.clone();
        self.runtime.spawn(async move {
            let msg = match install_ffmpeg_portable().await {
                Ok(path) => BgMessage::ToolInstallDone {
                    tone: BannerTone::Success,
                    message: format!("FFmpeg instalado em {}", path.display()),
                },
                Err(err) => BgMessage::ToolInstallDone {
                    tone: BannerTone::Error,
                    message: format!("Falha ao instalar FFmpeg: {err}"),
                },
            };
            let _ = tx.send(msg);
        });
    }

    pub fn install_blender_async(&mut self) {
        if self.is_busy {
            return;
        }
        self.is_busy = true;
        self.busy_label = Some("Instalando Blender...".to_string());
        let tx = self.bg_tx.clone();
        self.runtime.spawn(async move {
            let msg = match install_blender().await {
                Ok(ok) => BgMessage::ToolInstallDone {
                    tone: BannerTone::Success,
                    message: ok,
                },
                Err(err) => BgMessage::ToolInstallDone {
                    tone: BannerTone::Error,
                    message: format!("Falha ao instalar Blender: {err}"),
                },
            };
            let _ = tx.send(msg);
        });
    }

    pub fn save_selected_env_key(&mut self) {
        let Some(&(key, label)) = API_ENV_KEYS.get(self.selected_env_key_idx) else {
            return;
        };
        let value = self.env_key_input.trim().to_string();
        if value.is_empty() {
            self.set_banner(BannerTone::Warning, format!("Informe o valor de {key}."));
            return;
        }
        match save_env_key(&PathBuf::from(".env"), key, &value) {
            Ok(()) => {
                self.env_key_input.clear();
                self.active_input = ActiveInput::None;
                self.reload_runner_clients();
                self.set_banner(
                    BannerTone::Success,
                    format!("Chave {key} ({label}) salva no .env!"),
                );
            }
            Err(err) => {
                self.set_banner(BannerTone::Error, format!("Erro ao salvar .env: {err}"));
            }
        }
    }

    pub fn set_banner(&mut self, tone: BannerTone, message: impl Into<String>) {
        self.status_banner = Some(StatusBanner {
            tone,
            message: message.into(),
        });
    }

    fn active_input_mut(&mut self) -> Option<&mut String> {
        match self.active_input {
            ActiveInput::None => None,
            ActiveInput::Search => Some(&mut self.search_query),
            ActiveInput::NewJobTopic => Some(&mut self.new_job_topic),
            ActiveInput::NewJobBrief => Some(&mut self.new_job_brief),
            ActiveInput::NewJobUrl => Some(&mut self.new_job_url),
            ActiveInput::NewChannelName => Some(&mut self.new_channel_name),
            ActiveInput::NewChannelSlug => Some(&mut self.new_channel_slug),
            ActiveInput::NewChannelDesc => Some(&mut self.new_channel_desc),
            ActiveInput::NewChannelBudget => Some(&mut self.new_channel_budget),
            ActiveInput::NewChannelMaxJob => Some(&mut self.new_channel_max_job),
            ActiveInput::PitfallCustom => Some(&mut self.pitfall_custom_text),
            ActiveInput::RetryNote => Some(&mut self.retry_note_input),
            ActiveInput::BusFileEditor => Some(&mut self.bus_file_editor),
            ActiveInput::AgentName => Some(&mut self.agents_editor.draft_name),
            ActiveInput::AgentId => Some(&mut self.agents_editor.draft_id),
            ActiveInput::AgentRole => Some(&mut self.agents_editor.draft_role),
            ActiveInput::AgentModel => Some(&mut self.agents_editor.draft_model),
            ActiveInput::AgentOutputFile => Some(&mut self.agents_editor.draft_output_file),
            ActiveInput::AgentInstructions => Some(&mut self.agents_editor.draft_instructions),
            ActiveInput::SkillName => Some(&mut self.skills_editor.draft_name),
            ActiveInput::SkillSlug => Some(&mut self.skills_editor.draft_slug),
            ActiveInput::SkillCategory => Some(&mut self.skills_editor.draft_category),
            ActiveInput::SkillDesc => Some(&mut self.skills_editor.draft_description),
            ActiveInput::SkillBody => Some(&mut self.skills_editor.draft_body),
            ActiveInput::EnvKeyValue => Some(&mut self.env_key_input),
            ActiveInput::ProviderApiKey => Some(&mut self.integrations.provider_key_input),
            ActiveInput::ProviderBaseUrl => Some(&mut self.integrations.provider_url_input),
            ActiveInput::ProviderModel => Some(&mut self.integrations.provider_model_input),
            ActiveInput::ServiceApiKey => Some(&mut self.integrations.service_key_input),
            ActiveInput::ServiceBaseUrl => Some(&mut self.integrations.service_url_input),
            ActiveInput::HermesDirInput => Some(&mut self.integrations.hermes_dir_input),
            ActiveInput::HermesServerUrl => Some(&mut self.integrations.hermes_server_url_input),
            ActiveInput::HermesServerKey => Some(&mut self.integrations.hermes_server_key_input),
        }
    }

    pub fn paste_into_active_input(&mut self, text: &str) -> bool {
        let multiline = self.active_input.is_multiline();
        let clean: String = if multiline {
            text.replace("\r\n", "\n")
                .chars()
                .filter(|c| !c.is_control() || *c == '\n')
                .collect()
        } else {
            text.chars().filter(|c| !c.is_control()).collect()
        };
        if clean.is_empty() {
            return false;
        }
        let Some(target) = self.active_input_mut() else {
            return false;
        };
        target.push_str(&clean);
        true
    }

    pub fn clear_active_input(&mut self) -> bool {
        let Some(target) = self.active_input_mut() else {
            return false;
        };
        if target.is_empty() {
            return false;
        }
        target.clear();
        true
    }

    pub fn handle_global_shortcut(&mut self, key: &str, ctrl: bool) -> bool {
        if ctrl && key.eq_ignore_ascii_case("k") {
            self.active_input = ActiveInput::Search;
            return true;
        }
        if ctrl && key.eq_ignore_ascii_case("n") {
            self.open_new_job_modal();
            return true;
        }
        if ctrl && key.eq_ignore_ascii_case("p") {
            self.open_pitfall_modal();
            return true;
        }
        if ctrl && key == "enter" && self.screen == Screen::Productions {
            self.approve_current_checkpoint();
            return true;
        }

        if self.active_input != ActiveInput::None {
            if key == "tab" && self.show_new_job_modal {
                self.active_input = match self.active_input {
                    ActiveInput::NewJobTopic => ActiveInput::NewJobBrief,
                    ActiveInput::NewJobBrief => ActiveInput::NewJobUrl,
                    _ => ActiveInput::NewJobTopic,
                };
                return true;
            }
            if key == "tab" && self.show_new_channel_modal {
                self.active_input = match self.active_input {
                    ActiveInput::NewChannelName => ActiveInput::NewChannelSlug,
                    ActiveInput::NewChannelSlug => ActiveInput::NewChannelDesc,
                    ActiveInput::NewChannelDesc => ActiveInput::NewChannelBudget,
                    ActiveInput::NewChannelBudget => ActiveInput::NewChannelMaxJob,
                    _ => ActiveInput::NewChannelName,
                };
                return true;
            }
            return false;
        }

        if self.show_new_job_modal || self.show_new_channel_modal || self.show_pitfall_modal {
            if key == "escape" {
                self.show_new_job_modal = false;
                self.show_new_channel_modal = false;
                self.show_pitfall_modal = false;
                return true;
            }
            return false;
        }

        match key {
            "1" => {
                self.screen = Screen::Productions;
                true
            }
            "2" => {
                self.screen = Screen::Agents;
                true
            }
            "3" => {
                self.screen = Screen::Skills;
                true
            }
            "4" => {
                self.screen = Screen::Integrations;
                true
            }
            "5" => {
                self.screen = Screen::Settings;
                true
            }
            "/" => {
                self.active_input = ActiveInput::Search;
                true
            }
            "n" => {
                self.open_new_job_modal();
                true
            }
            "p" => {
                self.open_pitfall_modal();
                true
            }
            "r" | "f5" => {
                self.refresh_all();
                self.refresh_env_report();
                true
            }
            " " | "space" if self.screen == Screen::Productions => {
                if self.audio_preview_path.is_some() {
                    self.play_audio_preview();
                    true
                } else {
                    false
                }
            }
            _ => false,
        }
    }

    pub fn handle_key_input(&mut self, key: &str, key_char: Option<&str>) -> bool {
        if self.active_input == ActiveInput::None {
            if key == "escape" {
                self.show_new_job_modal = false;
                self.show_new_channel_modal = false;
                self.show_pitfall_modal = false;
                return true;
            }
            return false;
        }

        if key == "escape" {
            self.active_input = ActiveInput::None;
            return true;
        }

        if key == "enter" {
            if self.active_input.is_multiline() {
                if let Some(target) = self.active_input_mut() {
                    target.push('\n');
                }
                return true;
            }

            match self.active_input {
                ActiveInput::NewJobTopic | ActiveInput::NewJobUrl => {
                    self.active_input = ActiveInput::None;
                    self.create_and_run_job();
                }
                ActiveInput::NewChannelName
                | ActiveInput::NewChannelSlug
                | ActiveInput::NewChannelDesc
                | ActiveInput::NewChannelBudget
                | ActiveInput::NewChannelMaxJob => {
                    self.active_input = ActiveInput::None;
                    self.create_new_channel();
                }
                ActiveInput::PitfallCustom => {
                    self.active_input = ActiveInput::None;
                    self.submit_pitfall_rule();
                }
                ActiveInput::RetryNote => {
                    self.active_input = ActiveInput::None;
                    self.retry_current_checkpoint();
                }
                ActiveInput::EnvKeyValue => {
                    self.save_selected_env_key();
                }
                ActiveInput::ProviderApiKey
                | ActiveInput::ProviderBaseUrl
                | ActiveInput::ProviderModel => {
                    self.save_and_activate_ai_provider();
                }
                ActiveInput::ServiceApiKey | ActiveInput::ServiceBaseUrl => {
                    self.save_selected_service_api();
                }
                ActiveInput::HermesDirInput => {
                    self.active_input = ActiveInput::None;
                    self.rescan_hermes_dir();
                }
                ActiveInput::HermesServerUrl | ActiveInput::HermesServerKey => {
                    self.active_input = ActiveInput::None;
                    self.ping_hermes_server_async();
                }
                _ => {
                    self.active_input = ActiveInput::None;
                }
            }
            return true;
        }

        if key == "backspace" {
            if let Some(target) = self.active_input_mut() {
                target.pop();
            }
            return true;
        }

        if let Some(ch) = key_char {
            if !ch.is_empty() && !ch.chars().any(|c| c.is_control()) {
                if let Some(target) = self.active_input_mut() {
                    target.push_str(ch);
                    return true;
                }
            }
        }

        false
    }
}

fn resolve_active_agent(stages: &[JobStageRow]) -> (String, StageStatus) {
    for priority in [
        StageStatus::WaitingApproval,
        StageStatus::Running,
        StageStatus::Failed,
    ] {
        if let Some(row) = stages.iter().find(|s| s.status == priority.as_str()) {
            return (row.stage.clone(), priority);
        }
    }
    if let Some(row) = stages
        .iter()
        .find(|s| s.status == StageStatus::Pending.as_str())
    {
        return (row.stage.clone(), StageStatus::Pending);
    }
    if let Some(last) = stages.last() {
        let st = StageStatus::from_str(&last.status).unwrap_or(StageStatus::Approved);
        return (last.stage.clone(), st);
    }
    ("ciclo".to_string(), StageStatus::Pending)
}

fn resolve_action_agent_id(stages: &[JobStageRow]) -> Option<String> {
    for target_status in [
        StageStatus::WaitingApproval.as_str(),
        StageStatus::Failed.as_str(),
        StageStatus::Pending.as_str(),
    ] {
        if let Some(row) = stages.iter().find(|s| s.status == target_status) {
            return Some(row.stage.clone());
        }
    }
    stages.last().map(|s| s.stage.clone())
}
