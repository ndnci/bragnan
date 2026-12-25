//! The screens of connected servers in an answer (MCP Apps, ADR-0165): what a screen shows, its page alone in an
//! origin of its own, and the tools of its server that it calls again.

use axum::{
    Json,
    extract::{Path, State},
    http::{HeaderValue, header},
    response::IntoResponse,
};
use bragnan_agent::tools::mcp::{McpAccess, ScreenCall, call_from_screen};
use bragnan_core::{Error, ErrorKind};
use bragnan_db::db_err;
use bragnan_mcp::screens::{self, Sites};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    auth::Authed,
    error::{ApiResult, Problem},
    state::AppState,
};

const MAX_ARGS: usize = 64 * 1024;

#[derive(Serialize, ToSchema)]
#[schema(as = McpScreen)]
pub struct ScreenDto {
    pub id: Uuid,
    /// The name the person gave to the server.
    pub server: String,
    /// The tool whose result it shows, as the server names it.
    pub tool: String,
    /// What the tool was given.
    #[schema(value_type = Object)]
    pub arguments: Value,
    /// What it gave: `content`, `structuredContent` and `_meta`.
    #[schema(value_type = Object)]
    pub result: Value,
    /// Whether the page wants a frame around it, when it says so.
    pub border: Option<bool>,
    /// The other sites the page may use, as its server declared them.
    pub sites: Vec<String>,
}

/// The sites, once each, without what the browser is told of them.
fn names(sites: &Sites) -> Vec<String> {
    let mut out: Vec<String> = [&sites.connect, &sites.resources, &sites.frames]
        .into_iter()
        .flatten()
        .filter_map(|s| s.split_once("://").map(|(_, host)| host.to_owned()))
        .collect();
    out.sort();
    out.dedup();
    out
}

/// Those kept before the administrator turned screens off are no longer shown: the answer has its text.
fn offered(state: &AppState) -> Result<(), Error> {
    if state.cfg.features.has(screens::FEATURE) {
        Ok(())
    } else {
        Err(Error::not_found())
    }
}

#[utoipa::path(get, operation_id = "getMcpScreen", path = "/api/v1/mcp/screens/{id}", tag = "mcp",
    params(("id" = Uuid, Path)),
    responses((status = 200, body = ScreenDto), (status = 404, body = Problem)))]
pub async fn get(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<ScreenDto>> {
    offered(&state)?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let s = screens::get(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(ScreenDto {
        id: s.id,
        server: s.server_name,
        tool: s.tool,
        arguments: s.arguments,
        result: s.result,
        border: s.border,
        sites: names(&s.sites.0),
    }))
}

/// The page itself, for a frame: it has no origin of its own, no cookie, and reaches only the sites its server
/// declared.
#[utoipa::path(get, operation_id = "getMcpScreenPage", path = "/api/v1/mcp/screens/{id}/page", tag = "mcp",
    params(("id" = Uuid, Path)),
    responses((status = 200, description = "The page", content_type = "text/html"),
        (status = 404, body = Problem)))]
pub async fn page(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<impl IntoResponse> {
    offered(&state)?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let (html, policy) = screens::page(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    let policy = HeaderValue::from_str(&policy).map_err(|_| Error::not_found())?;
    Ok((
        [
            (
                header::CONTENT_TYPE,
                HeaderValue::from_static("text/html; charset=utf-8"),
            ),
            (header::CONTENT_SECURITY_POLICY, policy),
            (header::X_FRAME_OPTIONS, HeaderValue::from_static("SAMEORIGIN")),
            (
                header::X_CONTENT_TYPE_OPTIONS,
                HeaderValue::from_static("nosniff"),
            ),
            (header::REFERRER_POLICY, HeaderValue::from_static("no-referrer")),
            // The server may give another version with the next call.
            (
                header::CACHE_CONTROL,
                HeaderValue::from_static("private, no-store"),
            ),
        ],
        html,
    ))
}

#[derive(Deserialize, ToSchema)]
#[schema(as = McpScreenCall)]
pub struct CallBody {
    /// The tool, as the server names it.
    pub tool: String,
    #[serde(default)]
    #[schema(value_type = Object)]
    pub args: Value,
    /// The person confirmed this call in Bragnan (needed when the answer asked for it).
    #[serde(default)]
    pub confirmed: bool,
}

#[derive(Serialize, ToSchema)]
#[schema(as = McpScreenCallResult)]
pub struct CallDto {
    /// `done`, or `confirm` when the person must confirm before the tool runs.
    pub status: String,
    /// What the tool gave, when done.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(value_type = Option<Object>)]
    pub result: Option<Value>,
    /// What to show in the confirmation, when asked.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
}

/// Calls a tool of the same server for a screen. The person's rules apply: what would ask them first answers
/// `confirm` until it is called again with `confirmed`.
#[utoipa::path(post, operation_id = "callFromMcpScreen", path = "/api/v1/mcp/screens/{id}/call", tag = "mcp",
    params(("id" = Uuid, Path)), request_body = CallBody,
    responses((status = 200, body = CallDto), (status = 403, body = Problem),
        (status = 404, body = Problem), (status = 422, body = Problem), (status = 429, body = Problem),
        (status = 503, body = Problem)))]
pub async fn call(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(body): Json<CallBody>,
) -> ApiResult<Json<CallDto>> {
    offered(&state)?;
    let scope = ctx.scope();
    // A page can ask without end: it is stopped here, whatever the number of screens.
    if !state
        .app_call_limiter
        .check(&format!("{}:mcp-screens", scope.user_id))
    {
        return Err(Error::new(
            ErrorKind::RateLimited,
            "Too many calls from this screen. Wait a minute.",
        )
        .into());
    }
    let args = if body.args.is_null() { json!({}) } else { body.args };
    if serde_json::to_vec(&args).map_or(usize::MAX, |v| v.len()) > MAX_ARGS {
        return Err(Error::new(ErrorKind::PayloadTooLarge, "The arguments are too large.").into());
    }
    let access = McpAccess {
        private_origins: std::sync::Arc::new(state.cfg.mcp_private.clone()),
        oauth: state.oauth.clone(),
        sandbox: super::mcp::programs_sandbox(&state, scope).await?,
        ..Default::default()
    };
    let called = call_from_screen(
        &state.db,
        &state.envelope,
        &access,
        scope,
        id,
        &body.tool,
        args,
        body.confirmed,
    )
    .await?;
    Ok(Json(match called {
        ScreenCall::Done(result) => CallDto {
            status: "done".into(),
            result: Some(result),
            title: None,
        },
        ScreenCall::NeedsConfirmation { title } => CallDto {
            status: "confirm".into(),
            result: None,
            title: Some(title),
        },
    }))
}
