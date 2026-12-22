//! Robots that learn in a simulation (ADR-0114, level 3) through the API: what it needs, what is refused, and
//! who sees it. The work itself is covered by crates/agent/tests/training.rs.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use axum::{Router, body::Body};
use bragnan_api::{AppState, router};
use bragnan_core::config::Config;
use bragnan_db::{Db, Scope, sqlx, testing::fresh_db};
use bragnan_identity::bootstrap::{self, BootstrapState};
use bragnan_sandbox::images::ImageState;
use bragnan_sandbox::testing::stand_in;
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
}

/// An instance with this sandbox, and its administrator signed in.
async fn instance(sandbox: &str) -> Instance {
    let sandbox = sandbox.to_owned();
    let db = fresh_db().await;
    let storage = std::env::temp_dir().join(format!("bragnan-robots-{}", Uuid::now_v7()));
    let cfg = Config::from_lookup(move |k| match k {
        "BRAGNAN_MODE" => Some("test".into()),
        "BRAGNAN_PUBLIC_URL" => Some("http://localhost:3000".into()),
        "DATABASE_URL" => Some("postgres://unused".into()),
        "BRAGNAN_STORAGE_DIR" => Some(storage.to_string_lossy().into_owned()),
        "BRAGNAN_SANDBOX_URL" => Some(sandbox.clone()),
        "BRAGNAN_SANDBOX_TOKEN" => Some(bragnan_sandbox::testing::TOKEN.to_owned()),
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
async fn a_robot_is_asked_followed_and_deleted() {
    let sandbox = stand_in(ImageState::Ready).await;
    let i = instance(&sandbox.url).await;
    let missing = async || i.ask("GET", "/robots", Value::Null).await.1["missing"].clone();
    let new = json!({ "name": "Pole", "task": "balance" });

    // What it needs, one thing after the other; nothing starts before.
    assert_eq!(missing().await, "workshop");
    assert_eq!(
        i.ask("POST", "/robots", new.clone()).await.0,
        StatusCode::CONFLICT
    );
    sqlx::query("UPDATE instance_settings SET sandbox_workshop = true")
        .execute(i.db.system())
        .await
        .unwrap();
    assert_eq!(missing().await, "kit");
    sqlx::query(
        "INSERT INTO instance_kits (kit, version, folder, state) VALUES ('simulation', '1', 'simulation-1', 'ready')",
    )
    .execute(i.db.system())
    .await
    .unwrap();
    assert_eq!(missing().await, Value::Null);

    // Only the durations offered; then the usual one, and no second robot beside it.
    let odd = json!({ "name": "Pole", "task": "balance", "minutes": 600 });
    let (s, v) = i.ask("POST", "/robots", odd).await;
    assert_eq!(
        (s, &v["fields"][0]["field"]),
        (StatusCode::UNPROCESSABLE_ENTITY, &json!("minutes")),
        "{v}"
    );
    let (s, r) = i.ask("POST", "/robots", new.clone()).await;
    assert_eq!((s, &r["status"]), (StatusCode::ACCEPTED, &json!("queued")), "{r}");
    assert_eq!((&r["minutes"], &r["varied"]), (&json!(15), &json!(false)));
    assert_eq!(i.ask("POST", "/robots", new).await.0, StatusCode::CONFLICT);
    let one = format!("/robots/{}", r["id"].as_str().unwrap());

    // Renamed, stopped, read again.
    let (_, v) = i.ask("PATCH", &one, json!({ "name": " My  pole " })).await;
    assert_eq!(v["name"], "My pole");
    let (s, _) = i.ask("PATCH", &one, json!({ "name": " " })).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    let (_, v) = i.ask("POST", &format!("{one}/stop"), Value::Null).await;
    assert_eq!(v["status"], "stopped");
    let (_, v) = i.ask("GET", &one, Value::Null).await;
    assert_eq!((&v["report"], &v["scene_file_id"]), (&Value::Null, &Value::Null));

    // One that does not exist is not found; deleted, it is gone.
    let nobody = format!("/robots/{}", Uuid::now_v7());
    assert_eq!(i.ask("GET", &nobody, Value::Null).await.0, StatusCode::NOT_FOUND);
    assert_eq!(i.ask("DELETE", &one, Value::Null).await.0, StatusCode::NO_CONTENT);
    assert_eq!(i.ask("GET", &one, Value::Null).await.0, StatusCode::NOT_FOUND);
    let left: i64 = sqlx::query_scalar("SELECT count(*) FROM robots WHERE user_id = $1")
        .bind(i.scope.user_id)
        .fetch_one(i.db.system())
        .await
        .unwrap();
    assert_eq!(left, 0);
}
