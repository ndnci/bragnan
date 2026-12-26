//! Health center (H-001): who sees which checks, unknown is never OK, workers report in, and the
//! diagnostics export carries no secrets.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use axum::{Router, body::Body};
use bragnan_api::{AppState, router};
use bragnan_core::blocks::{Blocked, Kind};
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
    // What a request may miss, and the assistant then asks for.
    assert_eq!(status_of(&report, "web_search").as_deref(), Some("off"));
    assert_eq!(status_of(&report, "chat_apps").as_deref(), Some("off"));
    assert_eq!(
        status_of(&report, "memory_search").as_deref(),
        Some("ok"),
        "its stand-in"
    );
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

    // What was given up is shown with its reason, and an administrator has it tried again.
    use bragnan_db::tries;
    assert_eq!(status_of(&report, "given_up").as_deref(), Some("ok"));
    for _ in 0..3 {
        tries::failed(
            db.system(),
            "python_runtime",
            "no space left for ada",
            tries::COSTLY,
        )
        .await
        .unwrap();
    }
    // While it is still tried, it is not given up.
    tries::failed(db.system(), "mail:x", "refused", tries::PATIENT)
        .await
        .unwrap();
    let (_, _, body) = call(&app, req("GET", "/api/v1/health", &ada, Value::Null)).await;
    let report: Value = serde_json::from_str(&body).unwrap();
    let given_up = report["checks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["id"] == "given_up")
        .unwrap();
    assert_eq!(
        (&given_up["status"], &given_up["facts"]["count"]),
        (&json!("warning"), &json!(1))
    );
    let item = &given_up["facts"]["items"][0];
    assert_eq!(
        (&item["kind"], &item["error"], &item["tries"]),
        (
            &json!("python_runtime"),
            &json!("no space left for ada"),
            &json!(3)
        )
    );
    let (_, _, diagnostics) = call(&app, req("GET", "/api/v1/admin/diagnostics", &ada, Value::Null)).await;
    assert!(diagnostics.contains("python_runtime") && !diagnostics.contains("no space left"));
    let (s, _, body) = call(
        &app,
        req("POST", "/api/v1/admin/health/recheck", &ada, Value::Null),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{body}");
    assert!(tries::may(db.system(), "python_runtime").await.unwrap());
    assert!(tries::may(db.system(), "mail:x").await.unwrap());

    // A server that suffers, as the worker saw it: Health says it, and that work waits.
    let strain = "INSERT INTO host_strain (cause, load, cores, memory_free) VALUES ('load', 320.4, 4, 41.0)";
    bragnan_db::sqlx::query(strain)
        .execute(db.system())
        .await
        .unwrap();
    let (_, _, body) = call(&app, req("GET", "/api/v1/health", &ada, Value::Null)).await;
    let report: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(status_of(&report, "host").as_deref(), Some("warning"));
    let host = report["checks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["id"] == "host")
        .unwrap();
    assert_eq!(
        host["facts"],
        json!({ "cause": "load", "load": 320.4, "cores": 4, "memory_free": 41.0, "waits": true })
    );

    // A limit met once says nothing; three times in a day, administrators are told, once, and Health lists it.
    let full = Blocked::new(Kind::SandboxPrograms).at(2, 2).could_take(4);
    bragnan_notify::blocks::met(&db, &full).await;
    let limits = |body: &str| {
        let report: Value = serde_json::from_str(body).unwrap();
        let checks = report["checks"].as_array().unwrap().clone();
        checks.into_iter().find(|c| c["id"] == "limits").unwrap()
    };
    let (_, _, body) = call(&app, req("GET", "/api/v1/health", &ada, Value::Null)).await;
    assert_eq!(limits(&body)["status"], "ok");
    for _ in 0..4 {
        bragnan_notify::blocks::met(&db, &full).await;
    }
    // A limit of one person is not counted.
    bragnan_notify::blocks::met(&db, &Blocked::new(Kind::StorageQuota)).await;
    let (_, _, body) = call(&app, req("GET", "/api/v1/health", &ada, Value::Null)).await;
    let check = limits(&body);
    assert_eq!(check["status"], "warning");
    assert_eq!(check["facts"]["count"], 1);
    let item = &check["facts"]["items"][0];
    assert_eq!(
        (
            &item["kind"],
            &item["times"],
            &item["limit"],
            &item["recommended"]
        ),
        (&json!("sandbox_programs"), &json!(5), &json!(2), &json!(4))
    );
    let told: i64 = bragnan_db::sqlx::query_scalar(
        "SELECT count(*) FROM notifications WHERE kind = 'instance.limit_reached'",
    )
    .fetch_one(db.system())
    .await
    .unwrap();
    assert_eq!(told, 1);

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
    assert_eq!(ids, vec!["own_sign_in", "own_access"]);
    let (s, _, _) = call(
        &app,
        req("POST", "/api/v1/admin/health/recheck", &bob, Value::Null),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, _, _) = call(&app, req("GET", "/api/v1/admin/diagnostics", &bob, Value::Null)).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, _, _) = call(&app, req("POST", "/api/v1/admin/vault/rotate", &bob, Value::Null)).await;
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

fn check_of(report: &Value, id: &str) -> Value {
    report["checks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["id"] == id)
        .cloned()
        .unwrap()
}

/// After a new master key, an administrator re-encrypts the older secrets with a button, not a
/// command: one job however many clicks, shown as running, and a new one once it has ended.
#[tokio::test]
async fn older_secrets_are_re_encrypted_with_a_button() {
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
    let old = bragnan_vault::Envelope::new(Arc::new(bragnan_vault::Keyring::from_key(1, [8u8; 32])));
    let BootstrapState::Issued { token, .. } = bootstrap::ensure_token(&db, time::Duration::minutes(5))
        .await
        .unwrap()
    else {
        panic!("token expected");
    };
    // A secret sealed with the first key.
    let app = router(AppState::new(cfg.clone(), db.clone(), old));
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
    let (s, _, body) = call(
        &app,
        req(
            "POST",
            "/api/v1/vault/items",
            &ada,
            json!({ "kind": "login", "name": "Example", "fields": { "username": "ada", "password": "hunter2-hunter2" } }),
        ),
    )
    .await;
    assert!(s.is_success(), "{body}");

    // The operator adds a second key: the secret now uses an older one.
    let ring = bragnan_vault::Keyring::parse(&format!(
        "v1:{}\nv2:{}\n",
        base64_of([8u8; 32]),
        base64_of([9u8; 32])
    ))
    .unwrap();
    let app = router(AppState::new(
        cfg,
        db.clone(),
        bragnan_vault::Envelope::new(Arc::new(ring)),
    ));
    let health = || async {
        let (_, _, body) = call(&app, req("GET", "/api/v1/health", &ada, Value::Null)).await;
        check_of(&serde_json::from_str(&body).unwrap(), "vault_keys")
    };
    let c = health().await;
    assert_eq!(
        (
            c["status"].as_str(),
            &c["facts"]["outdated"],
            &c["facts"]["rotating"]
        ),
        (Some("warning"), &json!(1), &json!(false))
    );

    let rotate = || async {
        let (s, _, body) = call(&app, req("POST", "/api/v1/admin/vault/rotate", &ada, Value::Null)).await;
        assert_eq!(s, StatusCode::ACCEPTED, "{body}");
        serde_json::from_str::<Value>(&body).unwrap()["queued"].clone()
    };
    let (a, b) = tokio::join!(rotate(), rotate());
    let mut queued = [a, b];
    queued.sort_by_key(|v| v.as_bool());
    assert_eq!(queued, [json!(false), json!(true)], "two clicks, one job");
    assert_eq!(health().await["facts"]["rotating"], true);
    let jobs: i64 = bragnan_db::sqlx::query_scalar("SELECT count(*) FROM jobs WHERE kind = 'vault.rewrap'")
        .fetch_one(db.system())
        .await
        .unwrap();
    assert_eq!(jobs, 1);

    // Once that job has ended, a new click queues a new one.
    bragnan_db::sqlx::query(
        "UPDATE jobs SET status = 'dead', finished_at = now() WHERE kind = 'vault.rewrap'",
    )
    .execute(db.system())
    .await
    .unwrap();
    assert_eq!(rotate().await, true);
}

fn base64_of(key: [u8; 32]) -> String {
    use base64::Engine as _;
    base64::engine::general_purpose::STANDARD.encode(key)
}
