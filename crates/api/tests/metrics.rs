//! Prometheus metrics (H-002): off by default, never on the public router, counted per request
//! with fixed labels only.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use axum::body::Body;
use bragnan_api::{AppState, metrics, router};
use bragnan_core::config::Config;
use bragnan_db::testing::fresh_db;
use http::{Request, StatusCode, header};
use http_body_util::BodyExt;
use tower::ServiceExt;

async fn state(enabled: bool) -> AppState {
    let db = fresh_db().await;
    let storage = std::env::temp_dir().join(format!("bragnan-metrics-{}", uuid::Uuid::now_v7()));
    let cfg = Config::from_lookup(|k| match k {
        "BRAGNAN_MODE" => Some("test".into()),
        "BRAGNAN_PUBLIC_URL" => Some("http://localhost:3000".into()),
        "DATABASE_URL" => Some("postgres://unused".into()),
        "BRAGNAN_STORAGE_DIR" => Some(storage.to_string_lossy().into_owned()),
        "BRAGNAN_METRICS_ENABLED" => Some(enabled.to_string()),
        _ => None,
    })
    .expect("config");
    let envelope = bragnan_vault::Envelope::new(Arc::new(bragnan_vault::Keyring::from_key(1, [8u8; 32])));
    AppState::new(cfg, db, envelope)
}

async fn get(app: &axum::Router, uri: &str) -> (StatusCode, String, String) {
    let res = app
        .clone()
        .oneshot(Request::get(uri).body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = res.status();
    let kind = res
        .headers()
        .get(header::CONTENT_TYPE)
        .map(|v| v.to_str().unwrap().to_owned())
        .unwrap_or_default();
    let body = res.into_body().collect().await.unwrap().to_bytes();
    (status, kind, String::from_utf8_lossy(&body).into_owned())
}

#[tokio::test]
async fn metrics_count_requests_and_stay_off_the_public_router() {
    let state = state(true).await;
    assert_eq!(state.cfg.metrics_addr.to_string(), "127.0.0.1:9464");
    let public = router(state.clone());
    assert_eq!(get(&public, "/api/v1/setup/status").await.0, StatusCode::OK);
    assert_eq!(
        get(&public, "/api/v1/nothing-here").await.0,
        StatusCode::NOT_FOUND
    );
    // The public listener does not serve metrics.
    assert_eq!(get(&public, "/metrics").await.0, StatusCode::NOT_FOUND);

    let (status, kind, text) = get(&metrics::router(state), "/metrics").await;
    assert_eq!(status, StatusCode::OK);
    assert!(kind.starts_with("text/plain; version=0.0.4"), "{kind}");
    assert!(
        text.contains("bragnan_http_requests_total{method=\"GET\",status=\"2xx\"} 1"),
        "{text}"
    );
    // The public 404 for /metrics is counted too.
    assert!(
        text.contains("bragnan_http_requests_total{method=\"GET\",status=\"4xx\"} 2"),
        "{text}"
    );
    assert!(
        text.contains("bragnan_http_request_duration_seconds_count 3"),
        "{text}"
    );
    assert!(text.contains("bragnan_db_pool_connections "), "{text}");
    assert!(text.contains("bragnan_workers_alive 0"), "{text}");
    assert!(text.contains("bragnan_build_info{version="), "{text}");
    // Paths never become labels.
    assert!(!text.contains("setup"), "{text}");
}

#[tokio::test]
async fn nothing_is_counted_when_metrics_are_off() {
    let state = state(false).await;
    let public = router(state.clone());
    assert_eq!(get(&public, "/api/v1/setup/status").await.0, StatusCode::OK);
    let text = metrics::render(&state).await;
    assert!(
        text.contains("bragnan_http_request_duration_seconds_count 0"),
        "{text}"
    );
}
