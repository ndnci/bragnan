//! What protects the sign-in (ADR-0278), through the API: wrong passwords, the check against robots with Bragnan's own
//! calculation and with an outside service played by a stand-in, and what an administrator sees and does.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{
    net::SocketAddr,
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    },
};

use axum::{Json, Router, body::Body, extract::ConnectInfo, routing::post};
use bragnan_api::{AppState, router};
use bragnan_core::config::Config;
use bragnan_db::{Db, testing::fresh_db};
use bragnan_identity::bootstrap::{self, BootstrapState};
use http::{Request, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tower::ServiceExt;

const EMAIL: &str = "ada@example.test";
const PASSWORD: &str = "correct horse battery staple";
const HOME: &str = "192.0.2.10";
const STRANGER: &str = "203.0.113.7";

struct Instance {
    app: Router,
    /// The cookies of the browser that made the instance.
    browser: String,
    csrf: String,
}

struct Answer {
    status: StatusCode,
    headers: http::HeaderMap,
    body: Value,
}

impl Answer {
    /// `field: code` of the first one.
    fn said(&self) -> (&str, &str) {
        let f = &self.body["fields"][0];
        (
            f["field"].as_str().unwrap_or(""),
            f["code"].as_str().unwrap_or(""),
        )
    }

    /// Every cookie that was set, as a browser sends them back.
    fn cookies(&self) -> String {
        let set = self.headers.get_all(header::SET_COOKIE).iter();
        set.filter_map(|v| v.to_str().ok()?.split(';').next())
            .collect::<Vec<_>>()
            .join("; ")
    }
}

impl Instance {
    async fn ask(&self, from: &str, method: &str, uri: &str, cookies: &str, body: Value) -> Answer {
        let mut req = Request::builder()
            .method(method)
            .uri(format!("/api/v1{uri}"))
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::COOKIE, cookies)
            .header("x-csrf-token", &self.csrf)
            .body(if body.is_null() {
                Body::empty()
            } else {
                Body::from(body.to_string())
            })
            .unwrap();
        req.extensions_mut()
            .insert(ConnectInfo(SocketAddr::new(from.parse().unwrap(), 40000)));
        let res = self.app.clone().oneshot(req).await.unwrap();
        let (status, headers) = (res.status(), res.headers().clone());
        let bytes = res.into_body().collect().await.unwrap().to_bytes();
        Answer {
            status,
            headers,
            body: serde_json::from_slice(&bytes).unwrap_or_default(),
        }
    }

    async fn sign_in(&self, from: &str, cookies: &str, password: &str, check: Option<String>) -> Answer {
        let body = json!({ "email": EMAIL, "password": password, "check": check });
        self.ask(from, "POST", "/auth/login", cookies, body).await
    }

    async fn admin(&self, method: &str, uri: &str, body: Value) -> Answer {
        self.ask(HOME, method, uri, &self.browser, body).await
    }

    async fn check(&self, from: &str) -> Value {
        self.ask(from, "GET", "/auth/robot-check", "", Value::Null)
            .await
            .body
    }
}

async fn instance(extra: &[(&str, &str)]) -> (Instance, Db) {
    let db = fresh_db().await;
    let storage = std::env::temp_dir().join(format!("bragnan-signin-{}", uuid::Uuid::now_v7()));
    let extra: Vec<(String, String)> = extra.iter().map(|(k, v)| ((*k).into(), (*v).into())).collect();
    let vars = move |k: &str| match k {
        "BRAGNAN_MODE" => Some("test".to_owned()),
        "BRAGNAN_PUBLIC_URL" => Some("http://localhost:3000".into()),
        "DATABASE_URL" => Some("postgres://unused".into()),
        "BRAGNAN_STORAGE_DIR" => Some(storage.to_string_lossy().into_owned()),
        "BRAGNAN_SIGN_IN_TRIES" => Some("4".into()),
        _ => extra.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone()),
    };
    let cfg = Config::from_lookup(&vars).expect("config");
    let envelope = bragnan_vault::Envelope::new(Arc::new(bragnan_vault::Keyring::from_key(1, [8u8; 32])));
    let state = AppState {
        environment: bragnan_settings::Environment::new(vars),
        ..AppState::new(cfg, db.clone(), envelope)
    };
    let app = router(state);
    let BootstrapState::Issued { token, .. } = bootstrap::ensure_token(&db, time::Duration::minutes(5))
        .await
        .unwrap()
    else {
        panic!("a token is expected");
    };
    let mut i = Instance {
        app,
        browser: String::new(),
        csrf: String::new(),
    };
    let made = i
        .ask(
            HOME,
            "POST",
            "/setup/bootstrap",
            "",
            json!({ "token": token.expose(), "email": EMAIL, "password": PASSWORD, "display_name": "Ada",
                    "locale": "en", "timezone": "UTC" }),
        )
        .await;
    assert_eq!(made.status, StatusCode::CREATED, "{}", made.body);
    i.browser = made.cookies();
    let csrf = i
        .browser
        .split("; ")
        .find_map(|c| c.strip_prefix("bragnan_csrf="));
    i.csrf = csrf.unwrap().to_owned();
    (i, db)
}

