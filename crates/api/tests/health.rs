//! Health center (H-001): who sees which checks, unknown is never OK, workers report in, and the
//! diagnostics export carries no secrets.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use axum::{Router, body::Body};
use bragnan_api::{AppState, router};
use bragnan_core::config::Config;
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

fn status_of(report: &Value, id: &str) -> Option<String> {
    report["checks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["id"] == id)
        .map(|c| c["status"].as_str().unwrap().to_owned())
}

#[tokio::test]
async fn health_checks_per_role_workers_and_redacted_diagnostics() {
    let db = fresh_db().await;
    let storage = std::env::temp_dir().join(format!("bragnan-health-{}", uuid::Uuid::now_v7()));
    std::fs::create_dir_all(&storage).unwrap();
    let cfg = Config::from_lookup(|k| match k {
        "BRAGNAN_MODE" => Some("test".into()),
        "BRAGNAN_PUBLIC_URL" => Some("http://localhost:3000".into()),
        "DATABASE_URL" => Some("postgres://bragnan_owner:db-password-123@localhost/unused".into()),
        "BRAGNAN_STORAGE_DIR" => Some(storage.to_string_lossy().into_owned()),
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

    // The administrator sees the instance; nothing is OK just because it is unknown.
    let (s, _, body) = call(&app, req("GET", "/api/v1/health", &ada, Value::Null)).await;
    assert_eq!(s, StatusCode::OK, "{body}");
    let report: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(report["instance"], true);
    assert_eq!(status_of(&report, "database").as_deref(), Some("ok"));
    assert_eq!(
        status_of(&report, "worker").as_deref(),
        Some("critical"),
        "no worker has reported"
    );
    // Nothing has recorded a backup yet: that is a warning, never "unknown".
    assert_eq!(status_of(&report, "backups").as_deref(), Some("warning"));
    let backups = report["checks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["id"] == "backups")
        .unwrap();
    assert_eq!(backups["facts"]["never"], true, "{backups}");
    assert_eq!(status_of(&report, "email").as_deref(), Some("off"));
    assert_eq!(status_of(&report, "own_sign_in").as_deref(), Some("warning"));
    assert_eq!(status_of(&report, "admins_sign_in").as_deref(), Some("warning"));
    assert_eq!(status_of(&report, "https").as_deref(), Some("ok"), "localhost");
    assert!(["ok", "warning", "critical"].contains(&status_of(&report, "disk").unwrap().as_str()));
    // Worst first.
    assert_eq!(report["checks"][0]["status"], "critical");

    // A worker reports in.
    bragnan_db::sqlx::query(
        "INSERT INTO worker_heartbeats (worker_id, queues, version) VALUES ('w1', '{default}', '0.1.0')",
    )
    .execute(db.system())
    .await
    .unwrap();
    let (_, _, body) = call(&app, req("GET", "/api/v1/health", &ada, Value::Null)).await;
    let report: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(status_of(&report, "worker").as_deref(), Some("ok"));

    // Someone else sees only what concerns their own account.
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
    let (s, h, body) = call(
        &app,
        public(
            "/api/v1/invitations/accept",
            json!({ "token": token, "display_name": "Bob", "password": "another long passphrase",
                    "locale": "en", "timezone": "UTC" }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::NO_CONTENT, "{body}");
    let bob = cookies(&h);
    let (_, _, body) = call(&app, req("GET", "/api/v1/health", &bob, Value::Null)).await;
    let report: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(report["instance"], false);
    let ids: Vec<&str> = report["checks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, vec!["own_sign_in"]);
    let (s, _, _) = call(&app, req("GET", "/api/v1/admin/diagnostics", &bob, Value::Null)).await;
    assert_eq!(s, StatusCode::FORBIDDEN);

    // Diagnostics: a JSON download without secrets or personal data.
    let (s, h, body) = call(&app, req("GET", "/api/v1/admin/diagnostics", &ada, Value::Null)).await;
    assert_eq!(s, StatusCode::OK);
    assert!(
        h[header::CONTENT_DISPOSITION]
            .to_str()
            .unwrap()
            .starts_with("attachment;")
    );
    let doc: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(doc["settings"]["smtp"], "unset");
    assert_eq!(doc["workers"].as_array().unwrap().len(), 1);
    for secret in [
        "db-password-123",
        "ada@example.test",
        "bob@example.test",
        "localhost:3000",
        "bragnan_owner",
    ] {
        assert!(!body.contains(secret), "diagnostics contain {secret}");
    }
}
