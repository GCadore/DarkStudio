use std::net::SocketAddr;
use std::sync::Arc;

use clap::{Parser, Subcommand};
use tokio::sync::broadcast;
use tracing::{error, info};
use tracing_subscriber::EnvFilter;

use darkops_core::api::build_router;
use darkops_core::clients::Clients;
use darkops_core::config::CreateChannelInput;
use darkops_core::db::Database;
use darkops_core::engine::PipelineRunner;
use darkops_core::error::Result;
use darkops_core::models::{
    ApproveStageRequest, CreateJobRequest, PipelineEvent, RetryStageRequest, RuntimeConfig,
};

#[derive(Debug, Parser)]
#[command(
    name = "darkops",
    version,
    about = "DarkStudio — Orquestrador Multi-Canal de Agentes e Skills em Rust"
)]
struct Cli {
    /// Executa em modo dry-run (sem chamadas pagas reais, gera artefatos locais para teste)
    #[arg(long, global = true, env = "DARKOPS_DRY_RUN")]
    dry_run: bool,

    #[command(subcommand)]
    command: Commands,
}

#[derive(Debug, Subcommand)]
enum Commands {
    /// Inicia o servidor local Axum (REST API + SSE)
    Serve {
        #[arg(long)]
        host: Option<String>,
        #[arg(long)]
        port: Option<u16>,
    },

    /// Cria ou retoma um ciclo de vídeo e executa o DAG de agentes até o próximo checkpoint ou conclusão
    Run {
        /// Slug do canal (ex: meu-canal)
        #[arg(short, long)]
        channel: Option<String>,
        /// Tema/título do vídeo
        #[arg(short, long)]
        topic: Option<String>,
        /// Briefing detalhado gravado em bus/00_brief.md
        #[arg(long)]
        brief: Option<String>,
        /// URL fonte para referência ou coleta web
        #[arg(long)]
        source_url: Option<String>,
        /// Retoma um ciclo existente pelo ID
        #[arg(long)]
        job_id: Option<String>,
    },

    /// Gerencia canais genéricos (listar, criar ou excluir)
    Channel {
        #[command(subcommand)]
        action: ChannelSubcommand,
    },

    /// Lista os agentes configurados de um canal e suas skills permitidas
    Agents {
        #[arg(short, long)]
        channel: String,
    },

    /// Lista todas as skills disponíveis no catálogo (Globais, Canal e Hermes)
    Skills {
        #[arg(short, long)]
        channel: Option<String>,
    },

    /// Aprova (ou descarta) o agente em checkpoint e opcionalmente retoma o DAG
    Approve {
        #[arg(short, long)]
        job: String,
        /// ID do agente em checkpoint (ex: roteirista)
        #[arg(short, long)]
        stage: String,
        #[arg(long)]
        topic: Option<String>,
        #[arg(long)]
        source_url: Option<String>,
        #[arg(long)]
        note: Option<String>,
        #[arg(long)]
        discard: bool,
        #[arg(long)]
        discard_reason: Option<String>,
        #[arg(long)]
        no_continue: bool,
    },

    /// Reexecuta apenas um agente específico do DAG (com nota opcional)
    Retry {
        #[arg(short, long)]
        job: String,
        #[arg(short, long)]
        stage: String,
        #[arg(long)]
        note: Option<String>,
    },

    /// Limpa manualmente o contexto de todos os agentes de um ciclo
    ClearContext {
        #[arg(short, long)]
        job: String,
    },

    /// Exibe o status dos ciclos ou o detalhamento de um ciclo específico
    Status {
        #[arg(short, long)]
        job: Option<String>,
        #[arg(short, long)]
        channel: Option<String>,
    },

    /// Consolida uma diretriz humana em uma regra permanente no skills/pitfalls.md do canal
    Pitfall {
        #[arg(short, long)]
        channel: String,
        /// Anotação curta de aprendizado
        feedback: String,
    },

    /// Verifica ferramentas externas (FFmpeg, FFprobe, Blender, chaves .env) e instala automaticamente
    Doctor {
        /// Baixa e instala FFmpeg + FFprobe portáteis automaticamente
        #[arg(long)]
        install_ffmpeg: bool,
        /// Instala Blender via gerenciador nativo do SO (winget/brew)
        #[arg(long)]
        install_blender: bool,
    },

