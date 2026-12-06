//! The general API rate limit (X-005): per client address, 429 with Retry-After, probes exempt.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{net::SocketAddr, sync::Arc};

use axum::{Router, body::Body, extract::ConnectInfo};
use bragnan_api::{AppState, router};
use bragnan_core::config::Config;
use bragnan_db::testing::fresh_db;
use http::{Request, StatusCode, header};
use tower::ServiceExt;

async fn app(limit: &str) -> Router {
    let db = fresh_db().await;
    let storage = std::env::temp_dir().join(format!("bragnan-ratelimit-{}", uuid::Uuid::now_v7()));
    let limit = limit.to_owned();
    let cfg = Config::from_lookup(|k| match k {
        "BRAGNAN_MODE" => Some("test".into()),
        "BRAGNAN_PUBLIC_URL" => Some("http://localhost:3000".into()),
        "DATABASE_URL" => Some("postgres://unused".into()),
        "BRAGNAN_STORAGE_DIR" => Some(storage.to_string_lossy().into_owned()),
        "BRAGNAN_API_RATE_LIMIT" => Some(limit.clone()),
        _ => None,
    })
    .expect("config");
    let envelope = bragnan_vault::Envelope::new(Arc::new(bragnan_vault::Keyring::from_key(1, [8u8; 32])));
    router(AppState::new(cfg, db, envelope))
}

fn from(ip: &str, uri: &str) -> Request<Body> {
    let mut req = Request::get(uri).body(Body::empty()).unwrap();
    req.extensions_mut()
        .insert(ConnectInfo(SocketAddr::new(ip.parse().unwrap(), 40000)));
    req
}

#[tokio::test]
async fn api_requests_are_limited_per_address() {
    let app = app("3").await;
    for _ in 0..3 {
        let res = app
            .clone()
            .oneshot(from("203.0.113.7", "/api/v1/setup/status"))
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
    }
    let res = app
        .clone()
        .oneshot(from("203.0.113.7", "/api/v1/setup/status"))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(res.headers()[header::RETRY_AFTER], "60");
    // Another address is not affected, and health probes are never limited.
    let res = app
        .clone()
        .oneshot(from("203.0.113.8", "/api/v1/setup/status"))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let res = app
        .clone()
        .oneshot(from("203.0.113.7", "/healthz"))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
}

#[tokio::test]
async fn zero_turns_the_limit_off() {
    let app = app("0").await;
    for _ in 0..20 {
        let res = app
            .clone()
            .oneshot(from("203.0.113.9", "/api/v1/setup/status"))
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
    }
}
