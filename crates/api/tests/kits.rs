//! Science kits through the API (ADR-0100): asked for by an administrator once the workshop is on,
//! uninstalled, and recorded in the audit log. Installing them is covered by the agent's `kits` tests
//! and crates/sandbox/tests/workshop.rs.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{sync::Arc, time::Duration};

use axum::{Json, Router, body::Body, routing::get};
use bragnan_api::{AppState, router};
use bragnan_core::config::Config;
use bragnan_db::{Db, Scope, sqlx, testing::fresh_db};
use bragnan_identity::bootstrap::{self, BootstrapState};
use http::{Request, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;
use uuid::Uuid;

struct Instance {
    app: Router,
    db: Db,
    session: String,
    csrf: String,
    scope: Scope,
}

impl Instance {
    async fn ask(&self, method: &str, uri: &str, body: Value) -> (StatusCode, Value) {
        let req = Request::builder()
            .method(method)
            .uri(format!("/api/v1{uri}"))
            .header(header::CONTENT_TYPE, "application/json")
            .header(
                header::COOKIE,
                format!("bragnan_session={}; bragnan_csrf={}", self.session, self.csrf),
            )
            .header("x-csrf-token", &self.csrf)
            .body(if body.is_null() {
                Body::empty()
            } else {
                Body::from(body.to_string())
            })
            .unwrap();
        let res = self.app.clone().oneshot(req).await.unwrap();
        let status = res.status();
        let bytes = res.into_body().collect().await.unwrap().to_bytes();
        (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
    }

    async fn row(&self, kit: &str) -> Option<String> {
        sqlx::query_scalar("SELECT state FROM instance_kits WHERE kit = $1")
            .bind(kit)
            .fetch_optional(self.db.system())
            .await
            .unwrap()
    }
}

/// An instance with a sandbox's address, where nothing answers.
async fn instance() -> Instance {
    instance_with("http://127.0.0.1:9".into()).await
}

async fn instance_with(sandbox: String) -> Instance {
    instance_told(sandbox, &[]).await
}

/// The same, with what the installer wrote for it.
async fn instance_told(sandbox: String, told: &'static [(&'static str, &'static str)]) -> Instance {
    let db = fresh_db().await;
    let storage = std::env::temp_dir().join(format!("bragnan-kits-{}", Uuid::now_v7()));
    let cfg = Config::from_lookup(move |k| match k {
        "BRAGNAN_MODE" => Some("test".into()),
        "BRAGNAN_FEATURE_SCIENCE_KITS" => Some("on".into()),
        "BRAGNAN_PUBLIC_URL" => Some("http://localhost:3000".into()),
        "DATABASE_URL" => Some("postgres://unused".into()),
        "BRAGNAN_STORAGE_DIR" => Some(storage.to_string_lossy().into_owned()),
        "BRAGNAN_SANDBOX_URL" => Some(sandbox.clone()),
        "BRAGNAN_SANDBOX_TOKEN" => Some(bragnan_sandbox::testing::TOKEN.to_owned()),
        _ => told
            .iter()
            .find(|(name, _)| *name == k)
            .map(|(_, v)| (*v).to_owned()),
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
    let res = app
        .clone()
        .oneshot(
            Request::post("/api/v1/setup/bootstrap")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({ "token": token.expose(), "email": "ada@example.test",
                            "password": "correct horse battery staple",
                            "display_name": "Ada", "locale": "en", "timezone": "UTC" })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    let cookie = |name: &str| {
        res.headers()
            .get_all(header::SET_COOKIE)
            .iter()
            .filter_map(|v| v.to_str().ok()?.split(';').next()?.split_once('='))
            .find(|(n, v)| *n == name && !v.is_empty())
            .map(|(_, v)| v.to_owned())
            .unwrap()
    };
    let (session, csrf) = (cookie("bragnan_session"), cookie("bragnan_csrf"));
    let (tenant_id, user_id) = sqlx::query_as("SELECT tenant_id, id FROM users")
        .fetch_one(db.system())
        .await
        .unwrap();
    Instance {
        app,
        db,
        session,
        csrf,
        scope: Scope { tenant_id, user_id },
    }
}

#[tokio::test]
async fn administrators_ask_for_kits_once_the_workshop_is_on() {
    let i = instance().await;

    // The catalog, with nothing installed and a workshop that is off.
    let (s, v) = i.ask("GET", "/admin/kits", Value::Null).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["workshop"]["configured"], json!(true));
    assert_eq!(v["workshop"]["on"], json!(false));
    assert_eq!(v["workshop"]["ready"], json!(false));
    let kits = v["kits"].as_array().unwrap();
    assert_eq!(kits.len(), bragnan_agent::kits::catalog().len());
    assert!(
        kits.iter()
            .all(|k| k["state"].is_null() && k["update"] == json!(false))
    );
    let data = kits.iter().find(|k| k["id"] == "data").unwrap();
    assert_eq!(data["skills"].as_array().unwrap().len(), 2);
    assert!(["good", "tight"].contains(&data["fit"].as_str().unwrap()));

    // Off: refused, and nothing recorded.
    let (s, _) = i.ask("POST", "/admin/kits/data", Value::Null).await;
    assert_eq!(s, StatusCode::CONFLICT);
    assert_eq!(i.row("data").await, None);

    let features = json!({ "internet": false, "browser": false, "app_builds": false, "workshop": true });
    let (s, _) = i.ask("PUT", "/admin/sandbox", features).await;
    assert_eq!(s, StatusCode::OK);
    let (s, v) = i.ask("POST", "/admin/kits/data", Value::Null).await;
    assert_eq!(s, StatusCode::OK);
    let data = v["kits"]
        .as_array()
        .unwrap()
        .iter()
        .find(|k| k["id"] == "data")
        .unwrap();
    assert_eq!(data["state"], json!("waiting"));
    assert_eq!(i.row("data").await.as_deref(), Some("waiting"));
    // Asking twice changes nothing; a kit that does not exist is not found.
    let (s, _) = i.ask("POST", "/admin/kits/data", Value::Null).await;
    assert_eq!(s, StatusCode::OK);
    let (s, _) = i.ask("POST", "/admin/kits/everything", Value::Null).await;
    assert_eq!(s, StatusCode::NOT_FOUND);

    // Uninstalled: the worker deletes its folder, then forgets it.
    let (s, _) = i.ask("DELETE", "/admin/kits/data", Value::Null).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    assert_eq!(i.row("data").await.as_deref(), Some("removing"));
    let (s, _) = i.ask("DELETE", "/admin/kits/maths", Value::Null).await;
    assert_eq!(s, StatusCode::NOT_FOUND);

    let actions: Vec<String> = sqlx::query_scalar(
        "SELECT action FROM audit_log WHERE target_type = 'kit' AND tenant_id = $1 ORDER BY created_at",
    )
    .bind(i.scope.tenant_id)
    .fetch_all(i.db.system())
    .await
    .unwrap();
    assert_eq!(
        actions,
        ["admin.kits.install", "admin.kits.install", "admin.kits.remove"]
    );
}

/// Installing a kit keeps the disk busy, and measuring the kits then takes minutes: the screen
/// opens all the same, without the free space.
#[tokio::test]
async fn a_controller_slow_to_measure_the_disk_does_not_hold_the_screen() {
    let health = json!({ "engine": true, "isolation": "gvisor", "free_slots": 1, "workshop": true,
                         "workshop_image": { "state": "ready" } });
    let controller = Router::new()
        .route("/healthz", get(move || async move { Json(health) }))
        .route("/v1/kits/space", get(std::future::pending::<StatusCode>));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, controller).await.unwrap() });
    let i = instance_with(format!("http://{address}")).await;

    let asked = i.ask("GET", "/admin/kits", Value::Null);
    let (s, v) = tokio::time::timeout(Duration::from_secs(20), asked)
        .await
        .expect("answers without the measure");
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["workshop"]["ready"], json!(true));
    assert_eq!(v["free_bytes"], Value::Null);
    assert!(!v["kits"].as_array().unwrap().is_empty());
}

