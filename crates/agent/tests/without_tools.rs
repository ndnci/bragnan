#![allow(clippy::unwrap_used, clippy::expect_used)]
//! A model that refuses tools answers without them, and knows what Bragnan does (ADR-0141).

use std::sync::{Arc, Mutex};

use axum::body::Body;
use axum::extract::State;
use axum::response::Response;
use axum::routing::post;
use axum::{Json, Router};
use bragnan_agent::executor::execute;
use bragnan_agent::providers::{self, NewProvider};
use bragnan_agent::runs;
use bragnan_agent::tools::Registry;
use bragnan_core::config::Mode;
use bragnan_db::testing::fresh_db;
use bragnan_db::{Db, Scope};
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

mod common;
use common::{asks_a_title, asks_a_topic, env, run_job, seed};

/// What the model was sent for the conversation: whether tools came with it, and its instructions.
type Sent = Arc<Mutex<Vec<(bool, String)>>>;

/// Answers as Ollama does for a model without tools; one named `stubborn` refuses whatever it is sent.
async fn model_server(sent: Sent) -> String {
    let app = Router::new()
        .route(
            "/v1/chat/completions",
            post(|State(sent): State<Sent>, Json(v): Json<Value>| async move {
                let with_tools = v["tools"].as_array().is_some_and(|t| !t.is_empty());
                let whole = v.to_string();
                if !asks_a_title(&whole) && !asks_a_topic(&whole) {
                    let system = v["messages"][0]["content"].as_str().unwrap().to_owned();
                    sent.lock().unwrap().push((with_tools, system));
                }
                if with_tools || v["model"] == "stubborn" {
                    let said = json!({ "error": {
                        "message": "registry.ollama.ai/library/small:latest does not support tools",
                        "type": "invalid_request_error", "param": null, "code": null } });
                    return Response::builder()
                        .status(400)
                        .header("content-type", "application/json")
                        .body(Body::from(said.to_string()))
                        .unwrap();
                }
                Response::builder()
                    .header("content-type", "text/event-stream")
                    .body(Body::from(
                        "data: {\"choices\":[{\"delta\":{\"content\":\"Hello Ada\"},\"finish_reason\":\"stop\"}]}\n\n\
                         data: [DONE]\n\n",
                    ))
                    .unwrap()
            }),
        )
        .with_state(sent);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    format!("http://{addr}/v1")
}

async fn with_model(db: &Db, base_url: String, model: &str) -> Scope {
    let ada = seed(db, Uuid::now_v7(), "ada@example.test", true).await;
    let mut tx = db.scoped(ada).await.unwrap();
    providers::create(
        &mut tx,
        &env(),
        ada,
        Mode::Production,
        NewProvider {
            kind: "openai_compatible".into(),
            label: Some("Local".into()),
            base_url: Some(base_url),
            api_key: None,
            default_model: Some(model.into()),
            shared: true,
            allow_private: true,
            names_app: None,
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    ada
}

/// Asks, and gives how the request ended with the last words of its conversation.
async fn ask(db: &Db, ada: Scope, text: &str) -> (runs::Run, String) {
    let job = run_job(db, ada, text).await;
    execute(
        db,
        &env(),
        Mode::Production,
        &Registry::builtin(),
        &bragnan_agent::memory::Embedders::new(
            env(),
            Mode::Production,
            std::env::temp_dir().join("bragnan-no-models"),
        ),
        &job,
        &CancellationToken::new(),
    )
    .await
    .unwrap();
    let mut tx = db.scoped(ada).await.unwrap();
    let run = runs::get(&mut tx, job.run_id).await.unwrap();
    let messages = runs::messages(&mut tx, run.conversation_id, 10).await.unwrap();
    let last = messages.last().unwrap().content.clone();
    (run, last)
}

#[tokio::test]
async fn a_model_that_refuses_tools_answers_without_and_knows_what_bragnan_does() {
    let db = fresh_db().await;
    let sent = Sent::default();
    let ada = with_model(&db, model_server(sent.clone()).await, "small").await;

    let (run, answer) = ask(&db, ada, "Can you send an email for me?").await;
    assert_eq!(run.status, "succeeded", "{:?}", run.error_message);
    assert_eq!(answer, "Hello Ada");
    let calls = std::mem::take(&mut *sent.lock().unwrap());
    let with: Vec<bool> = calls.iter().map(|(tools, _)| *tools).collect();
    assert_eq!(with, [true, false], "refused once, then asked without");
    assert!(!calls[0].1.contains("You answer without tools"));
    let told = &calls[1].1;
    assert!(told.contains("You answer without tools"), "{told}");
    assert!(told.contains("(/"), "with the addresses of its screens: {told}");

    // It is remembered: the next request does not try again.
    let (run, _) = ask(&db, ada, "And tomorrow's weather?").await;
    assert_eq!(run.status, "succeeded", "{:?}", run.error_message);
    let with: Vec<bool> = sent.lock().unwrap().iter().map(|(tools, _)| *tools).collect();
    assert_eq!(with, [false]);
}

#[tokio::test]
async fn a_model_that_refuses_everything_is_not_asked_without_end() {
    let db = fresh_db().await;
    let sent = Sent::default();
    let ada = with_model(&db, model_server(sent.clone()).await, "stubborn").await;

    let (run, _) = ask(&db, ada, "Hello").await;
    assert_eq!(run.status, "failed");
    assert_eq!(run.error_code.as_deref(), Some("provider_model_without_tools"));
    assert_eq!(sent.lock().unwrap().len(), 2, "with tools, without, then it ends");
}
