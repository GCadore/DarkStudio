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
    let skills_dir = tmp.path().join("skills");
    let jobs_dir = tmp.path().join("jobs");
    std::fs::create_dir_all(&channels_dir).unwrap();
    std::fs::create_dir_all(&skills_dir).unwrap();
    std::fs::create_dir_all(&jobs_dir).unwrap();

    let mut runtime = RuntimeConfig::from_env();
    runtime.channels_dir = channels_dir;
    runtime.skills_dir = skills_dir;
    runtime.jobs_dir = jobs_dir;

    let db = Database::connect_in_memory().await.unwrap();
    let clients = Clients::from_runtime(&runtime);
    let (tx, _) = broadcast::channel::<PipelineEvent>(128);
    let runner = Arc::new(PipelineRunner::new(db, runtime, clients, tx).with_dry_run(true));

    (build_router(runner), tmp)
}

async fn read_json(resp: axum::response::Response) -> Value {
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    serde_json::from_slice(&bytes).unwrap()
}

#[tokio::test]
async fn api_end_to_end_channels_agents_skills_filebus_and_context_cleanup() {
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

    // 2. Create generic skill via API
    let skill_payload = json!({
        "scope": "global",
        "slug": "clareza-didatica",
        "name": "Clareza Didática",
        "category": "roteiro",
        "description": "Explica conceitos técnicos com analogias simples",
        "body": "# Clareza Didática\nUse exemplos do dia a dia."
    });
    let res = app
        .clone()
        .oneshot(
            Request::post("/api/skills")
                .header("content-type", "application/json")
                .body(Body::from(skill_payload.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::CREATED);
    let created_skill = read_json(res).await;
    assert_eq!(created_skill["id"], "global:clareza-didatica");

    // 3. Create generic channel via API
    let channel_payload = json!({
        "name": "Canal Ciência Simples",
        "slug": "ciencia-simples",
        "description": "Explicações visuais de ciência",
        "language": "pt-BR",
        "daily_budget_usd": 12.0,
        "max_job_cost_usd": 3.5
    });
    let res = app
        .clone()
        .oneshot(
            Request::post("/api/channels")
                .header("content-type", "application/json")
                .body(Body::from(channel_payload.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::CREATED);

    // 4. List channels & agents
    let res = app
        .clone()
        .oneshot(Request::get("/api/channels").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let channels = read_json(res).await;
    assert_eq!(channels.as_array().unwrap().len(), 1);
    assert_eq!(channels[0]["slug"], "ciencia-simples");
    assert_eq!(channels[0]["agent_count"], 4);

    let res = app
        .clone()
        .oneshot(
            Request::get("/api/channels/ciencia-simples/agents")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let mut agents = read_json(res).await;
    // Assign the new skill ONLY to `roteirista` and disable checkpoints to run straight through
    for ag in agents.as_array_mut().unwrap().iter_mut() {
        ag["requires_approval"] = json!(false);
        if ag["id"] == "roteirista" {
            ag["allowed_skills"] = json!(["global:clareza-didatica"]);
        }
    }
    let res = app
        .clone()
        .oneshot(
            Request::put("/api/channels/ciencia-simples/agents")
                .header("content-type", "application/json")
                .body(Body::from(agents.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);

    // 5. Create job (auto_run = false)
    let create_payload = json!({
        "channel_slug": "ciencia-simples",
        "topic": "Por que o céu é azul",
        "brief": "Explicar espalhamento Rayleigh de forma simples.",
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

    // 6. Inspect initial brief file in bus
    let res = app
        .clone()
        .oneshot(
            Request::get(format!("/api/jobs/{job_id}/files/00_brief.md"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let file_json = read_json(res).await;
    assert!(file_json["content"]
        .as_str()
        .unwrap()
        .contains("espalhamento Rayleigh"));

    // 7. Manual context cleanup endpoint works cleanly
    let res = app
        .clone()
        .oneshot(
            Request::post(format!("/api/jobs/{job_id}/clear-context"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let cleanup = read_json(res).await;
    assert_eq!(cleanup["all_contexts_clean"], true);

    // 8. Add permanent channel rule
    let pitfall_payload = json!({
        "feedback": "Sempre usar analogias visuais antes de termos técnicos"
    });
    let res = app
        .clone()
        .oneshot(
            Request::post("/api/channels/ciencia-simples/pitfalls")
                .header("content-type", "application/json")
                .body(Body::from(pitfall_payload.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let pitfall_resp = read_json(res).await;
    assert_eq!(pitfall_resp["channel_slug"], "ciencia-simples");
    assert_eq!(pitfall_resp["total_rules"], 1);
}