/// Whoever waits for a kit sees what its installation writes, and why it stopped.
#[tokio::test]
async fn an_installation_shows_what_it_writes() {
    let health = json!({ "engine": true, "isolation": "gvisor", "free_slots": 1, "workshop": true,
                         "workshop_image": { "state": "downloading",
                                             "pull": { "received_bytes": 80, "parts": 2, "parts_done": 1, "percent": 86 } } });
    let maths = bragnan_agent::kits::find("maths").unwrap().folder();
    let said = json!({ "folder": maths, "lines": ["Linking numpy", "Linking scipy"] });
    let controller = Router::new()
        .route("/healthz", get(move || async move { Json(health) }))
        .route("/v1/kits/said", get(move || async move { Json(said) }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, controller).await.unwrap() });
    let i = instance_with(format!("http://{address}")).await;
    let shown = |v: &Value, id: &str| {
        v["kits"]
            .as_array()
            .unwrap()
            .iter()
            .find(|k| k["id"] == id)
            .unwrap()["said"]
            .clone()
    };

    let features = json!({ "internet": false, "browser": false, "app_builds": false, "workshop": true });
    assert_eq!(i.ask("PUT", "/admin/sandbox", features).await.0, StatusCode::OK);
    for kit in ["maths", "data"] {
        assert_eq!(
            i.ask("POST", &format!("/admin/kits/{kit}"), Value::Null).await.0,
            StatusCode::OK
        );
    }
    let (_, v) = i.ask("GET", "/admin/kits", Value::Null).await;
    assert_eq!(shown(&v, "maths"), Value::Null);
    for (state, error) in [("installing", None), ("failed", Some("The disk is full."))] {
        sqlx::query("UPDATE instance_kits SET state = $1, error = $2")
            .bind(state)
            .bind(error)
            .execute(i.db.system())
            .await
            .unwrap();
        let (_, v) = i.ask("GET", "/admin/kits", Value::Null).await;
        assert_eq!(shown(&v, "maths"), json!("Linking numpy\nLinking scipy"));
        // The words are those of one kit.
        assert_eq!(shown(&v, "data"), Value::Null);
    }

    let (_, v) = i.ask("GET", "/admin/sandbox", Value::Null).await;
    assert_eq!(v["controller"]["workshop_image"]["pull"]["percent"], json!(86));
}

async fn model_downloads(db: &Db) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM jobs WHERE kind = $1")
        .bind(bragnan_agent::embedding_models::INSTALL_KIND)
        .fetch_one(db.system())
        .await
        .unwrap()
}

/// What was chosen in the installer reaches an instance whose first account is made in the browser.
#[tokio::test]
async fn the_first_account_brings_what_the_installer_was_told() {
    let sandbox = || "http://127.0.0.1:9".to_owned();
    let told = instance_told(
        sandbox(),
        &[
            ("BRAGNAN_INSTALL_KITS", "data"),
            ("BRAGNAN_INSTALL_MEMORY_SEARCH", "on"),
        ],
    )
    .await;
    assert_eq!(told.row("data").await.as_deref(), Some("waiting"));
    assert_eq!(model_downloads(&told.db).await, 1);

    let nothing = instance_with(sandbox()).await;
    assert_eq!(nothing.row("data").await, None);
    assert_eq!(model_downloads(&nothing.db).await, 0);
}
