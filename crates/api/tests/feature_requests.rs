//! Requests for a feature that is off (ADR-0091) through the API: who sees and answers them. What the
//! assistant does is covered by crates/agent/tests/feature_requests.rs.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use axum::{Router, body::Body};
use bragnan_api::{AppState, live::Live};
use bragnan_db::{Db, Scope, sqlx, testing::fresh_db};
use bragnan_identity::bootstrap::{self, BootstrapState};
use bragnan_sandbox::images::ImageState;
use bragnan_sandbox::testing::stand_in;
use bragnan_settings::Environment;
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
    let storage = std::env::temp_dir().join(format!("bragnan-workshop-{}", Uuid::now_v7()));
    // What it is set with, for what changes a setting too: never the variables of the computer it runs on.
    let environment = Environment::new(move |k| match k {
        "BRAGNAN_MODE" => Some("test".into()),
        "BRAGNAN_PUBLIC_URL" => Some("http://localhost:3000".into()),
        "DATABASE_URL" => Some("postgres://unused".into()),
        "BRAGNAN_STORAGE_DIR" => Some(storage.to_string_lossy().into_owned()),
        "BRAGNAN_SANDBOX_URL" => Some(sandbox.clone()),
        "BRAGNAN_SANDBOX_TOKEN" => Some(bragnan_sandbox::testing::TOKEN.to_owned()),
        _ => None,
    });
    let envelope = bragnan_vault::Envelope::new(Arc::new(bragnan_vault::Keyring::from_key(1, [8u8; 32])));
    let cfg = environment.load(db.system(), &envelope).await.expect("config");
    // As the server runs: what a changed setting takes the place of.
    let app = Live::new(AppState {
        environment,
        ..AppState::new(cfg, db.clone(), envelope)
    })
    .service();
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
async fn requests_are_sent_seen_and_answered() {
    let sandbox = stand_in(ImageState::Ready).await;
    let i = instance(&sandbox.url).await;
    let list = async || i.ask("GET", "/feature-requests", Value::Null).await;
    assert_eq!(list().await, (StatusCode::OK, json!([])));

    // Sent once, with its note.
    let ask = json!({ "feature": "workshop", "note": "To convert videos" });
    let (s, v) = i.ask("POST", "/feature-requests", ask.clone()).await;
    assert_eq!(s, StatusCode::CREATED);
    assert_eq!(
        (&v[0]["feature"], &v[0]["note"], &v[0]["user_name"]),
        (&json!("workshop"), &json!("To convert videos"), &json!("Ada"))
    );
    let (_, v) = i.ask("POST", "/feature-requests", ask.clone()).await;
    assert_eq!(v.as_array().unwrap().len(), 1);
    let long = json!({ "feature": "browser", "note": "x".repeat(501) });
    let (s, _) = i.ask("POST", "/feature-requests", long).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    let unknown = json!({ "feature": "root", "note": "" });
    let (s, _) = i.ask("POST", "/feature-requests", unknown).await;
    assert!(s.is_client_error());

    // Declined: gone, and still off.
    let answer = |accept: bool| json!({ "accept": accept });
    let (s, v) = i
        .ask("POST", "/admin/sandbox/requests/workshop", answer(false))
        .await;
    assert_eq!((s, &v["features"]["workshop"]), (StatusCode::OK, &json!(false)));
    assert_eq!(list().await.1, json!([]));
    assert!(sandbox.wanted().is_empty());

    // Accepted: on, its image wanted, the request closed; asking for what is on is refused.
    i.ask("POST", "/feature-requests", ask.clone()).await;
    let (s, v) = i
        .ask("POST", "/admin/sandbox/requests/workshop", answer(true))
        .await;
    assert_eq!((s, &v["features"]["workshop"]), (StatusCode::OK, &json!(true)));
    assert_eq!(sandbox.wanted(), ["workshop"]);
    assert_eq!(list().await.1, json!([]));
    let (s, _) = i.ask("POST", "/feature-requests", ask).await;
    assert_eq!(s, StatusCode::CONFLICT);

    // What a screen sets up: the search has to work first, a kit is there when the administrator says so.
    for f in ["search", "kit"] {
        let ask = json!({ "feature": f, "note": "" });
        let (s, _) = i.ask("POST", "/feature-requests", ask).await;
        assert_eq!(s, StatusCode::CREATED);
    }
    let (s, _) = i
        .ask("POST", "/admin/sandbox/requests/search", answer(true))
        .await;
    assert_eq!(s, StatusCode::CONFLICT);
    let (s, _) = i.ask("POST", "/admin/sandbox/requests/kit", answer(true)).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(list().await.1.as_array().unwrap().len(), 1);

    // The sandbox itself is installed in Administration, Server: here it is there already.
    let (s, _) = i.ask("POST", "/admin/sandbox/requests/code", answer(true)).await;
    assert_eq!(s, StatusCode::OK);
}

#[tokio::test]
async fn only_an_administrator_answers() {
    let sandbox = stand_in(ImageState::Ready).await;
    let i = instance(&sandbox.url).await;
    bragnan_db::testing::give_role(&i.db, i.scope.user_id, "member").await;
    let ask = json!({ "feature": "internet", "note": "" });
    let (s, _) = i.ask("POST", "/feature-requests", ask).await;
    assert_eq!(s, StatusCode::CREATED);
    for accept in [true, false] {
        let (s, _) = i
            .ask(
                "POST",
                "/admin/sandbox/requests/internet",
                json!({ "accept": accept }),
            )
            .await;
        assert_eq!(s, StatusCode::FORBIDDEN);
    }
    let on: i64 =
        sqlx::query_scalar("SELECT count(*) FROM audit_log WHERE action = 'admin.sandbox.features'")
            .fetch_one(i.db.system())
            .await
            .unwrap();
    assert_eq!(on, 0);
}

/// Which browser the assistant has (ADR-0153): the list with the one recommended, chosen as a setting, brought at once.
#[tokio::test]
async fn an_administrator_chooses_the_browser() {
    let sandbox = stand_in(ImageState::Ready).await;
    let i = instance(&sandbox.url).await;
    let which = async |mark: &str| {
        let (s, v) = i.ask("GET", "/admin/sandbox", Value::Null).await;
        assert_eq!(s, StatusCode::OK);
        let all = v["controller"]["browsers"].as_array().unwrap().clone();
        assert_eq!(all.len(), 5);
        let marked = all.iter().filter(|b| b[mark] == true);
        marked
            .map(|b| b["id"].as_str().unwrap().to_owned())
            .collect::<Vec<_>>()
    };
    assert_eq!(which("recommended").await, ["full"]);
    assert_eq!(which("used").await, ["full"]);

    let choose = async |engine: Value| {
        let body = json!({ "values": { "engine": engine } });
        i.ask("PUT", "/admin/settings/browser_engine", body).await.0
    };
    assert_eq!(choose(json!("netscape")).await, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(choose(json!("light")).await, StatusCode::OK);
    // Without a restart.
    assert_eq!(which("used").await, ["light"]);
    let jobs: i64 = sqlx::query_scalar("SELECT count(*) FROM jobs WHERE kind = 'sandbox.build_image'")
        .fetch_one(i.db.system())
        .await
        .unwrap();
    assert_eq!(jobs, 1);

    // Off, there is nothing to try.
    let (s, _) = i.ask("POST", "/admin/sandbox/browser/try", Value::Null).await;
    assert_eq!(s, StatusCode::CONFLICT);
}
