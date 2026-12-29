#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Scans read by a model that sees (ADR-0160): only the pages without their text, by a model the person has,
//! within their budgets; what the file says is never lost, and nothing is tried without an end.

use std::sync::{Arc, Mutex};

use axum::body::Body;
use axum::extract::State;
use axum::response::Response;
use axum::routing::{get, post};
use axum::{Json, Router};
use bragnan_agent::budgets::{self, BudgetInput};
use bragnan_agent::providers::{self, NewProvider};
use bragnan_agent::runs;
use bragnan_agent::scans::{Draw, Eyes, TRIGGER, Unread, note};
use bragnan_core::config::Mode;
use bragnan_db::testing::fresh_db;
use bragnan_db::{Db, Scope, sqlx};
use bragnan_memory::extract::{Extracted, Kind};
use bragnan_memory::pages::{Look, MAX_PAGES, of_pdf, testing::pdf};
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

mod common;
use common::{env, seed};

const LETTER: &str = "The boat leaves the harbour on the third of May, at nine in the morning.";

/// The models that were sent a page, in order.
type Asked = Arc<Mutex<Vec<String>>>;

/// A service: `plain` models see nothing, `broken` ones fail after their second page.
async fn service(asked: Asked, models: &[(&str, Option<bool>)]) -> String {
    let list = json!({ "data": models.iter().map(|(id, sees)| match sees {
        Some(true) => json!({ "id": id, "architecture": { "input_modalities": ["text", "image"] } }),
        Some(false) => json!({ "id": id, "architecture": { "input_modalities": ["text"] } }),
        None => json!({ "id": id }),
    }).collect::<Vec<_>>() });
    let app = Router::new()
        .route("/v1/models", get(move || async move { Json(list) }))
        .route(
            "/v1/chat/completions",
            post(|State(asked): State<Asked>, Json(v): Json<Value>| async move {
                let model = v["model"].as_str().unwrap().to_owned();
                assert!(
                    v.to_string().contains("data:image/jpeg;base64,"),
                    "a page is sent"
                );
                assert!(
                    v.get("tools").is_none_or(Value::is_null),
                    "a page is read without any tool"
                );
                let before = {
                    let mut asked = asked.lock().unwrap();
                    asked.push(model.clone());
                    asked.iter().filter(|m| **m == model).count()
                };
                let refused = |status: u16, body: &str| {
                    Response::builder()
                        .status(status)
                        .header("content-type", "application/json")
                        .body(Body::from(body.to_owned()))
                        .unwrap()
                };
                if model.contains("plain") {
                    return refused(
                        404,
                        r#"{"error":{"message":"No endpoints found that support image input","code":404}}"#,
                    );
                }
                if model.contains("broken") && before > 2 {
                    return refused(401, r#"{"error":{"message":"This key was revoked"}}"#);
                }
                let said = json!({ "choices": [{ "delta": { "content": "Rent for May: 820 EUR" },
                                                 "finish_reason": "stop" }],
                                   "usage": { "prompt_tokens": 1500, "completion_tokens": 9 } });
                Response::builder()
                    .header("content-type", "text/event-stream")
                    .body(Body::from(format!("data: {said}\n\ndata: [DONE]\n\n")))
                    .unwrap()
            }),
        )
        .with_state(asked);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    format!("http://{addr}/v1")
}

/// Somebody whose own model is the first of `models`.
async fn someone(db: &Db, models: &[(&str, Option<bool>)]) -> (Scope, Asked) {
    let asked = Asked::default();
    let base_url = service(asked.clone(), models).await;
    let ada = seed(db, Uuid::now_v7(), "ada@example.test", true).await;
    let mut tx = db.scoped(ada).await.unwrap();
    let new = NewProvider {
        kind: "openai_compatible".into(),
        label: Some("Service".into()),
        base_url: Some(base_url),
        api_key: None,
        default_model: Some(models[0].0.into()),
        shared: true,
        allow_private: true,
        names_app: None,
    };
    let row = providers::create(&mut tx, &env(), ada, Mode::Production, new)
        .await
        .unwrap();
    let (_, cfg) = providers::config(&mut tx, &env(), ada, row.id).await.unwrap();
    let listed = bragnan_providers::build(cfg, Mode::Production)
        .unwrap()
        .models()
        .await
        .unwrap();
    providers::store_models(&mut tx, row.id, &listed).await.unwrap();
    tx.commit().await.unwrap();
    (ada, asked)
}

fn eyes() -> Eyes {
    let draw: Draw = Arc::new(|_, bytes, look: Look| Box::pin(async move { of_pdf(bytes.to_vec(), &look) }));
    Eyes::new(draw, Mode::Production)
}

async fn read(db: &Db, who: Scope, file: Vec<u8>) -> Result<Extracted, Unread> {
    eyes()
        .read_alone(db, &env(), who, Kind::Pdf, file, &CancellationToken::new())
        .await
}

/// The requests made to read: how each ended, its error and its tokens.
async fn readings(db: &Db) -> Vec<(String, Option<String>, i64)> {
    sqlx::query_as(
        "SELECT r.status::text, r.error_code,
                (SELECT coalesce(sum(u.tokens_in + u.tokens_out), 0)::bigint FROM usage_records u WHERE u.run_id = r.id)
         FROM runs r WHERE r.trigger = $1 ORDER BY r.created_at",
    )
    .bind(TRIGGER)
    .fetch_all(db.system())
    .await
    .unwrap()
}

#[tokio::test]
async fn only_the_pages_without_their_text_are_read_and_they_are_counted() {
    let db = fresh_db().await;
    let (ada, asked) = someone(&db, &[("maker/seer", Some(true))]).await;
    let read = read(&db, ada, pdf(&[Some(LETTER), None, Some("")]))
        .await
        .unwrap();
    let (letter, rent) = (
        read.text.find("third of May").unwrap(),
        read.text.find("820 EUR").unwrap(),
    );
    assert!(letter < rent, "in the order of the pages: {}", read.text);
    assert_eq!(*asked.lock().unwrap(), ["maker/seer"], "one page of three");
    assert_eq!(read.metadata["pages_seen"], 1);
    assert_eq!(read.metadata["read_by"], "maker/seer");
    assert!(note(&read.metadata).unwrap().contains("1 of its 3"));
    assert_eq!(readings(&db).await, [("succeeded".to_owned(), None, 1509)]);
}

#[tokio::test]
async fn a_model_made_for_reading_comes_first_then_the_nearest_that_sees() {
    let db = fresh_db().await;
    let models = [
        ("maker/plain", Some(false)),
        ("maker/seer", Some(true)),
        ("maker/tiny-ocr", Some(true)),
    ];
    let (ada, asked) = someone(&db, &models).await;
    read(&db, ada, pdf(&[None])).await.unwrap();
    // The service is on a private address the administrator allowed: it counts as local.
    assert_eq!(*asked.lock().unwrap(), ["maker/tiny-ocr"]);

    let db = fresh_db().await;
    let (ada, asked) = someone(&db, &models[..2]).await;
    read(&db, ada, pdf(&[None])).await.unwrap();
    assert_eq!(*asked.lock().unwrap(), ["maker/seer"]);
}

#[tokio::test]
async fn without_a_model_that_sees_the_text_there_is_stays() {
    let db = fresh_db().await;
    let (ada, asked) = someone(&db, &[("maker/plain", Some(false))]).await;
    let nothing = read(&db, ada, pdf(&[None, None])).await;
    assert!(matches!(nothing, Err(Unread::NoModel)), "{nothing:?}");
    let some = read(&db, ada, pdf(&[Some(LETTER), None])).await.unwrap();
    assert!(some.text.contains("third of May"));
    assert_eq!(some.metadata["pages_unread"], 1);
    assert_eq!(some.metadata["why_unread"], "no_model_sees");
    assert!(asked.lock().unwrap().is_empty(), "nothing is sent for nothing");
    assert_eq!(readings(&db).await[0].1.as_deref(), Some("no_model_sees"));

    // Nobody knew that it does not see: it is asked once, not once per page.
    let db = fresh_db().await;
    let (ada, asked) = someone(&db, &[("maker/plain-unknown", None)]).await;
    let refused = read(&db, ada, pdf(&[None; 5])).await;
    assert!(matches!(refused, Err(Unread::Model(_))), "{refused:?}");
    assert!(
        asked.lock().unwrap().len() <= 3,
        "it is not asked again for each page"
    );
}

#[tokio::test]
async fn a_model_that_fails_ends_the_reading_and_what_was_read_is_kept() {
    let db = fresh_db().await;
    let (ada, asked) = someone(&db, &[("maker/broken", Some(true))]).await;
    let part = read(&db, ada, pdf(&[None; 20])).await.unwrap();
    assert_eq!(part.metadata["pages_seen"], 2);
    assert_eq!(part.metadata["pages_unread"], 18);
    assert_eq!(part.metadata["why_unread"], "model_failed");
    assert!(
        asked.lock().unwrap().len() <= 6,
        "no page after those already sent"
    );
}

#[tokio::test]
async fn a_long_scan_is_read_up_to_the_limit() {
    let db = fresh_db().await;
    let (ada, asked) = someone(&db, &[("maker/seer", Some(true))]).await;
    let mut pages = vec![None; MAX_PAGES + 3];
    pages.push(Some(LETTER));
    let read = read(&db, ada, pdf(&pages)).await.unwrap();
    assert_eq!(asked.lock().unwrap().len(), MAX_PAGES);
    assert_eq!(read.metadata["pages_unread"], 3);
    assert_eq!(read.metadata["why_unread"], "too_many");
    assert!(
        read.text.contains("third of May"),
        "the text after them is not lost"
    );
}

#[tokio::test]
async fn a_spending_limit_stops_it_before_anything_is_sent() {
    let db = fresh_db().await;
    let (ada, asked) = someone(&db, &[("maker/seer", Some(true))]).await;
    let mut tx = db.scoped(ada).await.unwrap();
    let limit = BudgetInput {
        scope: "user".into(),
        workspace_id: None,
        user_id: None,
        period: "day".into(),
        limit_micros: None,
        limit_tokens: Some(100),
        alert_percent: None,
        hard_stop: Some(true),
    };
    budgets::create(&mut tx, ada, true, limit).await.unwrap();
    tx.commit().await.unwrap();
    let refused = read(&db, ada, pdf(&[None])).await;
    assert!(matches!(refused, Err(Unread::Budget(_))), "{refused:?}");
    assert!(asked.lock().unwrap().is_empty());
    assert_eq!(readings(&db).await[0].1.as_deref(), Some("budget"));
}

#[tokio::test]
async fn its_requests_stay_out_of_the_conversations() {
    let db = fresh_db().await;
    let (ada, _) = someone(&db, &[("maker/seer", Some(true))]).await;
    read(&db, ada, pdf(&[None])).await.unwrap();
    read(&db, ada, pdf(&[None])).await.unwrap();
    let mut tx = db.scoped(ada).await.unwrap();
    let runs = runs::list(&mut tx, None, 10).await.unwrap();
    assert_eq!(runs.len(), 2);
    assert_eq!(
        runs[0].conversation_id, runs[1].conversation_id,
        "one place for all of them"
    );
    let archived: bool =
        sqlx::query_scalar("SELECT archived_at IS NOT NULL FROM conversations WHERE id = $1")
            .bind(runs[0].conversation_id)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    assert!(archived);
}
