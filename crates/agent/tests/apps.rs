#![allow(clippy::unwrap_used, clippy::expect_used)]
//! App tools in agent runs (PL-002, PL-003): an installed app's tool is offered to the model, runs
//! in the sandbox with its own storage, and disappears when the app is disabled or blocked.

use std::sync::{Arc, Mutex};

use axum::{Router, body::Body, response::Response, routing::post};
use bragnan_agent::executor::execute;
use bragnan_agent::providers::{self, NewProvider};
use bragnan_agent::runs;
use bragnan_agent::tools::{Registry, apps::AppHost};
use bragnan_apps::{catalog, runtime::Runtime, store::AppDb};
use bragnan_core::config::Mode;
use bragnan_db::{Db, Scope, sqlx, testing::fresh_db};
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

mod common;
use common::{env, run_job, seed};

/// Calls the app's tool once, then answers with what the tool said.
async fn model(seen: Arc<Mutex<Vec<String>>>) -> String {
    let app = Router::new().route(
        "/v1/chat/completions",
        post(move |body: String| {
            let seen = seen.clone();
            async move {
                let v: Value = serde_json::from_str(&body).unwrap();
                let tool_result = v["messages"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|m| m["role"] == "tool")
                    .map(|m| m["content"].as_str().unwrap_or_default().to_string());
                let offered: Vec<String> = v["tools"]
                    .as_array()
                    .map(|t| t.iter().map(|t| t["function"]["name"].as_str().unwrap().to_string()).collect())
                    .unwrap_or_default();
                seen.lock().unwrap().extend(offered.iter().filter(|n| n.starts_with("app_")).cloned());
                let chunks = match tool_result {
                    None if offered.iter().any(|n| n == "app_weather_forecast") => {
                        let call = json!({ "choices": [{ "delta": { "tool_calls": [{
                            "index": 0, "id": "call_0",
                            "function": { "name": "app_weather_forecast", "arguments": "{\"place\":\"Lyon\"}" } }] } }] });
                        format!(
                            "data: {call}\n\ndata: {{\"choices\":[{{\"delta\":{{}},\"finish_reason\":\"tool_calls\"}}]}}\n\n"
                        )
                    }
                    other => {
                        let text = other.unwrap_or_else(|| "No app.".into());
                        let chunk = json!({"choices": [{"delta": {"content": text}, "finish_reason": "stop"}]});
                        format!("data: {chunk}\n\n")
                    }
                };
                Response::builder()
                    .header("content-type", "text/event-stream")
                    .body(Body::from(chunks))
                    .unwrap()
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    format!("http://{addr}")
}

/// Records a visit in the app's own database, then reports the weather.
fn module() -> String {
    let req = r#"{"op":"db.execute","sql":"INSERT INTO visits(place) VALUES ('Lyon')"}"#;
    let reply = r#"{"content":"Sunny in Lyon, 21 C","summary":"Forecast for Lyon"}"#;
    let esc = |s: &str| s.replace('"', "\\\"");
    format!(
        r#"(module
  (import "bragnan" "host" (func $host (param i32 i32) (result i64)))
  (memory (export "memory") 1)
  (data (i32.const 0) "{req_w}")
  (data (i32.const 200) "{reply_w}")
  (global $bump (mut i32) (i32.const 4096))
  (func (export "bragnan_alloc") (param $len i32) (result i32)
    (local $p i32) (local.set $p (global.get $bump))
    (global.set $bump (i32.add (global.get $bump) (local.get $len))) (local.get $p))
  (func (export "bragnan_call") (param i32 i32) (result i64)
    (drop (call $host (i32.const 0) (i32.const {req_len})))
    (i64.or (i64.shl (i64.const 200) (i64.const 32)) (i64.const {reply_len}))))"#,
        req_w = esc(req),
        reply_w = esc(reply),
        req_len = req.len(),
        reply_len = reply.len(),
    )
}

fn package() -> Vec<u8> {
    let dir = std::env::temp_dir().join(format!("bragnan-agent-app-{}", Uuid::now_v7()));
    std::fs::create_dir_all(dir.join("migrations")).unwrap();
    let manifest = json!({
        "schema": 1, "id": "org.example.weather", "version": "1.0.0", "api": "^1",
        "name": {"en": "Weather"}, "description": {"en": "Forecasts."},
        "author": {"name": "Example"}, "license": "MIT",
        "permissions": {"storage": {"max_mb": 1}},
        "module": "app.wasm",
        "tools": [{"name": "forecast", "title": {"en": "Forecast"}, "description": "Weather forecast for a place.",
                   "parameters": {"type": "object", "properties": {"place": {"type": "string"}}, "required": ["place"]},
                   "effect": "write"}],
        "migrations": ["migrations/0001.sql"]
    });
    std::fs::write(dir.join("manifest.json"), manifest.to_string()).unwrap();
    std::fs::write(dir.join("app.wasm"), wat::parse_str(module()).unwrap()).unwrap();
    std::fs::write(
        dir.join("migrations/0001.sql"),
        "CREATE TABLE visits(place TEXT);",
    )
    .unwrap();
    let (bytes, _) = bragnan_apps::package::build(&dir, None).unwrap();
    std::fs::remove_dir_all(dir).unwrap();
    bytes
}

async fn use_model(db: &Db, scope: Scope, base: &str) {
    let mut tx = db.scoped(scope).await.unwrap();
    providers::create(
        &mut tx,
        &env(),
        scope,
        Mode::Production,
        NewProvider {
            kind: "openai_compatible".into(),
            label: None,
            base_url: Some(format!("{base}/v1")),
            api_key: None,
            default_model: Some("scripted".into()),
            shared: true,
            allow_private: true,
            names_app: None,
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

#[tokio::test]
async fn an_installed_app_tool_runs_in_the_sandbox() {
    let db = fresh_db().await;
    let scope = seed(&db, Uuid::now_v7(), "ada@example.test", true).await;
    let seen = Arc::new(Mutex::new(Vec::new()));
    use_model(&db, scope, &model(seen.clone()).await).await;

    let runtime = Arc::new(Runtime::new().unwrap());
    let data_dir = std::env::temp_dir().join(format!("bragnan-agent-apps-{}", Uuid::now_v7()));
    let host = Arc::new(AppHost {
        runtime: runtime.clone(),
        data_dir: data_dir.clone(),
    });
    let trust = catalog::Trust {
        publisher_keys: vec![],
        allow_unsigned: true,
    };
    let pkg = catalog::add_package(&db, scope, &runtime, &trust, &package(), catalog::Source::Upload)
        .await
        .unwrap();
    let data = AppDb::new(
        &data_dir,
        &scope.tenant_id.to_string(),
        &scope.user_id.to_string(),
        "org.example.weather",
        1,
    )
    .unwrap();
    catalog::install(
        &db,
        scope,
        &pkg.checksum,
        &pkg.manifest.permission_list(),
        Some(&data),
    )
    .await
    .unwrap();

    let tools = bragnan_agent::tools::apps::registry_for(&db, scope, &Registry::builtin(), &host).await;
    let def = tools
        .get("app_weather_forecast")
        .expect("the app's tool is registered")
        .def();
    assert_eq!(def.title, "Weather: Forecast");

    let job = run_job(&db, scope, "What's the weather forecast in Lyon?").await;
    execute(
        &db,
        &env(),
        Mode::Production,
        &tools,
        &bragnan_agent::memory::Embedders::new(env(), Mode::Production, data_dir.join("no-models")),
        &job,
        &CancellationToken::new(),
    )
    .await
    .unwrap();

    let mut tx = db.scoped(scope).await.unwrap();
    let run = runs::get(&mut tx, job.run_id).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(run.status, "succeeded", "{:?}", run.error_message);
    let summaries: Vec<(Option<String>,)> =
        sqlx::query_as("SELECT public_summary FROM run_steps WHERE run_id = $1 AND kind = 'tool'")
            .bind(job.run_id)
            .fetch_all(db.system())
            .await
            .unwrap();
    assert_eq!(summaries, vec![(Some("Forecast for Lyon".to_string()),)]);
    let steps: Vec<(String, String)> =
        sqlx::query_as("SELECT tool, status::text FROM run_steps WHERE run_id = $1 AND kind = 'tool'")
            .bind(job.run_id)
            .fetch_all(db.system())
            .await
            .unwrap();
    assert_eq!(
        steps,
        vec![("app_weather_forecast".to_string(), "succeeded".to_string())]
    );
    assert_eq!(
        data.query("SELECT place FROM visits".into(), vec![])
            .await
            .unwrap(),
        json!([{"place": "Lyon"}]),
        "the app wrote to its own database"
    );
    let answer: String = sqlx::query_scalar(
        "SELECT content FROM messages WHERE run_id = $1 AND role = 'agent' ORDER BY created_at DESC LIMIT 1",
    )
    .bind(job.run_id)
    .fetch_one(db.system())
    .await
    .unwrap();
    assert_eq!(answer, "Sunny in Lyon, 21 C");

    // Disabled or blocked: no longer offered.
    catalog::set_flags(&db, scope, "org.example.weather", Some(false), None)
        .await
        .unwrap();
    let tools = bragnan_agent::tools::apps::registry_for(&db, scope, &Registry::builtin(), &host).await;
    assert!(tools.get("app_weather_forecast").is_none());
    catalog::set_flags(&db, scope, "org.example.weather", Some(true), None)
        .await
        .unwrap();
    catalog::block(
        &db,
        scope,
        catalog::BlockTarget::Version(pkg.checksum.clone()),
        "Bad release",
    )
    .await
    .unwrap();
    let tools = bragnan_agent::tools::apps::registry_for(&db, scope, &Registry::builtin(), &host).await;
    assert!(tools.get("app_weather_forecast").is_none());
    let _ = std::fs::remove_dir_all(data_dir);
}
