use std::sync::Arc;

use tempfile::TempDir;
use tokio::sync::broadcast;
use tokio::task::JoinSet;

use darkops_core::clients::Clients;
use darkops_core::config::{CreateChannelInput, SkillScope};
use darkops_core::db::Database;
use darkops_core::engine::PipelineRunner;
use darkops_core::models::{
    ApproveStageRequest, CreateJobRequest, NewUsageEntry, PipelineEvent, RuntimeConfig,
};

async fn build_wal_runner() -> (Arc<PipelineRunner>, TempDir) {
    let tmp = TempDir::new().expect("create tempdir");
    let db_path = tmp.path().join("darkops.db");
    let db_url = format!("sqlite://{}?mode=rwc", db_path.display());

    let mut runtime = RuntimeConfig::from_env();
    runtime.db_url = db_url.clone();
    runtime.channels_dir = tmp.path().join("channels");
    runtime.skills_dir = tmp.path().join("skills");
    runtime.jobs_dir = tmp.path().join("jobs");
    std::fs::create_dir_all(&runtime.channels_dir).unwrap();
    std::fs::create_dir_all(&runtime.skills_dir).unwrap();
    std::fs::create_dir_all(&runtime.jobs_dir).unwrap();

    let db = Database::connect(&db_url)
        .await
        .expect("connect file-backed SQLite WAL database");
    let clients = Clients::from_runtime(&runtime);
    let (tx, _) = broadcast::channel::<PipelineEvent>(256);

    let runner = Arc::new(PipelineRunner::new(db, runtime, clients, tx).with_dry_run(true));

    runner
        .save_skill(
            &SkillScope::Global,
            "pesquisa-estruturada",
            "Pesquisa Estruturada",
            "pesquisa",
            "Organiza pesquisa",
            "Resuma fatos principais.",
        )
        .unwrap();
    runner
        .save_skill(
            &SkillScope::Global,
            "roteiro-alta-retencao",
            "Roteiro Alta Retenção",
            "roteiro",
            "Estrutura roteiro",
            "Escreva em cenas curtas.",
        )
        .unwrap();
    runner
        .save_skill(
            &SkillScope::Global,
            "seo-youtube",
            "SEO YouTube",
            "seo",
            "Metadados",
            "Gere títulos e tags.",
        )
        .unwrap();

    for (slug, name, budget) in [
        ("canal-financas", "Finanças Simples", 15.0),
        ("canal-historia", "História em 10 Min", 12.0),
        ("canal-tecnologia", "Tecnologia Prática", 10.0),
    ] {
        runner
            .create_channel(CreateChannelInput {
                name: name.to_string(),
                slug: Some(slug.to_string()),
                description: Some(format!("Canal genérico {name}")),
                language: Some("pt-BR".to_string()),
                daily_budget_usd: Some(budget),
                max_job_cost_usd: Some(5.0),
                default_model: Some("claude-sonnet-4-6".to_string()),
            })
            .await
            .expect("create generic channel");
    }

    (runner, tmp)
}

#[tokio::test]
async fn multi_channel_concurrent_wal_execution_completes_all_channels_and_clears_contexts() {
    let (runner, _tmp) = build_wal_runner().await;

    let synced = runner.sync_channels().await.expect("sync channels");
    assert_eq!(synced.len(), 3);

    let jobs_spec = [
        ("canal-financas", "Como funciona o Tesouro Direto"),
        ("canal-historia", "A invenção da imprensa de Gutenberg"),
        ("canal-tecnologia", "O que é WebAssembly na prática"),
    ];

    let checkpoints = ["roteirista", "seo_empacotamento"];
    let mut join_set = JoinSet::new();

    for (channel_slug, topic) in jobs_spec {
        let runner = Arc::clone(&runner);
        let channel_slug = channel_slug.to_string();
        let topic = topic.to_string();

        join_set.spawn(async move {
            let job = runner
                .create_job(CreateJobRequest {
                    channel_slug: channel_slug.clone(),
                    topic: Some(topic.clone()),
                    brief: Some(format!("Produzir vídeo didático sobre {topic}.")),
                    source_url: None,
                    auto_run: Some(false),
                })
                .await
                .expect("create job");

            let mut current = runner.run_job(&job.id).await.expect("initial run_job");

            for agent_id in checkpoints {
                if current.status == "completed" {
                    break;
                }
                let stage_row = runner
                    .db()
                    .get_job_stage(&job.id, agent_id)
                    .await
                    .expect("fetch agent stage row");

                if stage_row.status == "waiting_approval" {
                    current = runner
                        .approve_stage(
                            &job.id,
                            agent_id,
                            ApproveStageRequest {
                                selection: Some(serde_json::json!("approved")),
                                auto_continue: Some(true),
                                ..Default::default()
                            },
                        )
                        .await
                        .expect("approve checkpoint");
                }
            }

            let detail = runner.get_job_detail(&job.id).await.expect("get detail");
            (channel_slug, current, detail)
        });
    }

    let mut completed_channels = Vec::new();
    while let Some(res) = join_set.join_next().await {
        let (channel_slug, final_job, detail) = res.expect("concurrent task should not panic");
        assert_eq!(
            final_job.status, "completed",
            "job for channel '{}' did not complete (status={})",
            channel_slug, final_job.status
        );
        assert_eq!(
            final_job.context_cleared, 1,
            "context for channel '{}' should be cleared after completion",
            channel_slug
        );
        assert!(
            detail
                .context_cleanup
                .as_ref()
                .map(|c| c.all_contexts_clean)
                .unwrap_or(false),
            "cleanup audit must confirm clean context for '{}'",
            channel_slug
        );
        assert_eq!(detail.bus_files.len(), 5);
        completed_channels.push(channel_slug);
    }

    completed_channels.sort();
    assert_eq!(
        completed_channels,
        vec![
            "canal-financas".to_string(),
            "canal-historia".to_string(),
            "canal-tecnologia".to_string(),
        ]
    );
}

