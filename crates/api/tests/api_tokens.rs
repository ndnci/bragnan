//! API tokens (C-004): read and full access, places tokens never reach, revocation, expiry bounds.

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

async fn call(app: &Router, req: Request<Body>) -> (StatusCode, HeaderMap, Value) {
    let res = app.clone().oneshot(req).await.expect("response");
    let status = res.status();
    let headers = res.headers().clone();
    let bytes = res.into_body().collect().await.expect("body").to_bytes();
    (
        status,
        headers,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

fn cookie(headers: &HeaderMap, name: &str) -> Option<String> {
    headers.get_all(header::SET_COOKIE).iter().find_map(|v| {
        let pair = v.to_str().ok()?.split(';').next()?;
        pair.strip_prefix(&format!("{name}="))
            .filter(|v| !v.is_empty())
            .map(str::to_owned)
    })
}

fn bearer(method: &str, uri: &str, token: &str, body: Value) -> Request<Body> {
    Request::builder()
        .method(method)
        .uri(uri)
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(if body.is_null() {
            Body::empty()
        } else {
            Body::from(body.to_string())
        })
        .unwrap()
}

#[tokio::test]
async fn api_tokens_read_full_forbidden_places_and_revocation() {
    let db = fresh_db().await;
    let storage = std::env::temp_dir().join(format!("bragnan-tokens-{}", uuid::Uuid::now_v7()));
    let cfg = Config::from_lookup(|k| match k {
        "BRAGNAN_MODE" => Some("test".into()),
        "BRAGNAN_PUBLIC_URL" => Some("http://localhost:3000".into()),
        "DATABASE_URL" => Some("postgres://unused".into()),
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
    let (session, csrf) = (
        cookie(&h, "bragnan_session").unwrap(),
        cookie(&h, "bragnan_csrf").unwrap(),
    );
    let web = |method: &str, uri: &str, body: Value| {
        Request::builder()
            .method(method)
            .uri(uri)
            .header(header::CONTENT_TYPE, "application/json")
            .header(
                header::COOKIE,
                format!("bragnan_session={session}; bragnan_csrf={csrf}"),
            )
            .header("x-csrf-token", &csrf)
            .body(if body.is_null() {
                Body::empty()
            } else {
                Body::from(body.to_string())
            })
            .unwrap()
    };
    let create = |name: &str, access: &str, days: i64, password: &str| {
        web(
            "POST",
            "/api/v1/me/tokens",
            json!({ "name": name, "access": access, "expires_in_days": days, "password": password }),
        )
    };

    // The password is needed, and the lifetime is bounded.
    let (s, _, _) = call(&app, create("Script", "read", 30, "nope")).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    let (s, _, body) = call(&app, create("Script", "read", 400, PASSWORD)).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{body}");

    let (s, h, read) = call(&app, create("Dashboard", "read", 30, PASSWORD)).await;
    assert_eq!(s, StatusCode::CREATED, "{read}");
    assert!(h[header::CACHE_CONTROL].to_str().unwrap().contains("no-store"));
    let read_token = read["token"].as_str().unwrap().to_owned();
    assert!(read_token.starts_with("bgk_"));
    assert_eq!(read["hint"].as_str().unwrap(), &read_token[4..10]);
    let (_, _, full) = call(&app, create("Automation", "full", 90, PASSWORD)).await;
    let full_token = full["token"].as_str().unwrap().to_owned();

    // Listing never shows the token itself.
    let (_, _, list) = call(&app, web("GET", "/api/v1/me/tokens", Value::Null)).await;
    assert_eq!(list.as_array().unwrap().len(), 2);
    assert!(!list.to_string().contains(&read_token));

    // A read token reads; it cannot change anything.
    let (s, _, me) = call(&app, bearer("GET", "/api/v1/me", &read_token, Value::Null)).await;
    assert_eq!(
        (s, me["user"]["email"].as_str()),
        (StatusCode::OK, Some("ada@example.test"))
    );
    let (s, _, _) = call(
        &app,
        bearer("POST", "/api/v1/tasks", &read_token, json!({ "title": "Nope" })),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    // A full token changes things, without a CSRF token (it is not a cookie).
    let (s, _, task) = call(
        &app,
        bearer(
            "POST",
            "/api/v1/tasks",
            &full_token,
            json!({ "title": "From a script" }),
        ),
    )
    .await;
    assert!(s.is_success(), "{s} {task}");

    // Neither reaches account security, the vault or administration — even the first
    // administrator's token.
    for (method, uri) in [
        ("GET", "/api/v1/me/tokens"),
        ("POST", "/api/v1/me/tokens"),
        ("GET", "/api/v1/me/passkeys"),
        ("GET", "/api/v1/me/two-factor"),
        ("GET", "/api/v1/vault/items"),
        ("GET", "/api/v1/admin/storage"),
        ("GET", "/api/v1/auth/sessions"),
    ] {
        let (s, _, _) = call(&app, bearer(method, uri, &full_token, json!({}))).await;
        assert_eq!(s, StatusCode::FORBIDDEN, "{method} {uri}");
    }

    // Revoked: refused at once. Unknown tokens too.
    let id = read["id"].as_str().unwrap();
    let (s, _, _) = call(
        &app,
        web("DELETE", &format!("/api/v1/me/tokens/{id}"), Value::Null),
    )
    .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (s, _, _) = call(&app, bearer("GET", "/api/v1/me", &read_token, Value::Null)).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    let (s, _, _) = call(
        &app,
        bearer("GET", "/api/v1/me", "bgk_not-a-real-token", Value::Null),
    )
    .await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    let (_, _, list) = call(&app, web("GET", "/api/v1/me/tokens", Value::Null)).await;
    assert_eq!(list.as_array().unwrap().len(), 1);
    // The full token still shows its last use.
    assert!(list[0]["last_used_at"].is_string());

    let (n,): (i64,) = bragnan_db::sqlx::query_as(
        "SELECT count(*) FROM audit_log WHERE action IN ('auth.api_token.created', 'auth.api_token.revoked')",
    )
    .fetch_one(db.system())
    .await
    .unwrap();
    assert_eq!(n, 3);
}
