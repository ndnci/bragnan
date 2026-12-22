//! Updates (H-003): administrators only, "check now" queues the job, releases come from the
//! last verified manifest.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use axum::{Router, body::Body};
use bragnan_api::{AppState, router};
use bragnan_core::config::Config;
use bragnan_db::sqlx;
use bragnan_db::testing::fresh_db;
use bragnan_identity::bootstrap::{self, BootstrapState};
use http::{HeaderMap, Request, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;

const PASSWORD: &str = "correct horse battery staple";

async fn call(app: &Router, req: Request<Body>) -> (StatusCode, HeaderMap, String) {
    let res = app.clone().oneshot(req).await.expect("response");
    let status = res.status();
    let headers = res.headers().clone();
    let bytes = res.into_body().collect().await.expect("body").to_bytes();
    (status, headers, String::from_utf8_lossy(&bytes).into_owned())
}

fn cookies(headers: &HeaderMap) -> (String, String) {
    let get = |name: &str| {
        headers
            .get_all(header::SET_COOKIE)
            .iter()
            .find_map(|v| {
                let pair = v.to_str().ok()?.split(';').next()?;
                pair.strip_prefix(&format!("{name}="))
                    .filter(|v| !v.is_empty())
                    .map(str::to_owned)
            })
            .unwrap()
    };
    (get("bragnan_session"), get("bragnan_csrf"))
}

fn req(method: &str, uri: &str, who: &(String, String), body: Value) -> Request<Body> {
    Request::builder()
        .method(method)
        .uri(uri)
        .header(header::CONTENT_TYPE, "application/json")
        .header(
            header::COOKIE,
            format!("bragnan_session={}; bragnan_csrf={}", who.0, who.1),
        )
        .header("x-csrf-token", &who.1)
        .body(if body.is_null() {
            Body::empty()
        } else {
            Body::from(body.to_string())
        })
        .unwrap()
}

fn public(uri: &str, body: Value) -> Request<Body> {
    Request::post(uri)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .unwrap()
}

fn get(uri: &str, who: &(String, String)) -> Request<Body> {
    req("GET", uri, who, Value::Null)
}

async fn instance(updates: bool) -> (bragnan_db::Db, Router, (String, String), (String, String)) {
    let db = fresh_db().await;
    let storage = std::env::temp_dir().join(format!("bragnan-updates-{}", uuid::Uuid::now_v7()));
    std::fs::create_dir_all(&storage).unwrap();
    let cfg = Config::from_lookup(|k| match k {
        "BRAGNAN_MODE" => Some("test".into()),
        "BRAGNAN_PUBLIC_URL" => Some("http://localhost:3000".into()),
        "DATABASE_URL" => Some("postgres://unused".into()),
        "BRAGNAN_STORAGE_DIR" => Some(storage.to_string_lossy().into_owned()),
        "BRAGNAN_UPDATE_MANIFEST_URL" if updates => Some("https://releases.example.test/bragnan.json".into()),
        "BRAGNAN_UPDATE_PUBLIC_KEY" if updates => Some("AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=".into()),
        _ => None,
    })
    .expect("config");
    let envelope = bragnan_vault::Envelope::new(Arc::new(bragnan_vault::Keyring::from_key(1, [8u8; 32])));
    let app = router(AppState::new(cfg, db.clone(), envelope));
    let BootstrapState::Issued { token, .. } = bootstrap::ensure_token(&db, time::Duration::minutes(5))
        .await
        .unwrap()
    else {
        panic!("token expected");
    };
    let (_, h, _) = call(
        &app,
        public(
            "/api/v1/setup/bootstrap",
            json!({ "token": token.expose(), "email": "ada@example.test", "password": PASSWORD,
                    "display_name": "Ada", "locale": "en", "timezone": "UTC" }),
        ),
    )
    .await;
    let ada = cookies(&h);
    let (_, _, inv) = call(
        &app,
        req(
            "POST",
            "/api/v1/invitations",
            &ada,
            json!({ "email": "bob@example.test" }),
        ),
    )
    .await;
    let inv: Value = serde_json::from_str(&inv).unwrap();
    let token = inv["link"]
        .as_str()
        .unwrap()
        .split("token=")
        .nth(1)
        .unwrap()
        .to_owned();
    let (_, h, _) = call(
        &app,
        public(
            "/api/v1/invitations/accept",
            json!({ "token": token, "display_name": "Bob", "password": "another long passphrase",
                    "locale": "en", "timezone": "UTC" }),
        ),
    )
    .await;
    let bob = cookies(&h);
    (db, app, ada, bob)
}

#[tokio::test]
async fn updates_are_off_until_set_up() {
    let (_, app, ada, bob) = instance(false).await;
    let (s, _, body) = call(&app, get("/api/v1/admin/updates", &ada)).await;
    assert_eq!(s, StatusCode::OK, "{body}");
    let v: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(v["enabled"], false);
    assert_eq!(v["current_version"], env!("CARGO_PKG_VERSION"));
    let (s, _, _) = call(
        &app,
        req("POST", "/api/v1/admin/updates/check", &ada, Value::Null),
    )
    .await;
    assert_eq!(s, StatusCode::CONFLICT);
    let (s, _, _) = call(&app, get("/api/v1/admin/updates", &bob)).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn check_now_queues_a_check_and_releases_are_shown() {
    let (db, app, ada, bob) = instance(true).await;
    let (s, _, _) = call(
        &app,
        req("POST", "/api/v1/admin/updates/check", &bob, Value::Null),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, _, _) = call(
        &app,
        req("POST", "/api/v1/admin/updates/check", &ada, Value::Null),
    )
    .await;
    assert_eq!(s, StatusCode::ACCEPTED);
    // Asked twice, it is one check, under way until the worker is done with it.
    let (_, _, body) = call(
        &app,
        req("POST", "/api/v1/admin/updates/check", &ada, Value::Null),
    )
    .await;
    let v: Value = serde_json::from_str(&body).unwrap();
    assert_eq!((v["checking"].as_bool(), v["error"].as_str()), (Some(true), None));
    let queued: i64 = sqlx::query_scalar("SELECT count(*) FROM jobs WHERE kind = 'updates.check'")
        .fetch_one(db.system())
        .await
        .unwrap();
    assert_eq!(queued, 1);
    // No worker takes it: said, rather than waited for without an end.
    let state = async |change: &str| -> Value {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "UPDATE jobs SET {change} WHERE kind = 'updates.check'"
        )))
        .execute(db.system())
        .await
        .unwrap();
        let (_, _, body) = call(&app, get("/api/v1/admin/updates", &ada)).await;
        serde_json::from_str(&body).unwrap()
    };
    let v = state("run_at = now() - interval '5 minutes'").await;
    assert_eq!(
        (v["checking"].as_bool(), v["error"].as_str()),
        (Some(false), Some("no_answer"))
    );
    let v = state("status = 'running'").await;
    assert_eq!(v["checking"], true);
    let v = state("status = 'succeeded'").await;
    assert_eq!(
        (v["checking"].as_bool(), v["error"].as_str()),
        (Some(false), None)
    );

    // What the worker would have recorded after verifying a manifest.
    sqlx::query(
        r#"UPDATE update_status SET checked_at = now(), releases = '[{"version":"9.0.0","channel":"stable",
           "date":"2030-01-01","notes":{"en":"New."},"images":{"server":"sha256:ab"},"url":null,
           "rollback":"restore","breaking":true}]'"#,
    )
    .execute(db.system())
    .await
    .unwrap();
    let (_, _, body) = call(&app, get("/api/v1/admin/updates", &ada)).await;
    let v: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(v["enabled"], true);
    assert_eq!(v["channel"], "stable");
    assert_eq!(v["releases"][0]["version"], "9.0.0");
    assert_eq!(v["releases"][0]["breaking"], true);
    assert!(v["checked_at"].is_string());

    // After an update, what the previous version had found is not offered again.
    sqlx::query(
        "UPDATE update_status SET releases = releases || jsonb_build_array(
           releases->0 || jsonb_build_object('version', $1::text), releases->0 || '{\"version\":\"0.0.1\"}'::jsonb)",
    )
    .bind(env!("CARGO_PKG_VERSION"))
    .execute(db.system())
    .await
    .unwrap();
    let (_, _, body) = call(&app, get("/api/v1/admin/updates", &ada)).await;
    let v: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(v["releases"].as_array().unwrap().len(), 1, "{v}");
}

