//! A stand-in model service for tests (feature `testing`): it answers the model list of every
//! adapter (OpenAI-compatible, Anthropic and Gemini shapes in one body) on any path ending in
//! `models`, says a balance the way DeepSeek does, and refuses with `401` a key that contains [`REFUSED`]. Never use it
//! outside tests.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use axum::{
    Json, Router,
    http::{HeaderMap, StatusCode, Uri},
    response::{IntoResponse, Response},
};
use serde_json::json;

/// A key containing this is refused, like a revoked key at the real service.
pub const REFUSED: &str = "revoked";
/// The one model the stand-in lists.
pub const MODEL: &str = "stand-in-model";

fn key(headers: &HeaderMap) -> String {
    ["authorization", "x-api-key", "x-goog-api-key"]
        .iter()
        .find_map(|h| headers.get(*h)?.to_str().ok())
        .unwrap_or_default()
        .to_string()
}

async fn answer(uri: Uri, headers: HeaderMap) -> Response {
    let balance = uri.path().ends_with("/user/balance");
    if !balance && !uri.path().ends_with("models") {
        return StatusCode::NOT_FOUND.into_response();
    }
    if key(&headers).contains(REFUSED) {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "error": { "message": "invalid api key" } })),
        )
            .into_response();
    }
    if balance {
        return Json(
            json!({ "is_available": true, "balance_infos": [{ "currency": "USD", "total_balance": "12.50",
            "granted_balance": "0.00", "topped_up_balance": "12.50" }] }),
        )
        .into_response();
    }
    Json(json!({
        "data": [{ "id": MODEL, "display_name": "Stand-in model" }],
        "models": [{ "name": format!("models/{MODEL}"), "displayName": "Stand-in model",
                     "supportedGenerationMethods": ["generateContent"] }],
    }))
    .into_response()
}

/// Serves the stand-in on a loopback port and returns its base URL (`http://127.0.0.1:<port>/v1`).
pub async fn serve() -> String {
    let app = Router::new().fallback(answer);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await });
    format!("http://{addr}/v1")
}
