use std::path::PathBuf;
use std::sync::Arc;

use tempfile::TempDir;
use tokio::sync::broadcast;
use tokio::task::JoinSet;

use darkops_core::clients::Clients;
use darkops_core::db::Database;
use darkops_core::engine::PipelineRunner;
use darkops_core::models::{
    ApproveStageRequest, CreateJobRequest, NewUsageEntry, PipelineEvent, RuntimeConfig, StageId,
};

async fn build_wal_runner() -> (Arc<PipelineRunner>, TempDir) {
    let tmp = TempDir::new().expect("create tempdir");
    let db_path = tmp.path().join("darkops.db");
    let db_url = format!("sqlite://{}?mode=rwc", db_path.display());

    let mut runtime = RuntimeConfig::from_env();
    runtime.db_url = db_url.clone();
    runtime.channels_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../channels");
    runtime.jobs_dir = tmp.path().join("jobs");

    let db = Database::connect(&db_url)
        .await
        .expect("connect file-backed SQLite WAL database");
    let clients = Clients::from_runtime(&runtime);
    let (tx, _) = broadcast::channel::<PipelineEvent>(256);

    let runner = Arc::new(PipelineRunner::new(db, runtime, clients, tx).with_dry_run(true));
    (runner, tmp)
}

#[tokio::test]
async fn multi_channel_concurrent_wal_execution_completes_all_three_channels() {
    let (runner, _tmp) = build_wal_runner().await;

    // 1. Sync all 3 workspace channels and verify discovery + SQLite persistence
    let synced = runner.sync_channels().await.expect("sync workspace channels");
    assert_eq!(synced.len(), 3, "expected 3 channels in workspace channels/");

    let mut slugs: Vec<String> = synced.iter().map(|c| c.slug.clone()).collect();
    slugs.sort();
    assert_eq!(
        slugs,
        vec![
            "arquivos-ocultos".to_string(),
            "backrooms-files".to_string(),
            "scp-pov".to_string(),
        ]
    );

    let db_channels = runner
        .db()
        .list_channels()
        .await
        .expect("list synced channels from SQLite");
    assert_eq!(db_channels.len(), 3);

    // 2. Spawn 3 concurrent jobs (1 per channel) in a JoinSet on the shared WAL DB
    let jobs_spec = [
        (
            "scp-pov",
            "SCP-087: A Escadaria",
            Some("https://scp-wiki.wikidot.com/scp-087"),
        ),
        (
            "backrooms-files",
            "Nível 0: O Saguão Interminável",
            Some("https://backrooms-wiki.wikidot.com/level-0"),
        ),
        (
            "arquivos-ocultos",
            "O Mistério do Farol de Flannan (1900)",
            Some("https://pt.wikipedia.org/wiki/Ilhas_Flannan"),
        ),
    ];

    let checkpoints = [
        StageId::ScriptAndRisk,
        StageId::VoicePreview,
        StageId::Thumbs,
        StageId::StillsPreview,
        StageId::Publish,
    ];

    let mut join_set = JoinSet::new();
    for (channel_slug, topic, source_url) in jobs_spec {
        let runner = Arc::clone(&runner);
        let channel_slug = channel_slug.to_string();
        let topic = topic.to_string();
        let source_url = source_url.map(ToString::to_string);

        join_set.spawn(async move {
            let job = runner
                .create_job(CreateJobRequest {
                    channel_slug: channel_slug.clone(),
                    topic: Some(topic),
                    source_url,
                    auto_run: Some(false),
                })
                .await
                .expect("create job");

            let mut current = runner.run_job(&job.id).await.expect("initial run_job");

            for stage in checkpoints {
                if current.status == "completed" {
                    break;
                }

                let stage_row = runner
                    .db()
                    .get_job_stage(&job.id, stage)
                    .await
                    .expect("fetch stage row");

                if stage_row.status == "waiting_approval" {
                    current = runner
                        .approve_stage(
                            &job.id,
                            stage,
                            ApproveStageRequest {
                                selection: Some(serde_json::json!("approved_in_concurrent_test")),
                                auto_continue: Some(true),
                                ..Default::default()
                            },
                        )
                        .await
                        .expect("approve checkpoint stage");
                }
            }

            let stages = runner
                .db()
                .list_job_stages(&job.id)
                .await
                .expect("list final stages");

            (channel_slug, current, stages)
        });
    }

    let mut completed_channels = Vec::new();
    while let Some(res) = join_set.join_next().await {
        let (channel_slug, final_job, stages) = res.expect("concurrent task should not panic");
        assert_eq!(
            final_job.status, "completed",
            "job for channel '{}' did not complete (status={})",
            channel_slug, final_job.status
        );
        assert_eq!(stages.len(), StageId::ALL.len());
        for st in &stages {
            assert_eq!(
                st.status, "approved",
                "stage '{}' for channel '{}' should be approved, got '{}'",
                st.stage, channel_slug, st.status
            );
        }
        completed_channels.push(channel_slug);
    }

    completed_channels.sort();
    assert_eq!(
        completed_channels,
        vec![
            "arquivos-ocultos".to_string(),
            "backrooms-files".to_string(),
            "scp-pov".to_string(),
        ]
    );
}

