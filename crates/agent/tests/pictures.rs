#![allow(clippy::unwrap_used, clippy::expect_used)]
//! A request never fails for its pictures (ADR-0145): a model that sees them takes it, else the model in use
//! answers without them, knows why, and the person is offered the models that see.

use std::sync::{Arc, Mutex};

use axum::body::Body;
use axum::extract::State;
use axum::response::Response;
use axum::routing::{get, post};
use axum::{Json, Router};
use base64::Engine;
use bragnan_agent::executor::execute_with_files;
use bragnan_agent::providers::{self, NewProvider};
use bragnan_agent::reliability::Reliability;
use bragnan_agent::runs::{self, RunJob, StartRun};
use bragnan_agent::tools::Registry;
use bragnan_core::config::Mode;
use bragnan_db::testing::fresh_db;
use bragnan_db::{Db, Scope};
use bragnan_files::{self as files, Limits, Stores, Upload};
use bragnan_storage::stage::stage_bytes;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

mod common;
use common::{asks_a_title, asks_a_topic, claimed, env, seed};

/// The model asked, whether a picture came with it, and everything it was sent.
type Sent = Arc<Mutex<Vec<(String, bool, String)>>>;

const REFUSED: &str = r#"{"error":{"message":"No endpoints found that support image input","code":404,"metadata":{"routing_funnel":[{"step":"Initial Endpoints","endpoint_count":28}],"failed_routing_step":"Filter by Image Support"}}}"#;

