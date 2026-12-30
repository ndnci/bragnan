//! OAuth connections (C-005, ADR-0024): the accounts a person signed in to elsewhere so that
//! Bragnan may act there (email, calendars and contacts at Google or Microsoft, MCP servers, web APIs). Sign-ins start from what
//! uses them (`/mail/accounts/oauth`, `/mcp/servers/sign-in`, `/apis/{id}/sign-in`) and come back here, to
//! `/oauth/callback`, in the browser of the person who started them. Tokens are never returned.

use axum::{
    Json,
    extract::{Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Redirect, Response},
};
use bragnan_core::{Error, ErrorKind, app_links};
use bragnan_db::{Scope, db_err};
use bragnan_identity::session::AuthContext;
use bragnan_oauth::connections::{self, Connection};
use bragnan_oauth::flow::{self, Completed};
use bragnan_oauth::{Failure, Purpose};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use crate::{
    auth::Authed,
    error::{ApiError, ApiResult, Problem},
    state::AppState,
};

#[derive(Serialize, ToSchema)]
#[schema(as = OAuthProviders)]
pub struct ProvidersDto {
    /// Sign-in with Google is set up (email).
    pub google: bool,
    /// Sign-in with Microsoft is set up (email).
    pub microsoft: bool,
    /// Where a service sends the browser back after a sign-in: what to write where an app is registered there.
    pub callback_url: String,
}

#[utoipa::path(get, operation_id = "listOAuthProviders", path = "/api/v1/oauth/providers", tag = "oauth",
    responses((status = 200, body = ProvidersDto), (status = 401, body = Problem)))]
pub async fn providers(State(state): State<AppState>, _auth: Authed) -> Json<ProvidersDto> {
    Json(ProvidersDto {
        google: state.oauth.google.is_some(),
        microsoft: state.oauth.microsoft.is_some(),
        callback_url: state.oauth.redirect_uri.clone(),
    })
}

#[utoipa::path(get, operation_id = "listOAuthConnections", path = "/api/v1/oauth/connections", tag = "oauth",
    responses((status = 200, body = [Connection]), (status = 401, body = Problem)))]
pub async fn list(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<Json<Vec<Connection>>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let all = connections::list(&mut tx).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(all))
}

/// Each check calls the service: limited like other connection checks.
pub(crate) fn limit(state: &AppState, user: Uuid) -> Result<(), Error> {
    if !state.auth_limiter.check(&format!("oauth|{user}")) {
        return Err(Error::new(
            ErrorKind::RateLimited,
            "Too many attempts. Try again in a few minutes.",
        ));
    }
    Ok(())
}

#[utoipa::path(post, operation_id = "checkOAuthConnection", path = "/api/v1/oauth/connections/{id}/check",
    tag = "oauth", params(("id" = Uuid, Path)),
    responses((status = 200, body = Connection, description = "The connection, with the result in `status`"),
        (status = 404, body = Problem), (status = 429, body = Problem)))]
pub async fn check(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Connection>> {
    limit(&state, ctx.user_id)?;
    let clients = state.oauth.also_reaching(&state.cfg.api_private);
    let c = connections::check(&state.db, &state.envelope, &clients, ctx.scope(), id).await?;
    Ok(Json(c))
}

#[derive(Serialize, ToSchema)]
#[schema(as = OAuthRemoved)]
pub struct RemovedDto {
    /// The service confirmed the tokens are revoked. False when it offers no revocation (revoke
    /// Bragnan's access in your account there) or could not be reached.
    pub revoked: bool,
}

#[utoipa::path(delete, operation_id = "deleteOAuthConnection", path = "/api/v1/oauth/connections/{id}",
    tag = "oauth", params(("id" = Uuid, Path)),
    responses((status = 200, body = RemovedDto), (status = 404, body = Problem)))]
pub async fn delete(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<RemovedDto>> {
    let revoked = connections::remove(&state.db, &state.envelope, &state.oauth, ctx.scope(), id).await?;
    Ok(Json(RemovedDto { revoked }))
}

#[derive(Serialize, ToSchema)]
#[schema(as = OAuthStart)]
pub struct StartDto {
    /// Where to send the browser.
    pub url: String,
}

#[derive(Deserialize, IntoParams)]
pub struct CallbackQuery {
    pub state: Option<String>,
    pub code: Option<String>,
    /// Set by the service when the person cancelled or it refused.
    pub error: Option<String>,
    /// Who the service says it is (RFC 9207).
    pub iss: Option<String>,
}

/// The document that describes this instance to the services that read it instead of registering it (MCP
/// authorization, client ID metadata documents). Public, and it holds no secret.
#[utoipa::path(get, operation_id = "oauthClientDocument", path = "/api/v1/oauth/client.json", tag = "oauth",
    responses((status = 200, body = Object), (status = 404, body = Problem, description = "The instance has no https address")))]