    /// Escaneia, testa servidor ou importa configurações, chaves e skills do Hermes Agent (~/.hermes)
    Hermes {
        /// Diretório customizado do Hermes (padrão: ~/.hermes)
        #[arg(long)]
        dir: Option<std::path::PathBuf>,
        /// Importa chaves de API, provedor, modelos e skills do Hermes para o DarkStudio
        #[arg(long)]
        import: bool,
        /// Testa conexão HTTP com o servidor local/gateway do Hermes
        #[arg(long)]
        ping: Option<String>,
    },
}

#[derive(Debug, Subcommand)]
enum ChannelSubcommand {
    List,
    Create {
        #[arg(long)]
        name: String,
        #[arg(long)]
        slug: Option<String>,
        #[arg(long)]
        description: Option<String>,
        #[arg(long)]
        language: Option<String>,
        #[arg(long)]
        budget: Option<f64>,
        #[arg(long)]
        max_job_cost: Option<f64>,
        #[arg(long)]
        model: Option<String>,
    },
    Delete {
        #[arg(long)]
        slug: String,
    },
}

#[tokio::main]
async fn main() {
    let _ = dotenvy::dotenv();

    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("darkops=info")),
        )
        .with_target(false)
        .init();

    let cli = Cli::parse();
    if let Err(err) = run_cli(cli).await {
        error!("Erro: {err}");
        std::process::exit(1);
    }
}

