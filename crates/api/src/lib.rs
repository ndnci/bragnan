//! Bragnan HTTP API.

pub mod auth;
pub mod error;
pub mod openapi;
pub mod ratelimit;
pub mod routes;
pub mod state;

use std::time::Duration;

use axum::{
    Router,
    extract::Request,
    middleware::{self, Next},
    response::Response,
    routing::{delete, get, post},
};
use http::{HeaderName, HeaderValue, header};
use tower::ServiceBuilder;
use tower_http::{
    limit::RequestBodyLimitLayer,
    request_id::{MakeRequestUuid, PropagateRequestIdLayer, SetRequestIdLayer},
    sensitive_headers::SetSensitiveRequestHeadersLayer,
    timeout::TimeoutLayer,
    trace::TraceLayer,
};

pub use state::AppState;

const REQUEST_ID: HeaderName = HeaderName::from_static("x-request-id");

/// Builds the full application router with middleware.
pub fn router(state: AppState) -> Router {
    let api = Router::new()
        .route("/setup/status", get(routes::setup::status))
        .route("/setup/bootstrap", post(routes::setup::bootstrap))
        .route("/auth/login", post(routes::auth::login))
        .route("/auth/logout", post(routes::auth::logout))
        .route("/auth/sessions", get(routes::auth::list_sessions))
        .route("/auth/sessions/{id}", delete(routes::auth::revoke_session))
        .route("/me", get(routes::me::get_me).patch(routes::me::update_me))
        .route("/workspaces", post(routes::workspaces::create))
        .route("/runs", post(routes::runs::create).get(routes::runs::list))
        .route("/runs/{id}", get(routes::runs::get))
        .route("/runs/{id}/cancel", post(routes::runs::cancel))
        .route("/runs/{id}/pause", post(routes::runs::pause))
        .route("/runs/{id}/resume", post(routes::runs::resume))
        .route("/runs/{id}/steer", post(routes::runs::steer))
        .route("/tools", get(routes::agent::list_tools))
        .route(
            "/tools/{name}/policy",
            axum::routing::put(routes::agent::set_policy).delete(routes::agent::reset_policy),
        )
        .route("/agent/halt", axum::routing::put(routes::agent::set_agent_halted))
        .route(
            "/admin/agents/halt",
            axum::routing::put(routes::agent::set_instance_halted),
        )
        .route("/approvals", get(routes::agent::list_approvals))
        .route("/models/profiles", get(routes::billing::get_profiles))
        .route(
            "/models/profile",
            axum::routing::put(routes::billing::set_profile),
        )
        .route(
            "/models/profiles/{profile}/routes",
            axum::routing::put(routes::billing::set_routes),
        )
        .route(
            "/models/prices",
            get(routes::billing::list_prices).post(routes::billing::add_price),
        )
        .route("/models/prices/{id}", delete(routes::billing::delete_price))
        .route(
            "/budgets",
            get(routes::billing::list_budgets).post(routes::billing::create_budget),
        )
        .route(
            "/budgets/{id}",
            axum::routing::patch(routes::billing::update_budget).delete(routes::billing::delete_budget),
        )
        .route("/usage", get(routes::billing::usage_days))
        .route(
            "/admin/currency",
            axum::routing::put(routes::billing::set_currency),
        )
        .route("/approvals/{id}/decide", post(routes::agent::decide_approval))
        .route("/runs/{id}/events", get(routes::runs::events_page))
        .route("/runs/{id}/events/stream", get(routes::runs::stream))
        .route("/providers/catalog", get(routes::providers::catalog_list))
        .route(
            "/providers",
            get(routes::providers::list).post(routes::providers::create),
        )
        .route(
            "/providers/{id}",
            axum::routing::patch(routes::providers::update).delete(routes::providers::delete),
        )
        .route("/providers/{id}/models", post(routes::providers::refresh_models))
        .route("/conversations", get(routes::runs::conversations))
        .route("/conversations/{id}/messages", get(routes::runs::messages));

    let hsts = state.cfg.secure_cookies();
    Router::new()
        .route("/healthz", get(routes::health::liveness))
        .route("/readyz", get(routes::health::readiness))
        .route("/api/openapi.json", get(openapi::serve))
        .nest("/api/v1", api)
        .layer(middleware::from_fn(move |req, next| security_headers(req, next, hsts)))
        .layer(
            ServiceBuilder::new()
                .layer(SetSensitiveRequestHeadersLayer::new([header::AUTHORIZATION, header::COOKIE]))
                .layer(SetRequestIdLayer::new(REQUEST_ID, MakeRequestUuid))
                .layer(
                    TraceLayer::new_for_http().make_span_with(|req: &Request| {
                        let id = req
                            .headers()
                            .get(REQUEST_ID)
                            .and_then(|v| v.to_str().ok())
                            .unwrap_or_default();
                        tracing::info_span!("http", method = %req.method(), path = %req.uri().path(), request_id = %id)
                    }),
                )
                .layer(PropagateRequestIdLayer::new(REQUEST_ID))
                .layer(TimeoutLayer::with_status_code(http::StatusCode::REQUEST_TIMEOUT, Duration::from_secs(60)))
                .layer(RequestBodyLimitLayer::new(1024 * 1024)),
        )
        .with_state(state)
}

/// Conservative security headers for a JSON API (the web app sets its own CSP).
async fn security_headers(req: Request, next: Next, hsts: bool) -> Response {
    let is_api = req.uri().path().starts_with("/api/");
    let mut res = next.run(req).await;
    let h = res.headers_mut();
    h.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    h.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    h.insert(header::REFERRER_POLICY, HeaderValue::from_static("no-referrer"));
    h.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static("default-src 'none'; frame-ancestors 'none'"),
    );
    h.insert(
        HeaderName::from_static("cross-origin-resource-policy"),
        HeaderValue::from_static("same-origin"),
    );
    if is_api {
        // `no-transform` keeps compressing proxies from buffering event streams.
        h.insert(
            header::CACHE_CONTROL,
            HeaderValue::from_static("no-store, no-transform"),
        );
    }
    if hsts {
        h.insert(
            header::STRICT_TRANSPORT_SECURITY,
            HeaderValue::from_static("max-age=31536000; includeSubDomains"),
        );
    }
    res
}
