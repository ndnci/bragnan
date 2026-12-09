//! Email accounts (C-001) through the API, against the GreenMail container of the development
//! stack (`make up`): both servers are checked before an account is saved, the password never
//! comes back, a wrong password names the server, the administrator's allowance is required for
//! a server on the local network, and commands need listed senders and a trusted server.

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
use uuid::Uuid;

const PASSWORD: &str = "correct horse battery staple";

type Who = (String, String);

fn port(var: &str, default: u16) -> u16 {
    std::env::var(var)
        .ok()
        .and_then(|p| p.parse().ok())
        .unwrap_or(default)
}

fn ports() -> (u16, u16) {
    (
        port("BRAGNAN_TEST_IMAP_PORT", 53143),
        port("BRAGNAN_TEST_SMTP_PORT", 53025),
    )
}

async fn mailbox(name: &str) -> (String, String) {
    let address = format!("{name}-{}@example.test", Uuid::now_v7().simple());
    let password = format!("pw-{}", Uuid::now_v7().simple());
    let api = port("BRAGNAN_TEST_MAIL_API_PORT", 53080);
    let res = reqwest::Client::new()
        .post(format!("http://127.0.0.1:{api}/api/user"))
        .json(&json!({ "email": address, "login": address, "password": password }))
        .send()
        .await
        .unwrap_or_else(|e| panic!("the test mail server is not running (make up): {e}"));
    assert!(res.status().is_success(), "{}", res.status());
    (address, password)
}

async fn call(app: &Router, req: Request<Body>) -> (StatusCode, HeaderMap, Vec<u8>) {
    let res = app.clone().oneshot(req).await.expect("response");
    let status = res.status();
    let headers = res.headers().clone();
    let bytes = res.into_body().collect().await.expect("body").to_bytes();
    (status, headers, bytes.to_vec())
}

fn cookies(headers: &HeaderMap) -> Who {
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

fn req(method: &str, uri: &str, who: &Who, body: Value) -> Request<Body> {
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

async fn instance(private: String) -> (Router, Who) {
    let db = fresh_db().await;
    let cfg = Config::from_lookup(move |k| match k {
        "BRAGNAN_MODE" => Some("test".into()),
        "BRAGNAN_PUBLIC_URL" => Some("http://localhost:3000".into()),
        "DATABASE_URL" => Some("postgres://unused".into()),
        "BRAGNAN_MAIL_PRIVATE_HOSTS" => Some(private.clone()),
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
        Request::post("/api/v1/setup/bootstrap")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                json!({ "token": token.expose(), "email": "ada@example.test", "password": PASSWORD,
                        "display_name": "Ada", "agent_name": "Nova", "locale": "en", "timezone": "UTC" })
                .to_string(),
            ))
            .unwrap(),
    )
    .await;
    (app, cookies(&h))
}

fn account(address: &str, password: &str) -> Value {
    let (i, s) = ports();
    json!({
        "address": address, "display_name": "Ada",
        "imap_host": "127.0.0.1", "imap_port": i, "imap_security": "none",
        "smtp_host": "127.0.0.1", "smtp_port": s, "smtp_security": "none",
        "username": address, "password": password,
    })
}

fn field(body: &[u8]) -> (String, String) {
    let v: Value = serde_json::from_slice(body).unwrap();
    let f = &v["fields"][0];
    (
        f["field"].as_str().unwrap_or_default().to_owned(),
        f["code"].as_str().unwrap_or_default().to_owned(),
    )
}

#[tokio::test]
async fn accounts_are_checked_before_they_are_saved() {
    let (i, s) = ports();
    let (address, password) = mailbox("ada").await;

    // Without the administrator's allowance a server on the local network is refused.
    let (app, who) = instance(String::new()).await;
    let (st, _, body) = call(
        &app,
        req(
            "POST",
            "/api/v1/mail/accounts",
            &who,
            account(&address, &password),
        ),
    )
    .await;
    assert_eq!(
        st,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{}",
        String::from_utf8_lossy(&body)
    );
    assert_eq!(field(&body), ("imap".into(), "tls_required".into()));

    let (app, who) = instance(format!("127.0.0.1:{i},127.0.0.1:{s}")).await;
    // A wrong password names the server that refused it; nothing is saved.
    let (st, _, body) = call(
        &app,
        req(
            "POST",
            "/api/v1/mail/accounts",
            &who,
            account(&address, "not-the-password"),
        ),
    )
    .await;
    assert_eq!(
        st,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{}",
        String::from_utf8_lossy(&body)
    );
    assert_eq!(field(&body), ("imap".into(), "auth_failed".into()));
    let (_, _, body) = call(&app, req("GET", "/api/v1/mail/accounts", &who, Value::Null)).await;
    assert_eq!(serde_json::from_slice::<Value>(&body).unwrap(), json!([]));

    let (st, _, body) = call(
        &app,
        req(
            "POST",
            "/api/v1/mail/accounts",
            &who,
            account(&address, &password),
        ),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED, "{}", String::from_utf8_lossy(&body));
    assert!(
        !String::from_utf8_lossy(&body).contains(&password),
        "the password never comes back"
    );
    let created: Value = serde_json::from_slice(&body).unwrap();
    let id = created["id"].as_str().unwrap().to_owned();
    assert_eq!(created["status"], "ok");
    assert_eq!(created["address"], address.as_str());

    // Commands need listed senders and a trusted server.
    let uri = format!("/api/v1/mail/accounts/{id}");
    let (st, _, body) = call(
        &app,
        req("PATCH", &uri, &who, json!({ "commands_enabled": true })),
    )
    .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(field(&body), ("command_senders".into(), "required".into()));
    let (st, _, body) = call(
        &app,
        req(
            "PATCH",
            &uri,
            &who,
            json!({ "commands_enabled": true, "command_senders": ["Me@Example.org"], "authserv_id": "mx.example.test" }),
        ),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    let v: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(v["command_senders"], json!(["me@example.org"]));
    assert_eq!(v["commands_enabled"], true);

    // A new password is checked before it replaces the old one.
    let (st, _, body) = call(
        &app,
        req("PATCH", &uri, &who, json!({ "password": "wrong-again" })),
    )
    .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(field(&body), ("imap".into(), "auth_failed".into()));
    let (st, _, body) = call(&app, req("POST", &format!("{uri}/test"), &who, Value::Null)).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(serde_json::from_slice::<Value>(&body).unwrap()["status"], "ok");

    let (st, _, body) = call(&app, req("GET", &format!("{uri}/commands"), &who, Value::Null)).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(serde_json::from_slice::<Value>(&body).unwrap(), json!([]));

    // The agent has the email tools.
    let (_, _, body) = call(&app, req("GET", "/api/v1/tools", &who, Value::Null)).await;
    let tools = String::from_utf8_lossy(&body);
    for t in ["mail_search", "mail_read", "mail_draft", "mail_send"] {
        assert!(tools.contains(t), "{t} missing");
    }

    let (st, _, _) = call(&app, req("DELETE", &uri, &who, Value::Null)).await;
    assert_eq!(st, StatusCode::NO_CONTENT);
    let (st, _, _) = call(&app, req("POST", &format!("{uri}/test"), &who, Value::Null)).await;
    assert_eq!(st, StatusCode::NOT_FOUND);
}
