//! The count of installations (ADR-0125) against a local receiver: nothing leaves without a yes, then
//! exactly a number, the version, the week and its proof, once a week and after an update; a no draws
//! another number.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::{Arc, Mutex};

use axum::{Json, Router, extract::State, http::StatusCode, routing::post};
use bragnan_core::config::InstallCount;
use bragnan_core::install_proof;
use bragnan_db::{Db, sqlx, testing::fresh_db};
use bragnan_worker::install_count::Count;
use serde_json::Value;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

/// Found at once, even by a build made for tests.
const EASY: u32 = 8;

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
    let cfg = InstallCount {
        on,
        url: Some(url.to_owned()),
    };
    Count(cfg, EASY)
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
    let nowhere = InstallCount {
        on: Some(true),
        url: None,
    };
    let nowhere = Count(nowhere, EASY);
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
    let (id, version) = (number(&db).await, env!("CARGO_PKG_VERSION"));
    for (message, at) in sent.iter().zip([now, now + Duration::days(7)]) {
        let (week, proof) = (install_proof::week(at), message["proof"].as_u64().unwrap());
        assert!(install_proof::holds(id, version, &week, proof, EASY));
        assert_eq!(
            *message,
            serde_json::json!({ "id": id, "version": version, "week": week, "proof": proof }),
            "nothing else is in it"
        );
    }
    let shown: (Option<String>, Option<i64>) = sqlx::query_as("SELECT week, proof FROM install_count")
        .fetch_one(db.system())
        .await
        .unwrap();
    assert_eq!(shown.0.as_deref(), sent[1]["week"].as_str());
    assert_eq!(shown.1, sent[1]["proof"].as_i64());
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

/// As if what was sent and tried until now was by an older version: the instance was just updated.
async fn updated(db: &Db) {
    sqlx::query(
        "UPDATE install_count SET tried_version = '0.0.1',
                sent_version = CASE WHEN sent_at IS NULL THEN NULL ELSE '0.0.1' END",
    )
    .execute(db.system())
    .await
    .unwrap();
}

#[tokio::test]
async fn another_version_is_said_at_once_under_the_same_number() {
    let db = fresh_db().await;
    let (r, url) = receiver().await;
    let now = OffsetDateTime::now_utc();
    let it = count(Some(true), &url);
    assert!(it.tick(&db, now).await.unwrap());
    updated(&db).await;
    let after = now + Duration::hours(1);
    assert!(it.tick(&db, after).await.unwrap(), "not at the end of the week");
    assert!(!it.tick(&db, after + Duration::hours(1)).await.unwrap(), "once");
    assert!(!it.tick(&db, after + Duration::days(6)).await.unwrap());
    assert!(
        it.tick(&db, after + Duration::days(7)).await.unwrap(),
        "then every week"
    );
    let sent = r.got.lock().unwrap().clone();
    assert_eq!(sent.len(), 3);
    assert!(
        sent.iter().all(|m| m["id"] == sent[0]["id"]),
        "one installation, not several"
    );
}

#[tokio::test]
async fn another_version_that_did_not_arrive_is_said_the_next_day() {
    let db = fresh_db().await;
    let (r, url) = receiver().await;
    let now = OffsetDateTime::now_utc();
    let it = count(Some(true), &url);
    assert!(it.tick(&db, now).await.unwrap());
    updated(&db).await;
    *r.answers.lock().unwrap() = StatusCode::SERVICE_UNAVAILABLE;
    let after = now + Duration::hours(1);
    assert!(!it.tick(&db, after).await.unwrap());
    assert!(!it.tick(&db, after + Duration::hours(23)).await.unwrap());
    assert_eq!(r.got.lock().unwrap().len(), 2, "not asked again the same day");
    *r.answers.lock().unwrap() = StatusCode::NO_CONTENT;
    assert!(it.tick(&db, after + Duration::hours(24)).await.unwrap());
}

#[tokio::test]
async fn an_update_never_sends_without_a_yes() {
    let db = fresh_db().await;
    let (r, url) = receiver().await;
    let now = OffsetDateTime::now_utc();
    updated(&db).await;
    for on in [None, Some(false)] {
        assert!(!count(on, &url).tick(&db, now).await.unwrap());
    }
    assert!(r.got.lock().unwrap().is_empty());
}