#[tokio::test]
async fn per_channel_budget_isolation_prevents_cross_channel_circuit_breaker() {
    let (runner, _tmp) = build_wal_runner().await;

    let synced = runner.sync_channels().await.expect("sync workspace channels");
    assert_eq!(synced.len(), 3);

    // 1. Seed a job on `scp-pov` and record usage exceeding its $15.0 daily_budget_usd
    let seed_job = runner
        .create_job(CreateJobRequest {
            channel_slug: "scp-pov".to_string(),
            topic: Some("SCP-173: Seed Budget Burn".to_string()),
            source_url: None,
            auto_run: Some(false),
        })
        .await
        .expect("create seed job for scp-pov");

    runner
        .db()
        .record_usage(&NewUsageEntry {
            job_id: seed_job.id.clone(),
            channel_slug: "scp-pov".to_string(),
            stage: StageId::ScriptAndRisk.as_str().to_string(),
            provider: "anthropic".to_string(),
            model_or_endpoint: "claude-opus-4-6".to_string(),
            input_tokens: 50_000,
            cached_tokens: 0,
            output_tokens: 20_000,
            units: 0.0,
            cost_usd: 16.50,
        })
        .await
        .expect("record usage on scp-pov");

    let scp_daily = runner
        .db()
        .get_channel_daily_cost("scp-pov")
        .await
        .expect("get scp-pov daily cost");
    assert!(scp_daily >= 15.0);

    let backrooms_daily = runner
        .db()
        .get_channel_daily_cost("backrooms-files")
        .await
        .expect("get backrooms-files daily cost");
    let ocultos_daily = runner
        .db()
        .get_channel_daily_cost("arquivos-ocultos")
        .await
        .expect("get arquivos-ocultos daily cost");
    assert!((backrooms_daily - 0.0).abs() < 1e-6);
    assert!((ocultos_daily - 0.0).abs() < 1e-6);

    // 2. A new job on `scp-pov` must trip the daily budget circuit breaker at `ingest_dossier`
    let blocked_scp_job = runner
        .create_job(CreateJobRequest {
            channel_slug: "scp-pov".to_string(),
            topic: Some("SCP-096: O Homem Tímido".to_string()),
            source_url: None,
            auto_run: Some(false),
        })
        .await
        .expect("create second scp-pov job");

    let blocked_after_run = runner
        .run_job(&blocked_scp_job.id)
        .await
        .expect("run blocked scp-pov job");
    assert_eq!(blocked_after_run.status, "waiting_approval");

    let blocked_ingest = runner
        .db()
        .get_job_stage(&blocked_scp_job.id, StageId::IngestDossier)
        .await
        .expect("get ingest_dossier stage for blocked scp-pov job");
    assert_eq!(blocked_ingest.status, "waiting_approval");
    let err_msg = blocked_ingest
        .error_message
        .as_deref()
        .unwrap_or_default();
    assert!(
        err_msg.contains("Budget Circuit Breaker"),
        "expected Budget Circuit Breaker message on scp-pov, got: {err_msg}"
    );

    // 3. Meanwhile, `backrooms-files` and `arquivos-ocultos` must proceed past `ingest_dossier`
    //    without triggering any budget circuit breaker.
    for (slug, topic) in [
        ("backrooms-files", "Nível 37: Sublimity (Poolrooms)"),
        ("arquivos-ocultos", "O Enigma do Manuscrito Voynich"),
    ] {
        let job = runner
            .create_job(CreateJobRequest {
                channel_slug: slug.to_string(),
                topic: Some(topic.to_string()),
                source_url: None,
                auto_run: Some(false),
            })
            .await
            .expect("create unaffected channel job");

        let after_run = runner.run_job(&job.id).await.expect("run unaffected channel job");
        assert_eq!(after_run.status, "waiting_approval");

        let ingest_stage = runner
            .db()
            .get_job_stage(&job.id, StageId::IngestDossier)
            .await
            .expect("get ingest_dossier stage");
        assert_eq!(
            ingest_stage.status, "approved",
            "channel '{}' should not be blocked by scp-pov budget at ingest_dossier (err={:?})",
            slug, ingest_stage.error_message
        );

        let script_stage = runner
            .db()
            .get_job_stage(&job.id, StageId::ScriptAndRisk)
            .await
            .expect("get script_and_risk stage");
        assert_eq!(
            script_stage.status, "waiting_approval",
            "channel '{}' should reach normal script_and_risk human checkpoint",
            slug
        );
        assert!(
            !script_stage
                .error_message
                .as_deref()
                .unwrap_or_default()
                .contains("Budget Circuit Breaker"),
            "channel '{}' should not trigger Budget Circuit Breaker at script_and_risk",
            slug
        );
    }
}
