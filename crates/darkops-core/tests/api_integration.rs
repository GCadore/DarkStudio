use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use tempfile::TempDir;
use tokio::sync::broadcast;
use tower::ServiceExt;

use darkops_core::api::build_router;
use darkops_core::clients::Clients;
use darkops_core::db::Database;
use darkops_core::engine::PipelineRunner;
use darkops_core::models::{PipelineEvent, RuntimeConfig};

async fn build_test_app() -> (axum::Router, TempDir) {
    let tmp = TempDir::new().unwrap();
    let channels_dir = tmp.path().join("channels");
    let scp_dir = channels_dir.join("scp-pov");
    let skills_dir = scp_dir.join("skills");
    std::fs::create_dir_all(&skills_dir).unwrap();

    // Copy real channel template from workspace into temp test dir
    let src_channel = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../channels/scp-pov");
    std::fs::copy(src_channel.join("channel.yaml"), scp_dir.join("channel.yaml")).unwrap();
    for skill in [
        "ideation.md",
        "research.md",
        "script.md",
        "monetization.md",
        "pitfalls.md",
    ] {
        std::fs::copy(
            src_channel.join("skills").join(skill),
            skills_dir.join(skill),
        )
        .unwrap();
    }

    let mut runtime = RuntimeConfig::from_env();
    runtime.channels_dir = channels_dir;
    runtime.jobs_dir = tmp.path().join("jobs");

    let db = Database::connect_in_memory().await.unwrap();
    let clients = Clients::from_runtime(&runtime);
    let (tx, _) = broadcast::channel::<PipelineEvent>(128);
    let runner = Arc::new(PipelineRunner::new(db, runtime, clients, tx).with_dry_run(true));
    runner.sync_channels().await.unwrap();

    (build_router(runner), tmp)
}

async fn read_json(resp: axum::response::Response) -> Value {
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    serde_json::from_slice(&bytes).unwrap()
}

#[tokio::test]
async fn api_end_to_end_channels_jobs_checkpoints_and_pitfalls() {
    let (app, _tmp) = build_test_app().await;

    // 1. Health
    let res = app
        .clone()
        .oneshot(Request::get("/api/health").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let body = read_json(res).await;
    assert_eq!(body["status"], "ok");

    // 2. Channels
    let res = app
        .clone()
        .oneshot(Request::get("/api/channels").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let channels = read_json(res).await;
    assert_eq!(channels.as_array().unwrap().len(), 1);
    assert_eq!(channels[0]["slug"], "scp-pov");

    // 3. Create job (auto_run = false so test stays deterministic without race)
    let create_payload = json!({
        "channel_slug": "scp-pov",
        "topic": "SCP-173: A Escultura",
        "auto_run": false
    });
    let res = app
        .clone()
        .oneshot(
            Request::post("/api/jobs")
                .header("content-type", "application/json")
                .body(Body::from(create_payload.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::CREATED);
    let job = read_json(res).await;
    let job_id = job["id"].as_str().unwrap().to_string();

    // 4. Get job detail
    let res = app
        .clone()
        .oneshot(
            Request::get(format!("/api/jobs/{job_id}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let detail = read_json(res).await;
    assert_eq!(detail["stages"].as_array().unwrap().len(), 10);

    // 5. Add pitfall via Stage 12 endpoint
    let pitfall_payload = json!({
        "feedback": "Nunca mencione nomes reais de marcas comerciais na narração"
    });
    let res = app
        .clone()
        .oneshot(
            Request::post("/api/channels/scp-pov/pitfalls")
                .header("content-type", "application/json")
                .body(Body::from(pitfall_payload.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let pitfall_resp = read_json(res).await;
    assert_eq!(pitfall_resp["channel_slug"], "scp-pov");
    assert!(pitfall_resp["total_rules"].as_u64().unwrap() >= 6);
}
