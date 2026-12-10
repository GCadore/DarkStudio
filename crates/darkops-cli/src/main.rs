use std::net::SocketAddr;
use std::str::FromStr;
use std::sync::Arc;

use clap::{Parser, Subcommand};
use tokio::sync::broadcast;
use tracing::{error, info};
use tracing_subscriber::EnvFilter;

use darkops_core::api::build_router;
use darkops_core::clients::Clients;
use darkops_core::db::Database;
use darkops_core::engine::PipelineRunner;
use darkops_core::error::Result;
use darkops_core::models::{
    ApproveStageRequest, CreateJobRequest, PipelineEvent, RetryStageRequest, RuntimeConfig, StageId,
};

#[derive(Debug, Parser)]
#[command(
    name = "darkops",
    version,
    about = "DarkOps — Orquestrador Multi-Canal Determinístico (DAG) em Rust"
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
    /// Inicia o servidor local Axum (REST API + SSE + Painel Web)
    Serve {
        #[arg(long)]
        host: Option<String>,
        #[arg(long)]
        port: Option<u16>,
    },

    /// Cria ou retoma um job e executa o DAG até o próximo checkpoint ou conclusão
    Run {
        /// Slug do canal (ex: scp-pov)
        #[arg(short, long)]
        channel: Option<String>,
        /// Tema do vídeo (se omitido, inicia em modo descoberta / etapa 1)
        #[arg(short, long)]
        topic: Option<String>,
        /// URL fonte para ingestão Firecrawl (etapa 2)
        #[arg(long)]
        source_url: Option<String>,
        /// Retoma um job existente pelo ID
        #[arg(long)]
        job_id: Option<String>,
    },

    /// Executa modo descoberta (Etapa 1: Market & Ideas) para um canal
    Discover {
        #[arg(short, long)]
        channel: String,
    },

    /// Aprova (ou descarta) uma etapa em checkpoint e opcionalmente retoma o DAG
    Approve {
        #[arg(short, long)]
        job: String,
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

    /// Reexecuta apenas uma etapa específica do DAG (com nota opcional)
    Retry {
        #[arg(short, long)]
        job: String,
        #[arg(short, long)]
        stage: String,
        #[arg(long)]
        note: Option<String>,
    },

    /// Exibe o status de jobs ou o detalhamento de um job específico
    Status {
        #[arg(short, long)]
        job: Option<String>,
        #[arg(short, long)]
        channel: Option<String>,
    },

    /// Consolida um aprendizado humano em uma regra no skills/pitfalls.md do canal
    Pitfall {
        #[arg(short, long)]
        channel: String,
        /// Anotação curta de aprendizado
        feedback: String,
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
            info!("DarkOps API & Painel disponível em http://{addr}");
            axum::serve(listener, app).await?;
        }

        Commands::Run {
            channel,
            topic,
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
                        source_url,
                        auto_run: Some(false),
                    })
                    .await?;
                println!("Job criado: {} (dir: {})", created.id, created.work_dir);
                created.id
            };

            let updated = runner.run_job(&target_job_id).await?;
            print_job_summary(&runner, &updated.id).await?;
        }

        Commands::Discover { channel } => {
            let created = runner
                .create_job(CreateJobRequest {
                    channel_slug: channel,
                    topic: None,
                    source_url: None,
                    auto_run: Some(false),
                })
                .await?;
            println!(
                "Job de descoberta criado: {} (dir: {})",
                created.id, created.work_dir
            );
            let updated = runner.run_job(&created.id).await?;
            print_job_summary(&runner, &updated.id).await?;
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
            let stage_id = StageId::from_str(&stage)?;
            let updated = runner
                .approve_stage(
                    &job,
                    stage_id,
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
            let stage_id = StageId::from_str(&stage)?;
            let updated = runner
                .retry_stage(
                    &job,
                    stage_id,
                    RetryStageRequest {
                        note,
                        auto_run: Some(true),
                    },
                )
                .await?;
            print_job_summary(&runner, &updated.id).await?;
        }

        Commands::Status { job, channel } => {
            if let Some(job_id) = job {
                print_job_summary(&runner, &job_id).await?;
            } else {
                let jobs = runner.db().list_jobs(channel.as_deref()).await?;
                if jobs.is_empty() {
                    println!("Nenhum job encontrado.");
                } else {
                    println!(
                        "{:<28} {:<12} {:<18} {:<10} {}",
                        "JOB ID", "CANAL", "STATUS", "CUSTO USD", "TEMA"
                    );
                    for j in jobs {
                        println!(
                            "{:<28} {:<12} {:<18} ${:<9.4} {}",
                            j.id, j.channel_slug, j.status, j.total_cost_usd, j.topic
                        );
                    }
                }
            }
        }

        Commands::Pitfall { channel, feedback } => {
            let resp = runner.consolidate_pitfall(&channel, &feedback).await?;
            println!(
                "Pitfall consolidado para '{}':\n  - {}\nTotal de regras: {} ({})",
                resp.channel_slug, resp.consolidated_rule, resp.total_rules, resp.pitfalls_path
            );
        }
    }

    Ok(())
}

async fn print_job_summary(runner: &PipelineRunner, job_id: &str) -> Result<()> {
    let detail = runner.get_job_detail(job_id).await?;
    println!("\n=== Job: {} ===", detail.job.id);
    println!(
        "Canal: {} | Status: {} | Custo Total: ${:.4}",
        detail.job.channel_slug, detail.job.status, detail.job.total_cost_usd
    );
    if !detail.job.topic.is_empty() {
        println!("Tema: {}", detail.job.topic);
    }
    println!("Diretório: {}", detail.job.work_dir);
    println!("\nEtapas:");
    for st in &detail.stages {
        let err_suffix = st
            .error_message
            .as_deref()
            .map(|e| format!(" | msg: {e}"))
            .unwrap_or_default();
        println!(
            "  - {:<16} {:<18} tentativas={} artefato={}{}",
            st.stage,
            st.status,
            st.attempts,
            st.artifact_path.as_deref().unwrap_or("-"),
            err_suffix
        );
    }
    if !detail.cost_breakdown.is_empty() {
        println!("\nTelemetria de Custo:");
        for c in &detail.cost_breakdown {
            println!(
                "  - {:<16} ({:<10}) in={} cached={} out={} units={:.1} cost=${:.4}",
                c.stage,
                c.provider,
                c.input_tokens,
                c.cached_tokens,
                c.output_tokens,
                c.units,
                c.cost_usd
            );
        }
    }
    Ok(())
}
