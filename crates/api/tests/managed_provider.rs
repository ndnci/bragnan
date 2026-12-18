#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The model provider supplied by the host (ADR-0050), through the HTTP API.

use axum::{Router, body::Body};
use bragnan_api::{AppState, router};
use bragnan_core::config::Config;
use bragnan_db::testing::fresh_db;
use bragnan_identity::bootstrap::{self, BootstrapState};
use http::{Request, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;

async fn call(app: &Router, req: Request<Body>) -> (StatusCode, http::HeaderMap, Value) {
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

fn cookie_of(headers: &http::HeaderMap, name: &str) -> String {
    headers
        .get_all(header::SET_COOKIE)
        .iter()
        .filter_map(|v| {
            v.to_str()
                .ok()?
                .split(';')
                .next()?
                .strip_prefix(name)
                .map(str::to_owned)
        })
        .next()
        .unwrap_or_default()
}

#[tokio::test]
async fn setup_brings_the_hosts_provider_and_the_api_keeps_it_as_given() {
    let db = fresh_db().await;
    let storage = std::env::temp_dir().join(format!("bragnan-api-{}", uuid::Uuid::now_v7()));
    let cfg = Config::from_lookup(|k| match k {
        "BRAGNAN_MODE" => Some("test".into()),
        "BRAGNAN_PUBLIC_URL" => Some("http://localhost:3000".into()),
        "DATABASE_URL" => Some("postgres://unused".into()),
        "BRAGNAN_STORAGE_DIR" => Some(storage.to_string_lossy().into_owned()),
        "BRAGNAN_MANAGED_PROVIDER_URL" => Some("https://models.example.test/v1/".into()),
        "BRAGNAN_MANAGED_PROVIDER_KEY" => Some("host-key-0123456789SECRET".into()),
        "BRAGNAN_MANAGED_PROVIDER_MODEL" => Some("vendor/model-1".into()),
        "BRAGNAN_MANAGED_PROVIDER_MODEL_ECONOMICAL" => Some("vendor/small".into()),
        "BRAGNAN_MANAGED_PROVIDER_MODEL_LIGHT" => Some("vendor/tiny".into()),
        _ => None,
    })
    .expect("config");
    let envelope = bragnan_vault::Envelope::new(std::sync::Arc::new(bragnan_vault::Keyring::from_key(
        1, [8u8; 32],
    )));
    let mut state = AppState::new(cfg, db.clone(), envelope);
    state.model_stand_in = Some(bragnan_providers::testing::serve().await);
    let app = router(state);

    // Creating the first administrator is all it takes: no restart, no key to type.
    let BootstrapState::Issued { token, .. } = bootstrap::ensure_token(&db, time::Duration::minutes(5))
        .await
        .unwrap()
    else {
        panic!("token expected");
    };
    let body = json!({
        "token": token.expose(), "email": "ada@example.test", "password": "correct horse battery staple",
        "display_name": "Ada", "locale": "en", "timezone": "UTC"
    });
    let (s, h, _) = call(
        &app,
        Request::post("/api/v1/setup/bootstrap")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_string()))
            .unwrap(),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED);
    let csrf = cookie_of(&h, "bragnan_csrf=");
    let cookie = format!(
        "bragnan_session={}; bragnan_csrf={csrf}",
        cookie_of(&h, "bragnan_session=")
    );
    let send = |method: &str, uri: &str, body: Value| {
        Request::builder()
            .method(method)
            .uri(uri)
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::COOKIE, &cookie)
            .header("x-csrf-token", &csrf)
            .body(Body::from(body.to_string()))
            .unwrap()
    };

    let (s, _, list) = call(&app, send("GET", "/api/v1/providers", json!({}))).await;
    assert_eq!(s, StatusCode::OK);
    let list = list.as_array().unwrap();
    assert_eq!(list.len(), 1);
    let p = &list[0];
    assert_eq!(
        (
            p["managed"].as_bool(),
            p["editable"].as_bool(),
            p["shared"].as_bool(),
            p["is_default"].as_bool()
        ),
        (Some(true), Some(false), Some(true), Some(true)),
        "{p}"
    );
    // People see which model each profile uses; a profile the host left out uses the default.
    assert_eq!(
        p["profile_models"],
        json!({
            "economical": "vendor/small", "balanced": "vendor/model-1",
            "performance": "vendor/model-1", "light": "vendor/tiny"
        })
    );
    assert_eq!(
        (
            p["kind"].as_str(),
            p["label"].as_str(),
            p["default_model"].as_str(),
            p["key_hint"].as_str()
        ),
        (
            Some("openai_compatible"),
            Some("Included models"),
            Some("vendor/model-1"),
            Some("CRET")
        )
    );
    assert!(!p.to_string().contains("host-key"), "the key is never returned");
    let id = p["id"].as_str().unwrap();

    // Even the administrator cannot change or remove it.
    let (s, _, b) = call(
        &app,
        send(
            "PATCH",
            &format!("/api/v1/providers/{id}"),
            json!({ "label": "Mine" }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::CONFLICT, "{b}");
    let (s, _, _) = call(
        &app,
        send(
            "PATCH",
            &format!("/api/v1/providers/{id}"),
            json!({ "api_key": "sk-other-0123456789" }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::CONFLICT);
    let (s, _, _) = call(
        &app,
        send("DELETE", &format!("/api/v1/providers/{id}"), json!({})),
    )
    .await;
    assert_eq!(s, StatusCode::CONFLICT);
    let (_, _, list) = call(&app, send("GET", "/api/v1/providers", json!({}))).await;
    assert_eq!(list[0]["label"], "Included models");

    // Their own provider can take over as the default, and the host's can be chosen again.
    let (s, _, own) = call(
        &app,
        send(
            "POST",
            "/api/v1/providers",
            json!({ "kind": "openai", "api_key": "sk-test-0123456789SECRET", "shared": true }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED);
    assert_eq!(
        (own["managed"].as_bool(), own["editable"].as_bool()),
        (Some(false), Some(true))
    );
    let own_id = own["id"].as_str().unwrap();
    let (s, _, _) = call(
        &app,
        send(
            "PATCH",
            &format!("/api/v1/providers/{own_id}"),
            json!({ "is_default": true }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let (s, _, back) = call(
        &app,
        send(
            "PATCH",
            &format!("/api/v1/providers/{id}"),
            json!({ "is_default": true }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(back["is_default"], true);
}