#[tokio::test]
async fn an_administrator_switches_the_checks_off_and_on() {
    let (db, app, ada, bob) = instance(true).await;
    sqlx::query(
        r#"UPDATE update_status SET checked_at = now(), releases = '[{"version":"9.0.0","channel":"stable",
           "date":"2030-01-01","notes":{"en":"New."},"images":{},"url":null,"rollback":"restore","breaking":false}]'"#,
    )
    .execute(db.system())
    .await
    .unwrap();
    let (s, _, _) = call(
        &app,
        req(
            "PUT",
            "/api/v1/admin/updates/checks",
            &bob,
            json!({ "on": false }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);

    let (s, _, body) = call(
        &app,
        req(
            "PUT",
            "/api/v1/admin/updates/checks",
            &ada,
            json!({ "on": false }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{body}");
    let v: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(v["checks_on"], false);
    assert_eq!(
        v["releases"],
        json!([]),
        "nothing is offered while checks are off"
    );
    let (s, _, _) = call(
        &app,
        req("POST", "/api/v1/admin/updates/check", &ada, Value::Null),
    )
    .await;
    assert_eq!(s, StatusCode::CONFLICT);
    let (_, _, health) = call(&app, get("/api/v1/health", &ada)).await;
    let health: Value = serde_json::from_str(&health).unwrap();
    let check = health["checks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["id"] == "updates")
        .unwrap()
        .clone();
    assert_eq!(check["status"], "off", "{check}");

    // On again: the releases come back and a check is queued at once.
    let (_, _, body) = call(
        &app,
        req("PUT", "/api/v1/admin/updates/checks", &ada, json!({ "on": true })),
    )
    .await;
    let v: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(v["checks_on"], true);
    assert_eq!(v["releases"][0]["version"], "9.0.0");
    let queued: i64 = sqlx::query_scalar("SELECT count(*) FROM jobs WHERE kind = 'updates.check'")
        .fetch_one(db.system())
        .await
        .unwrap();
    assert_eq!(queued, 1);
    let audited: i64 =
        sqlx::query_scalar("SELECT count(*) FROM audit_log WHERE action = 'admin.updates.checks'")
            .fetch_one(db.system())
            .await
            .unwrap();
    assert_eq!(audited, 2);
}