pub async fn client_document(State(state): State<AppState>) -> ApiResult<Response> {
    let document = bragnan_oauth::discovery::client_document(&state.oauth).ok_or_else(Error::not_found)?;
    Ok((
        [(axum::http::header::CACHE_CONTROL, "public, max-age=3600")],
        Json(document),
    )
        .into_response())
}

/// Where services send the browser back. Always answers with a redirect into the web app; the
/// outcome travels in the URL fragment (`/account/<section>#oauth=<outcome>`).
#[utoipa::path(get, operation_id = "oauthCallback", path = "/api/v1/oauth/callback", tag = "oauth",
    params(CallbackQuery), responses((status = 303, description = "Back into the web app")))]
pub async fn callback(
    State(state): State<AppState>,
    auth: Result<Authed, ApiError>,
    Query(q): Query<CallbackQuery>,
) -> Response {
    let base = state.cfg.public_url.trim_end_matches('/').to_owned();
    let back = |section: &str, outcome: &str| {
        let path = app_links::section(section).unwrap_or("/account/connections");
        Redirect::to(&format!("{base}{path}#oauth={outcome}")).into_response()
    };
    // Only the person who started the sign-in can finish it: their session finds the attempt.
    let Ok(Authed(ctx)) = auth else {
        return Redirect::to(&format!("{base}/login")).into_response();
    };
    let Some(st) = q.state.filter(|s| !s.is_empty() && s.len() <= 200) else {
        return back("connections", Failure::Expired.code());
    };
    let scope = ctx.scope();
    let done = flow::complete_from(
        &state.db,
        &state.envelope,
        &state.oauth.also_reaching(&state.cfg.api_private),
        scope,
        &st,
        q.iss.as_deref(),
        q.code.as_deref(),
        q.error.as_deref(),
    )
    .await;
    let completed = match done {
        Ok(c) => c,
        Err(f) => {
            tracing::info!(outcome = f.code(), "oauth sign-in not completed");
            return back("connections", f.code());
        }
    };
    let (section, outcome) = finish(&state, &ctx, &completed).await;
    back(section, &outcome)
}

/// Hands a completed sign-in to what it was for; returns the settings section and the outcome.
async fn finish(state: &AppState, ctx: &AuthContext, c: &Completed) -> (&'static str, String) {
    let scope = ctx.scope();
    match c.purpose {
        Purpose::Api => (
            "apis",
            match super::apis::finish_sign_in(state, ctx, c).await {
                Ok(()) => "connected".into(),
                Err(code) => code,
            },
        ),
        Purpose::Mail => (
            "email",
            match super::mail::finish_oauth(state, scope, c).await {
                Ok(()) => "connected".into(),
                Err(code) => code,
            },
        ),
        Purpose::Mcp => (
            "mcp",
            match super::mcp::finish_sign_in(state, scope, c).await {
                Ok(()) => "connected".into(),
                Err(code) => code,
            },
        ),
        // Model sign-ins come back to their own routes (`routes::subscriptions`), never here.
        Purpose::Model => ("connections", Failure::Expired.code().into()),
        Purpose::Calendar => (
            "calendars",
            match super::calendar::finish_oauth(state, scope, c).await {
                Ok(()) => "connected".into(),
                Err(code) => code,
            },
        ),
        Purpose::Contacts => (
            "contacts",
            match super::contacts::finish_oauth(state, scope, c).await {
                Ok(()) => "connected".into(),
                Err(code) => code,
            },
        ),
        Purpose::Drive => (
            "drives",
            match super::drives::finish_sign_in(state, scope, c).await {
                Ok(()) => "connected".into(),
                Err(code) => code,
            },
        ),
    }
}

/// A failed sign-in leaves no connection behind (revoked at the service when it can).
pub(crate) async fn drop_connection(state: &AppState, scope: Scope, id: Uuid) {
    if let Err(e) = connections::remove(&state.db, &state.envelope, &state.oauth, scope, id).await {
        tracing::warn!(error = %e.message, "could not remove an unused oauth connection");
    }
}

/// A started sign-in, answered as JSON for the web app to follow.
pub(crate) fn started(url: String) -> (StatusCode, Json<StartDto>) {
    (StatusCode::CREATED, Json(StartDto { url }))
}
