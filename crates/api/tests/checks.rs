//! The checks people write (ADR-0212) through the API: written, tried, turned off and removed; and none where they are
//! turned off.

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
const CHECKS: &str = "/api/v1/checks";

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
        let storage = std::env::temp_dir().join(format!("bragnan-checks-{}", uuid::Uuid::now_v7()));
        let cfg = Config::from_lookup(move |k| match k {
            "BRAGNAN_MODE" => Some("test".into()),
            "BRAGNAN_PUBLIC_URL" => Some("http://localhost:3000".into()),
            "DATABASE_URL" => Some("postgres://unused".into()),
            "BRAGNAN_STORAGE_DIR" => Some(storage.to_string_lossy().into_owned()),
            "BRAGNAN_FEATURE_OWN_CHECKS" => Some(switch.into()),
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

    async fn get(&self, uri: &str) -> Value {
        let (s, body) = self.call("GET", uri, Value::Null).await;
        assert_eq!(s, StatusCode::OK, "{uri} {body}");
        body
    }
}

const OURS: &str = "function before(action) { if (!action.args.to.endsWith('@example.org')) return refuse(action.args.to); }";

#[tokio::test]
async fn a_check_is_written_tried_and_taken_away() {
    let ada = Ada::new("on").await;
    let trial = json!({ "code": OURS, "tool": "mail_send", "args": { "to": "eve@example.com" } });
    let (s, tried) = ada.call("POST", &format!("{CHECKS}/try"), trial).await;
    assert_eq!(s, StatusCode::OK, "{tried}");
    assert_eq!(tried["verdict"], "refuse");
    assert_eq!(tried["why"], "eve@example.com");
    assert!(tried["result"].is_null() && tried["has_after"] == false);
    let list = ada.get(CHECKS).await;
    assert!(
        list["on"] == true && list["checks"] == json!([]),
        "a try keeps nothing"
    );

    let new = json!({ "name": "Ours", "code": OURS, "tools": ["mail_send"] });
    let (s, made) = ada.call("POST", CHECKS, new.clone()).await;
    assert_eq!(s, StatusCode::CREATED, "{made}");
    assert!(made["has_before"] == true && made["enabled"] == true && made["instance"] == false);
    let one = format!("{CHECKS}/{}", made["id"].as_str().unwrap());
    let (s, now) = ada
        .call("PUT", &format!("{one}/enabled"), json!({ "enabled": false }))
        .await;
    assert!(s == StatusCode::OK && now["enabled"] == false, "{now}");
    let after = json!({ "name": "Ours", "code": "function after() { return ''; }", "enabled": true });
    let (s, now) = ada.call("PUT", &one, after).await;
    assert!(
        s == StatusCode::OK && now["has_after"] == true && now["has_before"] == false,
        "{now}"
    );
    assert_eq!(
        ada.call("DELETE", &one, Value::Null).await.0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        ada.call("DELETE", &one, Value::Null).await.0,
        StatusCode::NOT_FOUND
    );

    let shared = json!({ "name": "Ours", "code": OURS, "instance": true });
    let (s, made) = ada.call("POST", CHECKS, shared).await;
    assert!(s == StatusCode::CREATED && made["instance"] == true, "{made}");
}

#[tokio::test]
async fn a_program_that_cannot_run_says_why() {
    let ada = Ada::new("on").await;
    for (code, why) in [
        ("function before( {", "does_not_start"),
        ("const a = 1;", "no_function"),
    ] {
        let (s, e) = ada
            .call("POST", CHECKS, json!({ "name": "A", "code": code }))
            .await;
        assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{e}");
        assert!(e.to_string().contains(why), "{e}");
    }
    let trial = json!({ "code": "function before( {", "tool": "mail_send" });
    let (s, tried) = ada.call("POST", &format!("{CHECKS}/try"), trial).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(tried["problem"]["kind"], "error", "{tried}");
}

#[tokio::test]
async fn nothing_runs_where_they_are_turned_off() {
    let ada = Ada::new("off").await;
    assert_eq!(ada.get(CHECKS).await["on"], false);
    let new = json!({ "name": "Ours", "code": OURS });
    assert_eq!(ada.call("POST", CHECKS, new).await.0, StatusCode::CONFLICT);
    let trial = json!({ "code": OURS, "tool": "mail_send" });
    let (s, _) = ada.call("POST", &format!("{CHECKS}/try"), trial).await;
    assert_eq!(s, StatusCode::CONFLICT);
}
