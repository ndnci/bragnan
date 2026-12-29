#![allow(clippy::unwrap_used, clippy::expect_used)]
//! How much a request thinks before it answers (ADR-0170): said to the model in its own terms, never insisted on
//! when it refuses, and the person knows when it was not followed.

use std::sync::{Arc, Mutex};

use axum::body::Body;
use axum::extract::State;
use axum::response::Response;
use axum::routing::{get, post};
use axum::{Json, Router};
use bragnan_agent::executor::execute;
use bragnan_agent::providers::{self, NewProvider};
use bragnan_agent::runs::{self, RunJob, StartRun};
use bragnan_agent::tools::Registry;
use bragnan_core::config::Mode;
use bragnan_db::sqlx;
use bragnan_db::testing::fresh_db;
use bragnan_providers::Thinking;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

mod common;
use common::{asks_a_title, asks_a_topic, claimed, env, seed};

/// What each call was asked to think, and the longest reply it allowed.
type Sent = Arc<Mutex<Vec<(Value, u64)>>>;

/// A service like OpenRouter. `lab/stubborn` refuses what its list says it takes.
async fn service(sent: Sent) -> String {
    let some = json!({ "mandatory": false, "default_enabled": true,
                       "supported_efforts": ["max", "high", "low", "none"], "default_effort": "high" });
    let model = |id: &str, reasoning: Value| {
        json!({ "id": id, "supported_parameters": ["tools"], "reasoning": reasoning,
                "architecture": { "output_modalities": ["text"] } })
    };
    let list = json!({ "data": [
        model("lab/some", some.clone()),
        model("lab/stubborn", some),
        model("lab/plain", Value::Null),
    ] });
    let app = Router::new()
        .route("/v1/models", get(move || async move { Json(list) }))
        .route(
            "/v1/chat/completions",
            post(|State(sent): State<Sent>, Json(v): Json<Value>| async move {
                let whole = v.to_string();
                if !asks_a_title(&whole) && !asks_a_topic(&whole) {
                    sent.lock()
                        .unwrap()
                        .push((v["reasoning"].clone(), v["max_tokens"].as_u64().unwrap()));
                    if v["model"] == "lab/stubborn" && !v["reasoning"].is_null() {
                        return Response::builder()
                            .status(400)
                            .body(Body::from("reasoning is not supported"))
                            .unwrap();
                    }
                }
                Response::builder()
                    .header("content-type", "text/event-stream")
                    .body(Body::from(
                        "data: {\"choices\":[{\"delta\":{\"content\":\"Here it is\"},\"finish_reason\":\"stop\"}]}\n\n\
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

async fn ask(model: &str, thinking: Option<Thinking>) -> (runs::Run, Vec<(Value, u64)>) {
    let db = fresh_db().await;
    let sent = Sent::default();
    let base_url = service(sent.clone()).await;
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", true).await;
    let mut tx = db.scoped(ada).await.unwrap();
    let row = providers::create(
        &mut tx,
        &env(),
        ada,
        Mode::Production,
        NewProvider {
            kind: "openrouter".into(),
            label: None,
            base_url: None,
            api_key: Some("sk-or-0123456789abcdef".to_owned().into()),
            default_model: Some(model.into()),
            shared: true,
            allow_private: false,
            names_app: None,
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    // The service of the test stands where OpenRouter is.
    sqlx::query("UPDATE model_providers SET base_url = $2, allow_private = true WHERE id = $1")
        .bind(row.id)
        .bind(format!("{base_url}/"))
        .execute(db.system())
        .await
        .unwrap();
    let (run, _) = runs::start(
        &db,
        ada,
        StartRun {
            text: "How many primes are there below a hundred?".into(),
            thinking,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    claimed(&db).await;
    execute(
        &db,
        &env(),
        Mode::Production,
        &Registry::builtin(),
        &bragnan_agent::memory::Embedders::new(
            env(),
            Mode::Production,
            std::env::temp_dir().join("bragnan-no-models"),
        ),
        &RunJob {
            tenant_id: ada.tenant_id,
            user_id: ada.user_id,
            run_id: run.id,
        },
        &CancellationToken::new(),
    )
    .await
    .unwrap();
    let mut tx = db.scoped(ada).await.unwrap();
    let run = runs::get(&mut tx, run.id).await.unwrap();
    assert_eq!(run.status, "succeeded", "{:?}", run.error_message);
    let sent = std::mem::take(&mut *sent.lock().unwrap());
    (run, sent)
}

#[tokio::test]
async fn nothing_is_said_when_nothing_was_chosen() {
    let (run, sent) = ask("lab/some", None).await;
    assert_eq!(sent, [(Value::Null, 4096)]);
    assert_eq!((run.thinking, run.thinking_unheard), (None, None));
}

#[tokio::test]
async fn quick_and_deep_are_said_in_the_terms_of_the_model() {
    let (run, sent) = ask("lab/some", Some(Thinking::Quick)).await;
    assert_eq!(sent, [(json!({ "effort": "none" }), 4096)]);
    assert_eq!(run.thinking.as_deref(), Some("quick"));
    assert_eq!(run.thinking_unheard, None);
    // Its thoughts are part of the reply: it has room for both.
    let (run, sent) = ask("lab/some", Some(Thinking::Deep)).await;
    assert_eq!(sent, [(json!({ "effort": "max" }), 16_384)]);
    assert_eq!(run.thinking_unheard, None);
}

#[tokio::test]
async fn a_model_that_cannot_follow_answers_all_the_same_and_is_named() {
    let (run, sent) = ask("lab/plain", Some(Thinking::Deep)).await;
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].0, Value::Null, "it is not asked");
    assert_eq!(run.thinking_unheard.as_deref(), Some("lab/plain"));
}

#[tokio::test]
async fn a_refusal_is_not_insisted_on() {
    let (run, sent) = ask("lab/stubborn", Some(Thinking::Deep)).await;
    let asked: Vec<&Value> = sent.iter().map(|(r, _)| r).collect();
    assert_eq!(
        asked,
        [&json!({ "effort": "max" }), &Value::Null],
        "tried once, then as usual"
    );
    assert_eq!(run.thinking_unheard.as_deref(), Some("lab/stubborn"));
}
