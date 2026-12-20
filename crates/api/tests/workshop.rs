//! The workshop's screen (ADR-0090) through the API: off until an administrator turns it on, one
//! thing at a time, handed to the worker, and each person sees only their own. What happens in the
//! containers is covered by crates/agent/tests/workshop.rs.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use axum::{Router, body::Body};
use bragnan_agent::workshops::{self, WORK_KIND};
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

    async fn jobs(&self) -> Vec<Value> {
        sqlx::query_scalar("SELECT payload FROM jobs WHERE kind = $1 ORDER BY created_at")
            .bind(WORK_KIND)
            .fetch_all(self.db.system())
            .await
            .unwrap()
    }
}

/// An instance with a sandbox's address, where nothing answers.
async fn instance() -> Instance {
    let db = fresh_db().await;
    let storage = std::env::temp_dir().join(format!("bragnan-workshop-{}", Uuid::now_v7()));
    let cfg = Config::from_lookup(move |k| match k {
        "BRAGNAN_MODE" => Some("test".into()),
        "BRAGNAN_PUBLIC_URL" => Some("http://localhost:3000".into()),
        "DATABASE_URL" => Some("postgres://unused".into()),
        "BRAGNAN_STORAGE_DIR" => Some(storage.to_string_lossy().into_owned()),
        "BRAGNAN_SANDBOX_URL" => Some("http://127.0.0.1:9".into()),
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
async fn the_screen_shows_the_workshop_and_hands_work_to_the_worker_one_at_a_time() {
    let i = instance().await;

    // Off: it says so, and nothing can be asked of it.
    let (s, v) = i.ask("GET", "/workshop", Value::Null).await;
    assert_eq!(
        (s, &v["available"], &v["exists"]),
        (StatusCode::OK, &json!(false), &json!(false))
    );
    let (s, _) = i
        .ask("POST", "/workshop/work", json!({ "action": "snapshot" }))
        .await;
    assert_eq!(s, StatusCode::CONFLICT);

    let features = json!({ "internet": false, "browser": false, "app_builds": false, "workshop": true });
    let (s, v) = i.ask("PUT", "/admin/sandbox", features).await;
    assert_eq!(
        (s, &v["features"]["workshop"]),
        (StatusCode::OK, &json!(true)),
        "{v}"
    );

    // On, and never used: nothing to work on, and no space measured.
    let (_, v) = i.ask("GET", "/workshop", Value::Null).await;
    assert_eq!((&v["available"], &v["exists"]), (&json!(true), &json!(false)));
    let (s, _) = i
        .ask("POST", "/workshop/work", json!({ "action": "snapshot" }))
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, v) = i.ask("GET", "/workshop/space", Value::Null).await;
    assert_eq!((s, &v["used_bytes"]), (StatusCode::OK, &json!(0)), "{v}");

    let mut tx = i.db.scoped(i.scope).await.unwrap();
    let w = workshops::ensure(&mut tx, i.scope).await.unwrap();
    tx.commit().await.unwrap();
    sqlx::query(
        "INSERT INTO workshop_packages (workshop_id, tenant_id, user_id, source, name, spec)
         VALUES ($1, $2, $3, 'system', 'ffmpeg', 'ffmpeg=8')",
    )
    .bind(w.id)
    .bind(i.scope.tenant_id)
    .bind(i.scope.user_id)
    .execute(i.db.system())
    .await
    .unwrap();
    let (_, v) = i.ask("GET", "/workshop", Value::Null).await;
    assert_eq!(
        (&v["exists"], &v["packages"][0]["spec"]),
        (&json!(true), &json!("ffmpeg=8")),
        "{v}"
    );

    // Asked once, done by the worker; a second request waits for the first to finish.
    let remove = json!({ "action": "uninstall", "source": "system", "name": "ffmpeg" });
    let (s, v) = i.ask("POST", "/workshop/work", remove.clone()).await;
    assert_eq!(
        (s, &v["working"]),
        (StatusCode::ACCEPTED, &json!("uninstall")),
        "{v}"
    );
    let (s, _) = i
        .ask("POST", "/workshop/work", json!({ "action": "reset" }))
        .await;
    assert_eq!(s, StatusCode::CONFLICT);
    assert_eq!(
        i.jobs().await,
        [json!({ "user_id": i.scope.user_id, "work": remove })]
    );

    // What is not an action is refused.
    let (s, _) = i
        .ask("POST", "/workshop/work", json!({ "action": "format" }))
        .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);

    // Turned off, what is there is still shown, and can only be emptied.
    sqlx::query("UPDATE workshops SET work = NULL, work_since = NULL")
        .execute(i.db.system())
        .await
        .unwrap();
    let features = json!({ "internet": false, "browser": false, "app_builds": false, "workshop": false });
    i.ask("PUT", "/admin/sandbox", features).await;
    let (_, v) = i.ask("GET", "/workshop", Value::Null).await;
    assert_eq!(
        (&v["available"], v["packages"].as_array().unwrap().len()),
        (&json!(false), 1)
    );
    let (s, _) = i
        .ask("POST", "/workshop/work", json!({ "action": "snapshot" }))
        .await;
    assert_eq!(s, StatusCode::CONFLICT);
    let (s, v) = i
        .ask("POST", "/workshop/work", json!({ "action": "reset" }))
        .await;
    assert_eq!((s, &v["working"]), (StatusCode::ACCEPTED, &json!("reset")), "{v}");

    // Deleting the workshop leaves its home to the worker to delete.
    sqlx::query("DELETE FROM users WHERE id = $1")
        .bind(i.scope.user_id)
        .execute(i.db.system())
        .await
        .unwrap();
    let left: Vec<Uuid> = sqlx::query_scalar("SELECT workshop_id FROM workshop_removals")
        .fetch_all(i.db.system())
        .await
        .unwrap();
    assert_eq!(left, [w.id]);
}

#[tokio::test]
async fn nobody_sees_the_workshop_of_someone_else() {
    let i = instance().await;
    let mut tx = i.db.scoped(i.scope).await.unwrap();
    workshops::ensure(&mut tx, i.scope).await.unwrap();
    tx.commit().await.unwrap();
    for other in [
        Scope {
            user_id: Uuid::now_v7(),
            ..i.scope
        },
        Scope {
            tenant_id: Uuid::now_v7(),
            ..i.scope
        },
    ] {
        let mut tx = i.db.scoped(other).await.unwrap();
        assert!(workshops::get(&mut tx).await.unwrap().is_none());
    }
}