/// What the browser works out.
fn solve(puzzle: &str) -> String {
    let bits: usize = puzzle.split('.').nth(1).unwrap().parse().unwrap();
    (0u64..)
        .map(|n| format!("{puzzle}.{n}"))
        .find(|a| {
            let h = Sha256::digest(a.as_bytes());
            let first = u32::from_be_bytes([h[0], h[1], h[2], h[3]]);
            first.leading_zeros() as usize >= bits
        })
        .unwrap()
}

#[tokio::test]
async fn too_many_wrong_passwords_wait_and_a_known_browser_does_not() {
    let (i, _db) = instance(&[]).await;
    // This browser signs in once: it is known from then on.
    let known = i.sign_in(HOME, "", PASSWORD, None).await;
    assert_eq!(known.status, StatusCode::OK, "{}", known.body);
    let known = known.cookies();
    assert!(known.contains("bragnan_known_"), "{known}");
    assert!(!known.contains("ada"), "the cookie names nobody");

    for _ in 0..4 {
        assert_eq!(
            i.sign_in(STRANGER, "", "wrong", None).await.status,
            StatusCode::UNAUTHORIZED
        );
    }
    let held = i.sign_in(STRANGER, "", PASSWORD, None).await;
    assert_eq!(held.status, StatusCode::TOO_MANY_REQUESTS);
    let secs = held.body["retry_after"].as_u64().unwrap();
    assert!((290..=301).contains(&secs), "{secs}");
    assert_eq!(held.headers[header::RETRY_AFTER], secs.to_string());

    // The account waits from any other address too, but not in the browser that is known to it.
    assert_eq!(
        i.sign_in("198.51.100.1", "", PASSWORD, None).await.status,
        StatusCode::TOO_MANY_REQUESTS
    );
    assert_eq!(
        i.sign_in(STRANGER, &known, PASSWORD, None).await.status,
        StatusCode::OK
    );
    // A cookie somebody wrote is worth nothing.
    let forged = known
        .split("; ")
        .map(|c| c.split_once('=').unwrap().0)
        .find(|n| n.starts_with("bragnan_known_"));
    let forged = format!("{}=AAAA", forged.unwrap());
    assert_eq!(
        i.sign_in(STRANGER, &forged, PASSWORD, None).await.status,
        StatusCode::TOO_MANY_REQUESTS
    );

    // An administrator sees both, and lets the account in.
    let now = i.admin("GET", "/admin/sign-in-protection", Value::Null).await;
    assert_eq!(now.status, StatusCode::OK, "{}", now.body);
    assert_eq!(
        (now.body["tries"].as_u64(), now.body["minutes"].as_u64()),
        (Some(4), Some(5))
    );
    assert_eq!(
        (now.body["refused"].as_u64(), now.body["refused_from"].as_u64()),
        (Some(4), Some(1))
    );
    assert_eq!(
        (now.body["people"].as_u64(), now.body["with_second_step"].as_u64()),
        (Some(1), Some(0))
    );
    let held = now.body["held"].as_array().unwrap();
    assert_eq!(held.len(), 2, "{held:?}");
    let account = held.iter().find(|h| h["kind"] == "account").unwrap();
    assert_eq!(account["name"], EMAIL);
    let uri = format!(
        "/admin/sign-in-protection/held/{}",
        account["id"].as_str().unwrap()
    );
    assert_eq!(
        i.admin("DELETE", &uri, Value::Null).await.status,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        i.admin("DELETE", &uri, Value::Null).await.status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        i.sign_in("198.51.100.1", "", PASSWORD, None).await.status,
        StatusCode::OK
    );
    // Nobody else reads it.
    let stranger = i
        .ask(STRANGER, "GET", "/admin/sign-in-protection", "", Value::Null)
        .await;
    assert_eq!(stranger.status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn the_calculation_is_asked_for_after_a_few_failures() {
    let (i, _db) = instance(&[("BRAGNAN_ROBOT_CHECK", "own")]).await;
    let first = i.check(STRANGER).await;
    assert_eq!(
        (first["service"].as_str(), first["needed"].as_bool()),
        (Some("own"), Some(false))
    );
    for _ in 0..2 {
        assert_eq!(
            i.sign_in(STRANGER, "", "wrong", None).await.status,
            StatusCode::UNAUTHORIZED
        );
    }
    let asked = i.check(STRANGER).await;
    assert_eq!(asked["needed"], true);
    // Without it, the password is not even looked at, and no try is lost.
    for _ in 0..5 {
        let refused = i.sign_in(STRANGER, "", PASSWORD, None).await;
        assert_eq!(refused.status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(refused.said(), ("check", "required"));
    }
    let answer = solve(asked["puzzle"].as_str().unwrap());
    assert_eq!(
        i.sign_in(STRANGER, "", "wrong", Some(answer.clone()))
            .await
            .status,
        StatusCode::UNAUTHORIZED
    );
    // It works once.
    assert_eq!(
        i.sign_in(STRANGER, "", PASSWORD, Some(answer)).await.said(),
        ("check", "refused")
    );
    // From another address too, for this account: the page learns it when it signs in.
    assert_eq!(i.check("198.51.100.1").await["needed"], false);
    assert_eq!(
        i.sign_in("198.51.100.1", "", PASSWORD, None).await.said(),
        ("check", "required")
    );
}

/// Plays the service: it knows one secret and one answer; `down` makes it answer nothing useful.
async fn service(down: Arc<AtomicU32>) -> String {
    let app = Router::new().route(
        "/verify",
        post(
            move |axum::Form(f): axum::Form<std::collections::HashMap<String, String>>| {
                let down = down.clone();
                async move {
                    assert!(
                        !f.contains_key("remoteip"),
                        "the address of the visitor stays here"
                    );
                    if down.load(Ordering::SeqCst) == 1 {
                        return (StatusCode::BAD_GATEWAY, Json(json!("busy")));
                    }
                    let said = if f["secret"] != "the-secret" {
                        json!({ "success": false, "error-codes": ["invalid-input-secret"] })
                    } else {
                        json!({ "success": f["response"] == "a-person", "error-codes": [] })
                    };
                    (StatusCode::OK, Json(said))
                }
            },
        ),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/verify", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await });
    url
}

#[tokio::test]
async fn an_outside_service_is_asked_and_replaced_while_it_is_away() {
    let down = Arc::new(AtomicU32::new(0));
    let url = service(down.clone()).await;
    let (i, _db) = instance(&[
        ("BRAGNAN_ROBOT_CHECK", "turnstile"),
        ("BRAGNAN_ROBOT_CHECK_WHEN", "always"),
        ("BRAGNAN_ROBOT_CHECK_SITE_KEY", "0xKEY"),
        ("BRAGNAN_ROBOT_CHECK_SECRET", "the-secret"),
        ("BRAGNAN_ROBOT_CHECK_VERIFY_URL", &url),
    ])
    .await;
    let shown = i.check(HOME).await;
    assert_eq!(
        (shown["service"].as_str(), shown["site_key"].as_str()),
        (Some("turnstile"), Some("0xKEY"))
    );
    assert_eq!(
        (shown["needed"].as_bool(), shown["puzzle"].as_str()),
        (Some(true), None)
    );
    assert_eq!(
        i.sign_in(HOME, "", PASSWORD, Some("a-robot".into())).await.said(),
        ("check", "refused")
    );
    assert_eq!(
        i.sign_in(HOME, "", PASSWORD, Some("a-person".into()))
            .await
            .status,
        StatusCode::OK
    );

    // The service goes away: the page is asked for Bragnan's own instead, and nobody is kept out.
    down.store(1, Ordering::SeqCst);
    assert_eq!(
        i.sign_in(HOME, "", PASSWORD, Some("a-person".into()))
            .await
            .said(),
        ("check", "required")
    );
    let shown = i.check(HOME).await;
    assert_eq!(
        (shown["service"].as_str(), shown["needed"].as_bool()),
        (Some("own"), Some(true))
    );
    let answer = solve(shown["puzzle"].as_str().unwrap());
    assert_eq!(
        i.sign_in(HOME, "", PASSWORD, Some(answer)).await.status,
        StatusCode::OK
    );
    let now = i.admin("GET", "/admin/sign-in-protection", Value::Null).await;
    assert_eq!(
        (now.body["check"].as_str(), now.body["trouble"].as_str()),
        (Some("turnstile"), Some("silent"))
    );
    let health = i.admin("GET", "/health", Value::Null).await;
    let checks = health.body["checks"].as_array().unwrap();
    let mine = checks.iter().find(|c| c["id"] == "robot_check").unwrap();
    assert_eq!(
        (mine["status"].as_str(), mine["facts"]["trouble"].as_str()),
        (Some("warning"), Some("silent"))
    );
}

#[tokio::test]
async fn a_check_is_tried_before_it_is_on() {
    let down = Arc::new(AtomicU32::new(0));
    let url = service(down).await;
    // Only the address of the service comes from the environment here, as tests do.
    let (i, _db) = instance(&[("BRAGNAN_ROBOT_CHECK_VERIFY_URL", &url)]).await;
    let body = |answer: &str, secret: &str| {
        json!({ "answer": answer, "values": {
            "service": "turnstile", "when": "always", "site_key": "0xKEY", "secret": secret } })
    };
    let uri = "/admin/sign-in-protection/try";
    assert_eq!(
        i.admin("POST", uri, body("a-robot", "the-secret")).await.said(),
        ("check", "refused")
    );
    assert_eq!(
        i.admin("POST", uri, body("a-person", "another")).await.said(),
        ("secret", "refused")
    );
    let own = json!({ "answer": "x", "values": { "service": "off" } });
    assert_eq!(
        i.admin("POST", uri, own).await.status,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    let passed = i.admin("POST", uri, body("a-person", "the-secret")).await;
    assert_eq!(passed.status, StatusCode::NO_CONTENT, "{}", passed.body);
    // Nothing was turned on.
    assert_eq!(i.check(HOME).await, json!({ "needed": false }));
}