async fn run_cli(cli: Cli) -> Result<()> {
    let runtime = RuntimeConfig::from_env();
    let db = Database::connect(&runtime.db_url).await?;
    let clients = Clients::from_runtime(&runtime);
    let (event_tx, _) = broadcast::channel::<PipelineEvent>(512);

    let runner = Arc::new(
        PipelineRunner::new(db, runtime.clone(), clients, event_tx).with_dry_run(cli.dry_run),
    );
    let synced = runner.sync_channels().await?;
    info!("{} canal(is) sincronizado(s).", synced.len());

    match cli.command {
        Commands::Serve { host, port } => {
            let bind_host = host.unwrap_or_else(|| runtime.host.clone());
            let bind_port = port.unwrap_or(runtime.port);
            let addr: SocketAddr = format!("{bind_host}:{bind_port}")
                .parse()
                .map_err(|e| darkops_core::error::AppError::Config(format!("Endereço inválido: {e}")))?;

            let app = build_router(runner);
            let listener = tokio::net::TcpListener::bind(addr).await?;
            info!("DarkStudio API disponível em http://{addr}");
            axum::serve(listener, app).await?;
        }

        Commands::Run {
            channel,
            topic,
            brief,
            source_url,
            job_id,
        } => {
            let target_job_id = if let Some(existing_id) = job_id {
                existing_id
            } else {
                let channel_slug = channel.ok_or_else(|| {
                    darkops_core::error::AppError::BadRequest(
                        "Informe --channel <slug> ou --job-id <id>".into(),
                    )
                })?;
                let created = runner
                    .create_job(CreateJobRequest {
                        channel_slug,
                        topic,
                        brief,
                        source_url,
                        auto_run: Some(false),
                    })
                    .await?;
                println!("Ciclo criado: {} (dir: {})", created.id, created.work_dir);
                created.id
            };

            let updated = runner.run_job(&target_job_id).await?;
            print_job_summary(&runner, &updated.id).await?;
        }

        Commands::Channel { action } => match action {
            ChannelSubcommand::List => {
                let channels = runner.sync_channels().await?;
                if channels.is_empty() {
                    println!("Nenhum canal encontrado.");
                } else {
                    for ch in channels {
                        let agents = ch.load_agents().unwrap_or_default();
                        println!(
                            "- {} (#{}) | idioma={} | agentes={} | budget=${:.2}/dia",
                            ch.name,
                            ch.slug,
                            ch.language,
                            agents.len(),
                            ch.daily_budget_usd
                        );
                    }
                }
            }
            ChannelSubcommand::Create {
                name,
                slug,
                description,
                language,
                budget,
                max_job_cost,
                model,
            } => {
                let ch = runner
                    .create_channel(CreateChannelInput {
                        name,
                        slug,
                        description,
                        language,
                        daily_budget_usd: budget,
                        max_job_cost_usd: max_job_cost,
                        default_model: model,
                    })
                    .await?;
                println!("Canal criado: {} (#{}) em {}", ch.name, ch.slug, ch.base_dir.display());
            }
            ChannelSubcommand::Delete { slug } => {
                runner.delete_channel(&slug).await?;
                println!("Canal '#{slug}' removido.");
            }
        },

        Commands::Agents { channel } => {
            let agents = runner.list_channel_agents(&channel)?;
            println!("\n=== Agentes de #{channel} ===");
            for a in agents {
                println!(
                    "  [{}] {} ({}) -> {} | deps={:?} | skills={:?} | checkpoint={}",
                    a.order,
                    a.name,
                    a.id,
                    a.output_file,
                    a.depends_on,
                    a.allowed_skills,
                    a.requires_approval
                );
            }
        }

        Commands::Skills { channel } => {
            let skills = runner.list_skills(channel.as_deref())?;
            println!("\n=== Biblioteca de Skills ({}) ===", skills.len());
            for s in skills {
                println!(
                    "  - {:<32} [{}] {} ({})",
                    s.id,
                    s.scope.label(),
                    s.name,
                    s.description
                );
            }
        }

        Commands::Approve {
            job,
            stage,
            topic,
            source_url,
            note,
            discard,
            discard_reason,
            no_continue,
        } => {
            let updated = runner
                .approve_stage(
                    &job,
                    &stage,
                    ApproveStageRequest {
                        selection: None,
                        edited_content: None,
                        chosen_topic: topic,
                        chosen_source_url: source_url,
                        note,
                        discard: Some(discard),
                        discard_reason,
                        auto_continue: Some(!no_continue),
                    },
                )
                .await?;
            print_job_summary(&runner, &updated.id).await?;
        }

        Commands::Retry { job, stage, note } => {
            let updated = runner
                .retry_stage(
                    &job,
                    &stage,
                    RetryStageRequest {
                        note,
                        auto_run: Some(true),
                    },
                )
                .await?;
            print_job_summary(&runner, &updated.id).await?;
        }

        Commands::ClearContext { job } => {
            let report = runner.clear_cycle_contexts(&job, "manual_cli").await?;
            println!(
                "Contexto limpo para '{}': {} agente(s) limpo(s), ativos restantes={}, arquivos de sessão restantes={}",
                report.cycle_id,
                report.agents_cleared.len(),
                report.remaining_active_contexts,
                report.remaining_session_files
            );
        }

        Commands::Status { job, channel } => {
            if let Some(job_id) = job {
                print_job_summary(&runner, &job_id).await?;
            } else {
                let jobs = runner.db().list_jobs(channel.as_deref()).await?;
                if jobs.is_empty() {
                    println!("Nenhum ciclo encontrado.");
                } else {
                    println!(
                        "{:<28} {:<16} {:<18} {:<10} {:<10} {}",
                        "CICLO ID", "CANAL", "STATUS", "CONTEXTO", "CUSTO USD", "TEMA"
                    );
                    for j in jobs {
                        let ctx_lbl = if j.context_cleared != 0 { "Limpo" } else { "Ativo" };
                        println!(
                            "{:<28} {:<16} {:<18} {:<10} ${:<9.4} {}",
                            j.id, j.channel_slug, j.status, ctx_lbl, j.total_cost_usd, j.topic
                        );
                    }
                }
            }
        }

        Commands::Pitfall { channel, feedback } => {
            let resp = runner.consolidate_pitfall(&channel, &feedback).await?;
            println!(
                "Regra consolidada para '{}':\n  - {}\nTotal de regras: {} ({})",
                resp.channel_slug, resp.consolidated_rule, resp.total_rules, resp.pitfalls_path
            );
        }

        Commands::Doctor {
            install_ffmpeg,
            install_blender,
        } => {
            if install_ffmpeg {
                println!("Baixando e instalando FFmpeg + FFprobe portáteis...");
                let path = darkops_core::tools::install_ffmpeg_portable().await?;
                println!("FFmpeg instalado em: {}", path.display());
            }
            if install_blender {
                println!("Instalando Blender via gerenciador nativo...");
                let msg = darkops_core::tools::install_blender().await?;
                println!("{msg}");
            }
            let report = darkops_core::tools::diagnose_environment();
            println!("\n=== DarkStudio Doctor ===");
            println!("Diretório portátil: {}", report.managed_bin_dir);
            for tool in [&report.ffmpeg, &report.ffprobe, &report.blender] {
                let status = if tool.installed { "OK" } else { "AUSENTE" };
                println!(
                    "  - {:<8} [{}] ({}) {}",
                    tool.name,
                    status,
                    tool.source,
                    tool.path.as_deref().unwrap_or("-")
                );
            }
            println!("\nChaves de API (.env):");
            for k in &report.api_keys {
                let status = if k.configured { "OK" } else { "VAZIA" };
                println!("  - {:<20} [{}] {}", k.key, status, k.preview);
            }
        }

        Commands::Hermes { dir, import, ping } => {
            let scan = darkops_core::hermes::scan_hermes_installation(dir.as_deref());
            println!("\n=== Ponte Hermes Agent ===");
            println!(
                "Perfil: {} [{}]",
                scan.hermes_dir,
                if scan.exists { "ENCONTRADO" } else { "NÃO ENCONTRADO" }
            );
            println!(
                "Arquivos: config.yaml={} | .env={} | auth.json={} | SOUL.md={}",
                scan.has_config_yaml, scan.has_env_file, scan.has_auth_json, scan.has_soul_md
            );
            println!(
                "Modelo: {} (provedor: {})",
                scan.default_model.as_deref().unwrap_or("-"),
                scan.provider.as_deref().unwrap_or("-")
            );
            println!(
                "Chaves detectadas: {} | Skills detectadas: {}",
                scan.secrets.len(),
                scan.skills.len()
            );

            if let Some(url) = ping {
                let target = if url.trim().is_empty() {
                    scan.server_url.clone()
                } else {
                    url
                };
                let status = darkops_core::hermes::test_hermes_server(&target, None).await;
                println!("Ping {}: {}", status.endpoint, status.message);
            }

            if import {
                let env_path = std::path::PathBuf::from(".env");
                let mut opts = darkops_core::hermes::HermesImportOptions::default();
                opts.skills_dir = Some(runtime.skills_dir.clone());
                let res = darkops_core::hermes::import_from_hermes(
                    dir.as_deref(),
                    &env_path,
                    &runtime.channels_dir,
                    &opts,
                )?;
                println!("✓ {}", res.summary);
            }
        }
    }

    Ok(())
}

