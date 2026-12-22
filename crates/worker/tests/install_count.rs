//! The count of installations (ADR-0125) against a local receiver: nothing leaves without a yes, then
//! exactly a number and the version, once a week; a no draws another number.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::{Arc, Mutex};

use axum::{Json, Router, extract::State, http::StatusCode, routing::post};
use bragnan_core::config::InstallCount;
use bragnan_db::{Db, sqlx, testing::fresh_db};
use bragnan_worker::install_count::Count;
use serde_json::Value;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

#[derive(Clone)]
struct Receiver {
    got: Arc<Mutex<Vec<Value>>>,
    answers: Arc<Mutex<StatusCode>>,
}

async fn receiver() -> (Receiver, String) {
    let r = Receiver {
        got: Arc::default(),
        answers: Arc::new(Mutex::new(StatusCode::NO_CONTENT)),
    };
    let app = Router::new()
        .route(
            "/v1/installs",
            post(|State(r): State<Receiver>, Json(body): Json<Value>| async move {
                r.got.lock().unwrap().push(body);
                *r.answers.lock().unwrap()
            }),
        )
        .with_state(r.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (r, format!("http://{addr}/v1/installs"))
}

fn count(on: Option<bool>, url: &str) -> Count {
    Count(InstallCount {
        on,
        url: Some(url.to_owned()),
    })
}

async fn number(db: &Db) -> Uuid {
    sqlx::query_scalar("SELECT id FROM install_count")
        .fetch_one(db.system())
        .await
        .unwrap()
}

#[tokio::test]
async fn nothing_leaves_without_a_yes() {
    let db = fresh_db().await;
    let (r, url) = receiver().await;
    let now = OffsetDateTime::now_utc();
    for on in [None, Some(false)] {
        assert!(!count(on, &url).tick(&db, now).await.unwrap());
    }
    // A yes on a build that has nowhere to send it.
    let nowhere = Count(InstallCount {
        on: Some(true),
        url: None,
    });
    assert!(!nowhere.tick(&db, now).await.unwrap());
    assert!(r.got.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_number_and_the_version_once_a_week() {
    let db = fresh_db().await;
    let (r, url) = receiver().await;
    let now = OffsetDateTime::now_utc();
    let it = count(Some(true), &url);
    assert!(it.tick(&db, now).await.unwrap());
    assert!(!it.tick(&db, now + Duration::days(6)).await.unwrap());
    assert!(it.tick(&db, now + Duration::days(7)).await.unwrap());
    let sent = r.got.lock().unwrap().clone();
    assert_eq!(sent.len(), 2);
    let expected = serde_json::json!({ "id": number(&db).await, "version": env!("CARGO_PKG_VERSION") });
    assert_eq!(sent, [expected.clone(), expected], "nothing else is in it");
}

#[tokio::test]
async fn a_refusal_waits_for_the_next_day() {
    let db = fresh_db().await;
    let (r, url) = receiver().await;
    let now = OffsetDateTime::now_utc();
    let it = count(Some(true), &url);
    *r.answers.lock().unwrap() = StatusCode::TOO_MANY_REQUESTS;
    assert!(!it.tick(&db, now).await.unwrap());
    let failed: Option<String> = sqlx::query_scalar("SELECT failed FROM install_count")
        .fetch_one(db.system())
        .await
        .unwrap();
    assert_eq!(failed.as_deref(), Some("refused"));
    assert!(!it.tick(&db, now + Duration::hours(23)).await.unwrap());
    assert_eq!(r.got.lock().unwrap().len(), 1, "not asked again the same day");
    *r.answers.lock().unwrap() = StatusCode::NO_CONTENT;
    assert!(it.tick(&db, now + Duration::hours(24)).await.unwrap());
}

#[tokio::test]
async fn a_no_draws_another_number() {
    let db = fresh_db().await;
    let (_, url) = receiver().await;
    let now = OffsetDateTime::now_utc();
    count(Some(true), &url).tick(&db, now).await.unwrap();
    let before = number(&db).await;
    count(Some(false), &url).tick(&db, now).await.unwrap();
    let after = number(&db).await;
    assert_ne!(before, after);
    count(Some(false), &url).tick(&db, now).await.unwrap();
    assert_eq!(number(&db).await, after, "once is enough");
}
