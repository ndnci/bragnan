//! Goals (ADR-0193) through the API: given, held, given more turns, given up and forgotten; and refused where the
//! instance turned them off. How they go on by themselves is in `crates/agent/tests/goals.rs`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use axum::{Router, body::Body};
use bragnan_api::{AppState, router};
use bragnan_core::config::Config;
use bragnan_db::testing::fresh_db;
use bragnan_identity::bootstrap::{self, BootstrapState};
use bragnan_vault::{Envelope, Keyring};
use http::{HeaderMap, Request, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;

const JSON: &str = "application/json";
const GOALS: &str = "/api/v1/goals";

struct Ada {
    app: Router,
    session: String,
    csrf: String,
}

async fn send(app: &Router, req: Request<Body>) -> (StatusCode, HeaderMap, Value) {
    let res = app.clone().oneshot(req).await.unwrap();
    let (status, headers) = (res.status(), res.headers().clone());
    let bytes = res.into_body().collect().await.unwrap().to_bytes();
    let body = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (status, headers, body)
}

impl Ada {
    async fn new(switch: &'static str) -> Self {
        let db = fresh_db().await;
        let storage = std::env::temp_dir().join(format!("bragnan-goals-{}", uuid::Uuid::now_v7()));
        let cfg = Config::from_lookup(move |k| match k {
            "BRAGNAN_MODE" => Some("test".into()),
            "BRAGNAN_PUBLIC_URL" => Some("http://localhost:3000".into()),
            "DATABASE_URL" => Some("postgres://unused".into()),
            "BRAGNAN_STORAGE_DIR" => Some(storage.to_string_lossy().into_owned()),
            "BRAGNAN_FEATURE_GOALS" => Some(switch.into()),
            _ => None,
        })
        .unwrap();
        let envelope = Envelope::new(Arc::new(Keyring::from_key(1, [7u8; 32])));
        let app = router(AppState::new(cfg, db.clone(), envelope));
        let BootstrapState::Issued { token, .. } = bootstrap::ensure_token(&db, time::Duration::minutes(5))
            .await
            .unwrap()
        else {
            panic!("token expected");
        };
        let setup = json!({ "token": token.expose(), "email": "ada@example.test",
                            "password": "correct horse battery staple", "display_name": "Ada", "locale": "en",
                            "timezone": "Europe/Paris" });
        let req = Request::post("/api/v1/setup/bootstrap")
            .header(header::CONTENT_TYPE, JSON)
            .body(Body::from(setup.to_string()))
            .unwrap();
        let (_, h, _) = send(&app, req).await;
        let cookie = |name: &str| {
            h.get_all(header::SET_COOKIE)
                .iter()
                .find_map(|v| {
                    let pair = v.to_str().ok()?.split(';').next()?;
                    pair.strip_prefix(&format!("{name}=")).map(str::to_owned)
                })
                .unwrap()
        };
        Self {
            session: cookie("bragnan_session"),
            csrf: cookie("bragnan_csrf"),
            app,
        }
    }

    async fn call(&self, method: &str, uri: &str, body: Value) -> (StatusCode, Value) {
        let req = Request::builder()
            .method(method)
            .uri(uri)
            .header(header::CONTENT_TYPE, JSON)
            .header(
                header::COOKIE,
                format!("bragnan_session={}; bragnan_csrf={}", self.session, self.csrf),
            )
            .header("x-csrf-token", &self.csrf)
            .body(Body::from(body.to_string()))
            .unwrap();
        let (status, _, body) = send(&self.app, req).await;
        (status, body)
    }
}

#[tokio::test]
async fn a_goal_is_given_held_given_more_and_given_up() {
    let ada = Ada::new("on").await;
    let new = json!({ "goal": "Compare the bikes", "done_when": "The table has ten.", "turns": 3 });
    let (s, made) = ada.call("POST", GOALS, new).await;
    assert_eq!(s, StatusCode::CREATED, "{made}");
    // Its first turn has begun already, in a conversation of its own.
    assert_eq!((&made["state"], &made["turns"]), (&json!("working"), &json!(1)));
    assert!(made["conversation_id"].is_string() && made["done"][0]["run_id"].is_string());

    let one = format!("{GOALS}/{}", made["id"].as_str().unwrap());
    let (s, held) = ada.call("PATCH", &one, json!({ "action": "pause" })).await;
    assert_eq!(
        (s, &held["state"], &held["reason"]),
        (StatusCode::OK, &json!("paused"), &json!("you"))
    );
    let (s, _) = ada.call("DELETE", &one, Value::Null).await;
    assert_eq!(s, StatusCode::CONFLICT);
    let (_, more) = ada.call("PATCH", &one, json!({ "turns": 8 })).await;
    assert_eq!(
        (&more["max_turns"], &more["state"]),
        (&json!(8), &json!("paused"))
    );
    let (s, bad) = ada.call("PATCH", &one, json!({ "turns": 51 })).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{bad}");
    // The turn under way has not ended: the one after it waits.
    let (_, again) = ada.call("PATCH", &one, json!({ "action": "resume" })).await;
    assert_eq!((&again["state"], &again["turns"]), (&json!("waiting"), &json!(1)));

    let (_, over) = ada.call("PATCH", &one, json!({ "action": "stop" })).await;
    assert_eq!(over["state"], "stopped");
    let (_, all) = ada.call("GET", GOALS, Value::Null).await;
    assert_eq!(
        (&all["on"], all["goals"].as_array().unwrap().len()),
        (&json!(true), 1)
    );
    let (s, _) = ada.call("DELETE", &one, Value::Null).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (s, _) = ada.call("PATCH", &one, json!({ "action": "resume" })).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn turned_off_none_is_given() {
    let ada = Ada::new("off").await;
    let (s, _) = ada
        .call("POST", GOALS, json!({ "goal": "Compare the bikes" }))
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, all) = ada.call("GET", GOALS, Value::Null).await;
    assert_eq!((s, &all["on"]), (StatusCode::OK, &json!(false)));
    let (s, why) = ada
        .call(
            "POST",
            "/api/v1/runs",
            json!({ "text": "Compare the bikes", "goal": true }),
        )
        .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{why}");
    assert_eq!(why["errors"][0]["code"], "feature_off", "{why}");
}