async fn print_job_summary(runner: &PipelineRunner, job_id: &str) -> Result<()> {
    let detail = runner.get_job_detail(job_id).await?;
    println!("\n=== Ciclo: {} ===", detail.job.id);
    println!(
        "Canal: {} | Status: {} | Contexto: {} | Custo Total: ${:.4}",
        detail.job.channel_slug,
        detail.job.status,
        if detail.job.context_cleared != 0 {
            "LIMPO"
        } else {
            "ATIVO"
        },
        detail.job.total_cost_usd
    );
    if !detail.job.topic.is_empty() {
        println!("Tema: {}", detail.job.topic);
    }
    println!("Diretório: {}", detail.job.work_dir);
    println!("\nAgentes do Ciclo:");
    for st in &detail.stages {
        let err_suffix = st
            .error_message
            .as_deref()
            .map(|e| format!(" | msg: {e}"))
            .unwrap_or_default();
        println!(
            "  - {:<20} {:<18} tentativas={} artefato={}{}",
            st.stage,
            st.status,
            st.attempts,
            st.artifact_path.as_deref().unwrap_or("-"),
            err_suffix
        );
    }
    println!("\nArquivos no Barramento (bus/):");
    for f in &detail.bus_files {
        println!(
            "  - {:<24} de={:<14} para={:?} ({} bytes)",
            f.filename,
            f.from_agent.as_deref().unwrap_or("-"),
            f.to_agents,
            f.bytes
        );
    }
    if let Some(cleanup) = &detail.context_cleanup {
        println!(
            "\nAuditoria de Limpeza de Contexto: clean={} | agentes limpos={} | motivo={}",
            cleanup.all_contexts_clean,
            cleanup.agents_cleared.len(),
            cleanup.reason
        );
    }
    Ok(())
}