#[tokio::test]
async fn per_channel_budget_isolation_prevents_cross_channel_circuit_breaker() {
    let (runner, _tmp) = build_wal_runner().await;

    // 1. Seed a job on `canal-financas` and record usage exceeding its $15.0 daily_budget_usd
    let seed_job = runner
        .create_job(CreateJobRequest {
            channel_slug: "canal-financas".to_string(),
            topic: Some("Juros compostos".to_string()),
            brief: None,
            source_url: None,
            auto_run: Some(false),
        })
        .await
        .expect("create seed job");

    runner
        .db()
        .record_usage(&NewUsageEntry {
            job_id: seed_job.id.clone(),
            channel_slug: "canal-financas".to_string(),
            stage: "pesquisador".to_string(),
            provider: "anthropic".to_string(),
            model_or_endpoint: "claude-sonnet-4-6".to_string(),
            input_tokens: 50_000,
            cached_tokens: 0,
            output_tokens: 20_000,
            units: 0.0,
            cost_usd: 16.50,
        })
        .await
        .expect("record usage");

    assert!(runner.db().get_channel_daily_cost("canal-financas").await.unwrap() >= 15.0);

    // 2. A new job on `canal-financas` must trip the budget circuit breaker at the first agent
    let blocked = runner
        .create_job(CreateJobRequest {
            channel_slug: "canal-financas".to_string(),
            topic: Some("Renda fixa vs variável".to_string()),
            brief: None,
            source_url: None,
            auto_run: Some(false),
        })
        .await
        .unwrap();

    let blocked_after = runner.run_job(&blocked.id).await.unwrap();
    assert_eq!(blocked_after.status, "waiting_approval");

    let first_stage = runner
        .db()
        .get_job_stage(&blocked.id, "pesquisador")
        .await
        .unwrap();
    assert_eq!(first_stage.status, "waiting_approval");
    assert!(first_stage
        .error_message
        .as_deref()
        .unwrap_or("")
        .contains("Budget Circuit Breaker"));

    // 3. Meanwhile, `canal-historia` and `canal-tecnologia` proceed unhindered
    for (slug, topic) in [
        ("canal-historia", "A Rota da Seda"),
        ("canal-tecnologia", "Como funciona o Wi-Fi"),
    ] {
        let job = runner
            .create_job(CreateJobRequest {
                channel_slug: slug.to_string(),
                topic: Some(topic.to_string()),
                brief: None,
                source_url: None,
                auto_run: Some(false),
            })
            .await
            .unwrap();

        let after_run = runner.run_job(&job.id).await.unwrap();
        assert_eq!(after_run.status, "waiting_approval");

        let pesquisador = runner.db().get_job_stage(&job.id, "pesquisador").await.unwrap();
        assert_eq!(pesquisador.status, "approved");

        let roteirista = runner.db().get_job_stage(&job.id, "roteirista").await.unwrap();
        assert_eq!(roteirista.status, "waiting_approval");
        assert!(!roteirista
            .error_message
            .as_deref()
            .unwrap_or("")
            .contains("Budget Circuit Breaker"));
    }
}