/// A service whose `maker/plain-*` models read text alone; `list` is what it says of its models.
async fn service(sent: Sent, list: Value) -> String {
    let app = Router::new()
        .route("/v1/models", get(move || async move { Json(list) }))
        .route(
            "/v1/chat/completions",
            post(|State(sent): State<Sent>, Json(v): Json<Value>| async move {
                let whole = v.to_string();
                let model = v["model"].as_str().unwrap().to_owned();
                let picture = whole.contains("image_url");
                if !asks_a_title(&whole) && !asks_a_topic(&whole) {
                    sent.lock().unwrap().push((model.clone(), picture, whole));
                }
                let refused = |status: u16, body: &str| {
                    Response::builder()
                        .status(status)
                        .header("content-type", "application/json")
                        .body(Body::from(body.to_owned()))
                        .unwrap()
                };
                if picture && model.contains("plain") {
                    return refused(404, REFUSED);
                }
                if picture && model.contains("picky") {
                    return refused(400, r#"{"error":{"message":"Could not process image"}}"#);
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

/// Asks about a picture with `model`, and gives how it ended with the events that say what became of it.
async fn ask(model: &str, list: Value) -> (runs::Run, Vec<(String, bool, String)>, Vec<Value>) {
    let db = fresh_db().await;
    let sent = Sent::default();
    let base_url = service(sent.clone(), list).await;
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", true).await;
    let mut tx = db.scoped(ada).await.unwrap();
    providers::create(
        &mut tx,
        &env(),
        ada,
        Mode::Production,
        NewProvider {
            kind: "openai_compatible".into(),
            label: Some("Service".into()),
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
    let dir = std::env::temp_dir().join(format!("bragnan-pictures-{}", Uuid::now_v7()));
    std::fs::create_dir_all(&dir).unwrap();
    let stores: Arc<Stores> = Stores::new(env(), dir);
    let (run, events) = with_picture(&db, ada, &stores).await;
    let sent = std::mem::take(&mut *sent.lock().unwrap());
    (run, sent, events)
}

async fn with_picture(db: &Db, ada: Scope, stores: &Arc<Stores>) -> (runs::Run, Vec<Value>) {
    let png = base64::engine::general_purpose::STANDARD
        .decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==")
        .unwrap();
    let staged = stage_bytes(&stores.staging_dir(), &png).await.unwrap();
    let up = Upload {
        name: "photo.png".into(),
        ..Default::default()
    };
    let limits = Limits {
        default_quota: None,
        scanning: false,
    };
    let photo = files::store_upload(db, stores, ada, &up, &staged, limits)
        .await
        .unwrap();
    let (run, _) = runs::start(
        db,
        ada,
        StartRun {
            text: "What do you see here?".into(),
            attachments: vec![photo.id],
            ..Default::default()
        },
    )
    .await
    .unwrap();
    claimed(db).await;
    let job = RunJob {
        tenant_id: ada.tenant_id,
        user_id: ada.user_id,
        run_id: run.id,
    };
    execute_with_files(
        db,
        &env(),
        Mode::Production,
        &Registry::builtin(),
        &bragnan_agent::memory::Embedders::new(
            env(),
            Mode::Production,
            std::env::temp_dir().join("bragnan-no-models"),
        ),
        Some(stores),
        Reliability::NONE,
        &job,
        &CancellationToken::new(),
    )
    .await
    .unwrap();
    let mut tx = db.scoped(ada).await.unwrap();
    let run = runs::get(&mut tx, run.id).await.unwrap();
    let events = bragnan_agent::events::list_after(&mut tx, run.id, 0, 200)
        .await
        .unwrap()
        .into_iter()
        .filter(|e| e.kind == "pictures.unseen")
        .map(|e| e.payload)
        .collect();
    (run, events)
}

#[tokio::test]
async fn a_model_known_not_to_see_is_never_sent_a_picture() {
    let list = json!({"data": [
        {"id": "maker/plain-4-flash", "architecture": {"input_modalities": ["text"], "output_modalities": ["text"]}},
        {"id": "maker/seeing-4.1-flash", "architecture": {"input_modalities": ["text", "image"], "output_modalities": ["text"]}},
        {"id": "other/seeing", "architecture": {"input_modalities": ["text", "image"], "output_modalities": ["text"]}},
    ]});
    let (run, sent, events) = ask("maker/plain-4-flash", list).await;
    assert_eq!(run.status, "succeeded", "{:?}", run.error_message);
    assert_eq!(sent.len(), 1, "asked once");
    assert!(!sent[0].1, "without the picture");
    assert!(sent[0].2.contains("does not read pictures"), "{}", sent[0].2);
    assert!(sent[0].2.contains("asks again with maker/seeing-4.1-flash"));
    assert_eq!(events.len(), 1);
    assert_eq!(events[0]["blind"], true);
    assert_eq!(events[0]["error"], Value::Null);
    let offered: Vec<&str> = events[0]["offers"]
        .as_array()
        .unwrap()
        .iter()
        .map(|o| o["model"].as_str().unwrap())
        .collect();
    assert_eq!(
        offered,
        ["maker/seeing-4.1-flash", "other/seeing"],
        "the nearest first"
    );
}

#[tokio::test]
async fn a_refusal_is_taken_up_again_without_the_picture_and_explained() {
    // The list does not say which models see.
    let list = json!({"data": [{"id": "maker/plain-unsaid"}]});
    let (run, sent, events) = ask("maker/plain-unsaid", list).await;
    assert_eq!(run.status, "succeeded", "{:?}", run.error_message);
    let pictures: Vec<bool> = sent.iter().map(|(_, picture, _)| *picture).collect();
    assert_eq!(pictures, [true, false], "tried once, then without");
    assert!(
        sent[1].2.contains("No endpoints found that support image input"),
        "the model reads why"
    );
    assert_eq!(events.len(), 1);
    assert!(events[0]["error"].as_str().unwrap().contains("HTTP 404"));
}

#[tokio::test]
async fn a_picture_refused_in_other_words_does_not_fail_the_request() {
    let list = json!({"data": [{"id": "maker/picky", "input_modalities": ["text", "image"]}]});
    let (run, sent, events) = ask("maker/picky", list).await;
    assert_eq!(run.status, "succeeded", "{:?}", run.error_message);
    let pictures: Vec<bool> = sent.iter().map(|(_, picture, _)| *picture).collect();
    assert_eq!(pictures, [true, false], "tried once, never without end");
    assert_eq!(
        events[0]["blind"], false,
        "the model sees: these pictures were refused"
    );
    assert_eq!(events[0]["offers"], json!([]));
}

#[tokio::test]
async fn a_model_that_sees_is_sent_the_picture() {
    let list = json!({"data": [{"id": "maker/seeing", "input_modalities": ["text", "image"]}]});
    let (run, sent, events) = ask("maker/seeing", list).await;
    assert_eq!(run.status, "succeeded", "{:?}", run.error_message);
    assert_eq!(sent.len(), 1);
    assert!(sent[0].1);
    assert!(events.is_empty());
}
