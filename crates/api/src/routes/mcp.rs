//! MCP (C-003, ADR-0023).
//!
//! - `/mcp/servers`: the MCP servers a person connects their assistant to: an address (Streamable
//!   HTTP) or a program started in the code sandbox (stdio, ADR-0027). A server is checked
//!   (initialize, then its tools) before it is saved; its token or its program's environment is
//!   sealed and never returned. A later check that finds different tools keeps them for review:
//!   they are used once accepted. A server the assistant proposes (ADR-0185) waits for the person:
//!   `approve` reaches it for the first time. An agent outside Bragnan (A2A, ADR-0214) is kept among
//!   them: its address has a card instead of tools.
//! - `/mcp`: Bragnan's own MCP endpoint (Streamable HTTP, JSON responses). Other programs use the
//!   person's tools with an API token in the `Authorization` header; cookies are not accepted. See
//!   `bragnan_agent::mcp_server` for which tools are offered.

use axum::{
    Json,
    body::Bytes,
    extract::{FromRequestParts, Path, State},
    http::{HeaderMap, StatusCode, header, request::Parts},
    response::{IntoResponse, Response},
};
use bragnan_agent::mcp_server::{self, Access};
use bragnan_agent::service_events;
use bragnan_agent::tools::mcp::McpAccess;
use bragnan_core::{Error, ErrorKind};
use bragnan_db::{AuditEntry, audit, db_err};
use bragnan_identity::api_tokens;
use bragnan_identity::session::AuthContext;
use std::collections::BTreeMap;

use bragnan_mcp::a2a;
use bragnan_mcp::client::{self, StdioTarget, Target};
use bragnan_mcp::events::EventInfo;
use bragnan_mcp::modern;
use bragnan_mcp::protocol;
use bragnan_mcp::servers::{self, New, NewStdio, Server, Update};
use bragnan_mcp::{Audience, PROTOCOL_VERSIONS, ToolInfo};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use time::OffsetDateTime;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    auth::Authed,
    error::{ApiResult, Problem},
    routes::memory::present,
    state::AppState,
};

/// Path of Bragnan's MCP endpoint.
pub const ENDPOINT: &str = "/api/v1/mcp";
/// Largest JSON-RPC message accepted.
const MAX_MESSAGE: usize = 1024 * 1024;

#[derive(Serialize, ToSchema)]
#[schema(as = McpServer)]
pub struct McpServerDto {
    pub id: Uuid,
    pub name: String,
    /// Prefix of its tools for the agent: `mcp_<slug>_…`.
    pub slug: String,
    /// `http` (an address), `stdio` (a program in the code sandbox) or `a2a` (an agent outside Bragnan).
    pub transport: String,
    pub url: Option<String>,
    /// The program and its arguments (`stdio`).
    pub command: Option<Vec<String>>,
    /// Names of the program's environment variables; their values are never returned.
    pub env_names: Vec<String>,
    /// The program may reach the network through the sandbox's egress proxy.
    pub network: bool,
    pub has_token: bool,
    pub enabled: bool,
    pub server_name: Option<String>,
    pub server_version: Option<String>,
    pub protocol_version: Option<String>,
    /// The tools accepted, with what the agent sees.
    pub tools: Vec<McpToolDto>,
    /// Different tools found by the last check, waiting for review.
    pub pending_tools: Option<Vec<McpToolDto>>,
    /// `ok`, `review`, `sign_in` (waiting for the first sign-in), `proposed` or the code of the last failure
    /// (`unauthorized`: a new sign-in or token is needed).
    pub status: String,
    /// Signs in with OAuth (see My Bragnan → Connected accounts) instead of a fixed token.
    pub oauth: bool,
    /// It works without an account and offers a sign-in, which more of its tools need.
    pub sign_in_offered: bool,
    /// The assistant proposes this server: it is off and was never contacted, until the person decides.
    pub proposal: Option<McpProposalDto>,
    #[serde(with = "time::serde::rfc3339::option")]
    #[schema(value_type = Option<String>, format = DateTime)]
    pub checked_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime)]
    pub created_at: OffsetDateTime,
}

#[derive(Serialize, ToSchema)]
#[schema(as = McpProposal)]
pub struct McpProposalDto {
    /// What the assistant says it is for.
    pub reason: String,
    /// The request had read a page, a message or a file from outside before it proposed this server.
    pub outside: bool,
}

#[derive(Serialize, ToSchema)]
#[schema(as = McpToolEntry)]
pub struct McpToolDto {
    pub name: String,
    pub title: Option<String>,
    pub description: String,
    pub read_only: bool,
    pub destructive: bool,
    /// The agent's name for it.
    pub agent_name: String,
    pub enabled: bool,
    /// Its result is shown in a page of the server, in the answer.
    pub has_screen: bool,
    pub audience: Audience,
    /// Where an agent outside answers, as its card says.
    pub address: Option<String>,
}

fn tool_dto(s: &Server, t: &ToolInfo) -> McpToolDto {
    McpToolDto {
        name: t.name.clone(),
        title: t.title.clone(),
        description: t.description.clone(),
        read_only: t.read_only,
        destructive: t.destructive,
        agent_name: bragnan_mcp::agent_tool_name(&s.slug, &t.name),
        enabled: !s.disabled_tools.contains(&t.name),
        has_screen: t.screen.is_some(),
        audience: t.audience,
        address: t.agent.as_ref().map(|a| a.url.clone()),
    }
}

fn dto(s: Server) -> McpServerDto {
    McpServerDto {
        tools: s.tools.0.iter().map(|t| tool_dto(&s, t)).collect(),
        pending_tools: s
            .pending_tools
            .as_ref()
            .map(|p| p.0.iter().map(|t| tool_dto(&s, t)).collect()),
        id: s.id,
        name: s.name,
        slug: s.slug,
        transport: s.transport,
        url: s.url,
        command: s.command,
        env_names: s.env_names,
        network: s.network,
        has_token: s.has_token,
        enabled: s.enabled,
        server_name: s.server_name,
        server_version: s.server_version,
        protocol_version: s.protocol_version,
        status: s.status,
        oauth: s.oauth_connection_id.is_some(),
        sign_in_offered: s.sign_in_offered,
        proposal: s.proposal.map(|p| McpProposalDto {
            reason: p.0.reason,
            outside: p.0.outside,
        }),
        checked_at: s.checked_at,
        created_at: s.created_at,
    }
}

#[derive(Serialize, ToSchema)]
#[schema(as = McpServers)]
pub struct McpServersDto {
    pub servers: Vec<McpServerDto>,
    /// Bragnan's own MCP endpoint, for other programs.
    pub endpoint: String,
    /// Servers that run as a program can be added (the code sandbox is set up).
    pub programs: bool,
    /// Programs may be given internet access (`BRAGNAN_SANDBOX_INTERNET`).
    pub programs_online: bool,
    /// Agents outside Bragnan can be added (the feature `outside_agents` is on).
    pub agents: bool,
}

/// Each check reaches another server: a person makes a few of them, not hundreds.
fn limit(state: &AppState, ctx: &AuthContext) -> Result<(), Error> {
    if !state.mcp_limiter.check(&ctx.user_id.to_string()) {
        return Err(Error::new(
            ErrorKind::RateLimited,
            "Too many attempts. Try again in a few minutes.",
        ));
    }
    Ok(())
}

#[utoipa::path(get, operation_id = "listMcpServers", path = "/api/v1/mcp/servers", tag = "mcp",
    responses((status = 200, body = McpServersDto), (status = 401, body = Problem)))]
pub async fn list(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<Json<McpServersDto>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let all = servers::list(&mut tx).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(McpServersDto {
        servers: all.into_iter().map(dto).collect(),
        endpoint: format!("{}{ENDPOINT}", state.cfg.public_url.trim_end_matches('/')),
        programs: state.sandbox.is_some(),
        programs_online: online(&state, ctx.scope()).await?,
        agents: state.cfg.features.has(a2a::FEATURE),
    }))
}

#[derive(Deserialize, ToSchema)]
#[schema(as = McpServerInput)]
pub struct NewServer {
    pub name: String,
    /// The server's Streamable HTTP endpoint (`https://…`; private addresses only when allowed).
    pub url: Option<String>,
    /// Sent as `Authorization: Bearer …`.
    pub token: Option<String>,
    /// Instead of an address: a program and its arguments, started in the code sandbox (stdio).
    pub command: Option<Vec<String>>,
    /// The program's environment variables (credentials it needs); sealed, never returned.
    pub env: Option<BTreeMap<String, String>>,
    /// The program may reach the network through the sandbox's egress proxy.
    pub network: Option<bool>,
    /// The address is the one of an agent (A2A) instead of an MCP server: its site, or its card.
    #[serde(default)]
    pub agent: bool,
}

/// Agents outside Bragnan are reached while the instance has them on.
fn agents_on(state: &AppState) -> Result<(), Error> {
    if state.cfg.features.has(a2a::FEATURE) {
        return Ok(());
    }
    Err(Error::new(
        ErrorKind::Forbidden,
        "Agents outside Bragnan are turned off on this instance.",
    ))
}

#[utoipa::path(post, operation_id = "createMcpServer", path = "/api/v1/mcp/servers", tag = "mcp",
    request_body = NewServer,
    responses((status = 201, body = McpServerDto), (status = 422, body = Problem), (status = 429, body = Problem)))]
pub async fn create(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(body): Json<NewServer>,
) -> ApiResult<(StatusCode, Json<McpServerDto>)> {
    if let Some(command) = &body.command {
        if body.url.is_some() || body.token.is_some() || body.agent {
            return Err(Error::field("command", "invalid").into());
        }
        return create_program(&state, &ctx, &body, command).await;
    }
    let Some(url) = body.url.as_deref() else {
        return Err(Error::field("url", "required").into());
    };
    let token = body.token.as_deref().map(str::trim).filter(|t| !t.is_empty());
    let new = New {
        name: &body.name,
        url,
        token,
        agent: body.agent,
    };
    servers::validate(&new)?;
    if body.agent {
        agents_on(&state)?;
    }
    limit(&state, &ctx)?;
    let (info, tools, offered) = if body.agent {
        let (info, tools) = a2a::check(Target {
            url,
            token,
            private_origins: &state.cfg.mcp_private,
            known: None,
        })
        .await
        .map_err(client::Failure::into_error)?;
        (info, tools, false)
    } else {
        first_check(&state, url, token).await?
    };
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let id = servers::create(&mut tx, &state.envelope, ctx.scope(), new, &info, &tools)
        .await?
        .id;
    servers::offer_sign_in(&mut tx, id, offered).await?;
    let server = servers::get(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok((StatusCode::CREATED, Json(dto(server))))
}

/// Reaches a server for the first time. Without a token, one that announces OAuth asks the person to sign
/// in instead; one that works without an account may offer a sign-in too (the last value).
async fn first_check(
    state: &AppState,
    url: &str,
    token: Option<&str>,
) -> Result<(client::ServerInfo, Vec<ToolInfo>, bool), Error> {
    let checked = client::check(Target {
        url,
        token,
        private_origins: &state.cfg.mcp_private,
        known: None,
    })
    .await;
    match checked {
        Err(client::Failure::Unauthorized)
            if token.is_none()
                && bragnan_oauth::discovery::discover(&state.oauth, url)
                    .await
                    .is_ok() =>
        {
            Err(Error::field("url", "sign_in_required"))
        }
        Err(f) => Err(f.into_error()),
        Ok((info, tools)) => {
            let offered = token.is_none() && bragnan_oauth::discovery::offered(&state.oauth, url).await;
            Ok((info, tools, offered))
        }
    }
}

/// The sandbox, with network for programs while the instance has internet access on (ADR-0045).
/// The sites the instance allows, for a program that uses the network (ADR-0045).
async fn sites(
    state: &AppState,
    scope: bragnan_db::Scope,
    network: bool,
) -> Result<Option<Vec<String>>, Error> {
    if !network {
        return Ok(None);
    }
    bragnan_agent::sandbox_features::read_sites(&state.db, scope).await
}

pub(super) async fn programs_sandbox(
    state: &AppState,
    scope: bragnan_db::Scope,
) -> Result<Option<bragnan_sandbox::client::SandboxClient>, Error> {
    let on = super::sandbox::features_on(state, scope).await?;
    Ok(state.sandbox.clone().map(|c| c.with_internet(on.internet)))
}

/// Programs may reach the network: the sandbox is set up and internet access is on.
async fn online(state: &AppState, scope: bragnan_db::Scope) -> Result<bool, Error> {
    let sandbox = programs_sandbox(state, scope).await?;
    Ok(sandbox.is_some_and(|s| s.internet()))
}

/// Adds a server that runs as a program: started in the sandbox, its tools listed, then stopped.
async fn create_program(
    state: &AppState,
    ctx: &AuthContext,
    body: &NewServer,
    command: &[String],
) -> ApiResult<(StatusCode, Json<McpServerDto>)> {
    let Some(sandbox) = programs_sandbox(state, ctx.scope()).await? else {
        return Err(Error::field("command", "no_sandbox").into());
    };
    let env = body.env.clone().unwrap_or_default();
    let network = body.network.unwrap_or(false);
    if network && !sandbox.internet() {
        return Err(Error::field("network", "not_allowed").into());
    }
    let new = NewStdio {
        name: &body.name,
        command,
        env: &env,
        network,
    };
    servers::validate_stdio(&new)?;
    limit(state, ctx)?;
    let (info, tools) = client::check_stdio(StdioTarget {
        sandbox: Some(&sandbox),
        command,
        env: env.clone(),
        network,
        allow: sites(state, ctx.scope(), network).await?,
        known: None,
    })
    .await
    .map_err(|f| Error::field("command", f.code()))?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let server = servers::create_stdio(&mut tx, &state.envelope, ctx.scope(), new, &info, &tools).await?;
    tx.commit().await.map_err(db_err)?;
    Ok((StatusCode::CREATED, Json(dto(server))))
}

#[derive(Deserialize, ToSchema)]
#[schema(as = McpServerUpdate)]
pub struct ServerPatch {
    pub name: Option<String>,
    pub enabled: Option<bool>,
    /// A new token; `null` removes it. Checked against the server before it is kept.
    #[serde(default, deserialize_with = "present")]
    #[schema(value_type = Option<String>)]
    pub token: Option<Option<String>>,
    /// Tools (server names) the agent must not use.
    pub disabled_tools: Option<Vec<String>>,
    /// A program's whole environment, replacing the current one (`stdio`). Checked by starting
    /// the program before it is kept.
    pub env: Option<BTreeMap<String, String>>,
    /// Whether a program may reach the network (`stdio`).
    pub network: Option<bool>,
}

#[utoipa::path(patch, operation_id = "updateMcpServer", path = "/api/v1/mcp/servers/{id}", tag = "mcp",
    params(("id" = Uuid, Path)), request_body = ServerPatch,
    responses((status = 200, body = McpServerDto), (status = 404, body = Problem), (status = 422, body = Problem)))]
pub async fn update(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(body): Json<ServerPatch>,
) -> ApiResult<Json<McpServerDto>> {
    let token = body
        .token
        .map(|t| t.map(|t| t.trim().to_owned()).filter(|t| !t.is_empty()));
    // A new token must work before it replaces the old one.
    if let Some(Some(t)) = &token {
        limit(&state, &ctx)?;
        let mut tx = state.db.scoped(ctx.scope()).await?;
        let current = servers::get(&mut tx, id).await?;
        tx.commit().await.map_err(db_err)?;
        if current.proposal.is_some() {
            return Err(servers::not_approved().into());
        }
        if current.oauth_connection_id.is_some() {
            return Err(Error::field("token", "oauth").into());
        }
        let Some(url) = current.url.as_deref() else {
            return Err(Error::field("token", "invalid").into());
        };
        if current.is_agent() {
            agents_on(&state)?;
        }
        let target = Target {
            url,
            token: Some(t),
            private_origins: &state.cfg.mcp_private,
            known: None,
        };
        servers::reach(current.is_agent(), target)
            .await
            .map_err(|f| Error::field("token", f.code()))?;
    }
    if body.network == Some(true) && !online(&state, ctx.scope()).await? {
        return Err(Error::field("network", "not_allowed").into());
    }
    // So must a program's new environment.
    if let Some(env) = &body.env {
        limit(&state, &ctx)?;
        let mut tx = state.db.scoped(ctx.scope()).await?;
        let current = servers::get(&mut tx, id).await?;
        tx.commit().await.map_err(db_err)?;
        let Some(command) = current.command.as_deref() else {
            return Err(Error::field("env", "invalid").into());
        };
        servers::validate_stdio(&NewStdio {
            name: &current.name,
            command,
            env,
            network: false,
        })?;
        let sandbox = programs_sandbox(&state, ctx.scope()).await?;
        client::check_stdio(StdioTarget {
            sandbox: sandbox.as_ref(),
            command,
            env: env.clone(),
            network: body.network.unwrap_or(current.network),
            allow: sites(&state, ctx.scope(), body.network.unwrap_or(current.network)).await?,
            known: None,
        })
        .await
        .map_err(|f| Error::field("env", f.code()))?;
    }
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let server = servers::update(
        &mut tx,
        &state.envelope,
        ctx.scope(),
        "user",
        id,
        Update {
            name: body.name,
            enabled: body.enabled,
            token,
            env: body.env,
            network: body.network,
            disabled_tools: body.disabled_tools,
        },
    )
    .await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(dto(server)))
}

#[utoipa::path(post, operation_id = "checkMcpServer", path = "/api/v1/mcp/servers/{id}/check", tag = "mcp",
    params(("id" = Uuid, Path)),
    responses((status = 200, body = McpServerDto), (status = 404, body = Problem), (status = 429, body = Problem)))]
pub async fn check(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<McpServerDto>> {
    limit(&state, &ctx)?;
    let scope = ctx.scope();
    Ok(Json(dto(run_check(&state, scope, id).await?)))
}

/// Checks a server with its current sign-in and records what it found.
async fn run_check(state: &AppState, scope: bragnan_db::Scope, id: Uuid) -> Result<Server, Error> {
    let mut tx = state.db.scoped(scope).await?;
    let current = servers::get(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    // Nothing is sent to a server before the person approved it.
    if current.proposal.is_some() {
        return Err(servers::not_approved());
    }
    if current.is_agent() {
        agents_on(state)?;
    }
    let (outcome, offered) = if let Some(command) = current.command.as_deref() {
        let env = servers::environment(&state.db, &state.envelope, scope, id).await?;
        let sandbox = programs_sandbox(state, scope).await?;
        let started = client::check_stdio(StdioTarget {
            sandbox: sandbox.as_ref(),
            command,
            env,
            network: current.network,
            allow: sites(state, scope, current.network).await?,
            known: None,
        })
        .await;
        (started, false)
    } else {
        servers::check_address(
            &state.db,
            &state.envelope,
            &state.oauth,
            scope,
            &current,
            &state.cfg.mcp_private,
        )
        .await?
    };
    let mut tx = state.db.scoped(scope).await?;
    if outcome.is_ok() {
        servers::offer_sign_in(&mut tx, id, offered).await?;
    }
    let server = match &outcome {
        Ok((info, tools)) => servers::record_check(&mut tx, id, Ok((info, tools))).await?,
        Err(f) => servers::record_check(&mut tx, id, Err(f)).await?,
    };
    tx.commit().await.map_err(db_err)?;
    Ok(server)
}

#[derive(Serialize, ToSchema)]
#[schema(as = McpEvents)]
pub struct EventsDto {
    /// Whether the service says what happens in it. A program never does: it only runs while it is used.
    pub tells: bool,
    pub events: Vec<EventInfo>,
}

/// What can happen in a connected service, for an automation to start from (ADR-0166). The service is asked now.
#[utoipa::path(get, operation_id = "listMcpEvents", path = "/api/v1/mcp/servers/{id}/events", tag = "mcp",
    params(("id" = Uuid, Path)),
    responses((status = 200, body = EventsDto), (status = 404, body = Problem), (status = 503, body = Problem)))]
pub async fn events(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<EventsDto>> {
    let access = McpAccess {
        private_origins: std::sync::Arc::new(state.cfg.mcp_private.clone()),
        oauth: state.oauth.clone(),
        ..Default::default()
    };
    let all = service_events::list(&state.db, &state.envelope, &access, ctx.scope(), id).await?;
    Ok(Json(EventsDto {
        tells: all.is_some(),
        events: all.unwrap_or_default(),
    }))
}

#[derive(Serialize, ToSchema)]
#[schema(as = McpSignIn)]
pub struct SignInDto {
    pub server: McpServerDto,
    /// Where to send the browser.
    pub url: String,
}

/// Discovers the server's authorization server, registers Bragnan there and starts a sign-in.
async fn begin_sign_in(state: &AppState, scope: bragnan_db::Scope, server: &Server) -> Result<String, Error> {
    let url = server
        .url
        .as_deref()
        .filter(|_| !server.is_agent())
        .ok_or_else(|| Error::field("url", "invalid"))?;
    let found = bragnan_oauth::discovery::discover(&state.oauth, url)
        .await
        .map_err(|f| f.into_field("url"))?;
    let client = bragnan_oauth::discovery::register(&state.oauth, &found)
        .await
        .map_err(|f| f.into_field("url"))?;
    bragnan_oauth::flow::begin(
        &state.db,
        &state.envelope,
        &state.oauth,
        scope,
        bragnan_oauth::flow::Start {
            provider: bragnan_oauth::Provider::Mcp,
            purpose: bragnan_oauth::Purpose::Mcp,
            target_id: Some(server.id),
            connection_id: server.oauth_connection_id,
            extra: json!({}),
            login_hint: None,
        },
        Some(bragnan_oauth::flow::Own::Mcp(bragnan_oauth::flow::McpSignIn {
            server: found,
            client,
            name: server.name.clone(),
        })),
    )
    .await
}

#[derive(Deserialize, ToSchema)]
#[schema(as = McpSignInInput)]
pub struct SignInBody {
    pub name: String,
    /// The server's Streamable HTTP endpoint.
    pub url: String,
}

#[utoipa::path(post, operation_id = "signInMcpServer", path = "/api/v1/mcp/servers/sign-in", tag = "mcp",
    request_body = SignInBody,
    responses((status = 201, body = SignInDto, description = "Saved without tools until the sign-in completes"),
        (status = 422, body = Problem), (status = 429, body = Problem)))]
pub async fn sign_in(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(body): Json<SignInBody>,
) -> ApiResult<(StatusCode, Json<SignInDto>)> {
    servers::validate(&New {
        name: &body.name,
        url: &body.url,
        token: None,
        agent: false,
    })?;
    limit(&state, &ctx)?;
    let scope = ctx.scope();
    // Checked before anything is saved: the server must announce how to sign in.
    bragnan_oauth::discovery::discover(&state.oauth, &body.url)
        .await
        .map_err(|f| f.into_field("url"))?;
    let mut tx = state.db.scoped(scope).await?;
    let server = servers::create_for_sign_in(&mut tx, scope, &body.name, &body.url).await?;
    tx.commit().await.map_err(db_err)?;
    match begin_sign_in(&state, scope, &server).await {
        Ok(url) => Ok((
            StatusCode::CREATED,
            Json(SignInDto {
                server: dto(server),
                url,
            }),
        )),
        Err(e) => {
            let mut tx = state.db.scoped(scope).await?;
            servers::delete(&mut tx, scope, "user", server.id).await?;
            tx.commit().await.map_err(db_err)?;
            Err(e.into())
        }
    }
}

#[utoipa::path(post, operation_id = "signInMcpServerAgain", path = "/api/v1/mcp/servers/{id}/sign-in", tag = "mcp",
    params(("id" = Uuid, Path)),
    responses((status = 201, body = crate::routes::oauth::StartDto, description = "Where to send the browser"),
        (status = 404, body = Problem), (status = 422, body = Problem), (status = 429, body = Problem)))]
pub async fn sign_in_again(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<(StatusCode, Json<crate::routes::oauth::StartDto>)> {
    limit(&state, &ctx)?;
    let scope = ctx.scope();
    let mut tx = state.db.scoped(scope).await?;
    let server = servers::get(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    let url = begin_sign_in(&state, scope, &server).await?;
    Ok(crate::routes::oauth::started(url))
}

/// After the sign-in at an MCP server's authorization server: the server uses the connection
/// from now on, and is checked with it (its first tools are taken then).
pub(crate) async fn finish_sign_in(
    state: &AppState,
    scope: bragnan_db::Scope,
    c: &bragnan_oauth::flow::Completed,
) -> Result<(), String> {
    let Some(id) = c.target_id else {
        return Err("expired".into());
    };
    let linked: Result<(), Error> = async {
        let mut tx = state.db.scoped(scope).await?;
        servers::use_oauth(&mut tx, scope, id, c.connection_id).await?;
        bragnan_notify::follow::settled(&mut tx, &servers::told(id)).await?;
        tx.commit().await.map_err(db_err)
    }
    .await;
    if linked.is_err() {
        // The server was removed meanwhile.
        crate::routes::oauth::drop_connection(state, scope, c.connection_id).await;
        return Err("expired".into());
    }
    match run_check(state, scope, id).await {
        Ok(s) if s.status == "ok" || s.status == "review" => Ok(()),
        Ok(s) => Err(s.status),
        Err(_) => Err("unreachable".into()),
    }
}

#[derive(Deserialize, ToSchema)]
#[schema(as = McpServerApproval)]
pub struct ApproveBody {
    /// Sent to the server as `Authorization: Bearer …`, for one that asks for a token.
    pub token: Option<String>,
}

/// Connects a server the assistant proposed: reached now for the first time, then kept with its tools. One
/// that asks to sign in answers `sign_in_required` (field `url`): the sign-in approves it.
#[utoipa::path(post, operation_id = "approveMcpServer", path = "/api/v1/mcp/servers/{id}/approve", tag = "mcp",
    params(("id" = Uuid, Path)), request_body = ApproveBody,
    responses((status = 200, body = McpServerDto), (status = 404, body = Problem), (status = 409, body = Problem),
        (status = 422, body = Problem), (status = 429, body = Problem)))]
pub async fn approve(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(body): Json<ApproveBody>,
) -> ApiResult<Json<McpServerDto>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let proposed = servers::get(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    let (Some(_), Some(url)) = (&proposed.proposal, proposed.url.as_deref()) else {
        return Err(servers::decided().into());
    };
    let token = body.token.as_deref().map(str::trim).filter(|t| !t.is_empty());
    servers::validate(&New {
        name: &proposed.name,
        url,
        token,
        agent: false,
    })?;
    limit(&state, &ctx)?;
    let (info, tools, offered) = first_check(&state, url, token).await?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    servers::approve(&mut tx, &state.envelope, ctx.scope(), id, token, &info, &tools).await?;
    servers::offer_sign_in(&mut tx, id, offered).await?;
    let server = servers::get(&mut tx, id).await?;
    bragnan_notify::follow::settled(&mut tx, &servers::told(id)).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(dto(server)))
}

#[utoipa::path(post, operation_id = "acceptMcpTools", path = "/api/v1/mcp/servers/{id}/accept", tag = "mcp",
    params(("id" = Uuid, Path)),
    responses((status = 200, body = McpServerDto), (status = 404, body = Problem), (status = 409, body = Problem)))]
pub async fn accept(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<McpServerDto>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let server = servers::accept(&mut tx, ctx.scope(), id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(dto(server)))
}

#[utoipa::path(delete, operation_id = "deleteMcpServer", path = "/api/v1/mcp/servers/{id}", tag = "mcp",
    params(("id" = Uuid, Path)), responses((status = 204), (status = 404, body = Problem)))]
pub async fn delete(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let connection = servers::get(&mut tx, id).await?.oauth_connection_id;
    servers::delete(&mut tx, ctx.scope(), "user", id).await?;
    // Declining a server the assistant proposed is removing it: nothing is asked any more.
    bragnan_notify::follow::settled(&mut tx, &servers::told(id)).await?;
    tx.commit().await.map_err(db_err)?;
    // Its sign-in is of no use any more: revoked at the service when it can.
    if let Some(c) = connection {
        crate::routes::oauth::drop_connection(&state, ctx.scope(), c).await;
    }
    Ok(StatusCode::NO_CONTENT)
}

// ── Bragnan's MCP endpoint ─────────────────────────────────────────────────────────────────────

/// A program calling the MCP endpoint: an API token (read-only or full) or a device's bearer
/// session. Cookies are not accepted, so a web page cannot use the endpoint on someone's behalf.
pub struct Caller(pub AuthContext, pub Access);

impl FromRequestParts<AppState> for Caller {
    type Rejection = Response;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, Self::Rejection> {
        let unauthenticated = || {
            (
                StatusCode::UNAUTHORIZED,
                [(header::WWW_AUTHENTICATE, "Bearer")],
                Json(json!({ "error": "An API token is required (Authorization: Bearer bgk_…)." })),
            )
                .into_response()
        };
        let Some(bearer) = parts
            .headers
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer "))
            .map(str::trim)
        else {
            return Err(unauthenticated());
        };
        let found = if bearer.starts_with(api_tokens::PREFIX) {
            api_tokens::authenticate(&state.db, bearer).await.map(|r| {
                r.map(|(ctx, access)| {
                    let a = match access {
                        api_tokens::Access::Read => Access::Read,
                        api_tokens::Access::Full => Access::Full,
                    };
                    (ctx, a)
                })
            })
        } else {
            bragnan_identity::session::authenticate(&state.db, bearer)
                .await
                .map(|r| r.map(|ctx| (ctx, Access::Full)))
        };
        match found {
            Ok(Some((ctx, access))) => {
                match crate::access::needs(&parts.method, ENDPOINT).check(ctx.capabilities) {
                    Ok(()) => Ok(Caller(ctx, access)),
                    Err(e) => Err(crate::error::ApiError::from(e).into_response()),
                }
            }
            Ok(None) => Err(unauthenticated()),
            Err(e) => Err(crate::error::ApiError::from(e).into_response()),
        }
    }
}

fn rpc(status: StatusCode, body: Value) -> Response {
    (status, Json(body)).into_response()
}

/// Requests from other web pages are refused (DNS rebinding): an `Origin`, when sent, must be
/// this instance's.
fn origin_allowed(state: &AppState, headers: &HeaderMap) -> bool {
    let Some(origin) = headers.get(header::ORIGIN).and_then(|v| v.to_str().ok()) else {
        return true;
    };
    url::Url::parse(&state.cfg.public_url)
        .map(|u| u.origin().ascii_serialization() == origin)
        .unwrap_or(false)
}

/// How long another program may keep the list of tools: what a person allows changes it.
const TOOLS_TTL_MS: u64 = 60_000;
const INSTRUCTIONS: &str = "Tools of the person's Bragnan assistant. Only tools they allow without asking are \
                            listed; every call appears in their Activity.";

fn itself() -> Value {
    json!({ "name": "Bragnan", "version": env!("CARGO_PKG_VERSION") })
}

/// Checks a request of the revisions without a handshake (ADR-0164): what its headers say is what it says
/// itself. The answer to give when it is not.
fn refused_modern(headers: &HeaderMap, id: &Value, method: &str, params: &Value) -> Option<Response> {
    let bad = |body: Value| Some(rpc(StatusCode::BAD_REQUEST, body));
    let header = |name: &str| headers.get(name).and_then(|v| v.to_str().ok()).map(str::trim);
    let declared = modern::declared(params);
    let version = header("mcp-protocol-version");
    if let Some(asked) = declared.or(version).filter(|v| !modern::is_modern(v)) {
        let mut e = protocol::error(id, modern::UNSUPPORTED_VERSION, "Unsupported protocol version");
        let supported: Vec<&str> = modern::MODERN.iter().chain(PROTOCOL_VERSIONS).copied().collect();
        e["error"]["data"] = json!({ "supported": supported, "requested": asked });
        return bad(e);
    }
    let mismatch = |name: &str| {
        let words = format!("The header {name} is missing or does not match the request.");
        bad(protocol::error(id, modern::HEADER_MISMATCH, &words))
    };
    if version.is_none() || version != declared {
        return mismatch("MCP-Protocol-Version");
    }
    if header("mcp-method") != Some(method) {
        return mismatch("Mcp-Method");
    }
    if method == "tools/call"
        && header("mcp-name").and_then(modern::header_text).as_deref() != params["name"].as_str()
    {
        return mismatch("Mcp-Name");
    }
    if !modern::has_capabilities(params) {
        return bad(protocol::error(
            id,
            -32602,
            "The capabilities of the client are required.",
        ));
    }
    None
}

/// Bragnan's MCP endpoint (JSON-RPC over Streamable HTTP; JSON responses, no sessions). A client of the
/// revision 2026-07-28 says its version with each request; an older one starts with `initialize`.
#[utoipa::path(post, operation_id = "mcpEndpoint", path = "/api/v1/mcp", tag = "mcp",
    request_body(content = Object, description = "A JSON-RPC 2.0 message (MCP)"),
    responses((status = 200, description = "A JSON-RPC response"), (status = 202, description = "A notification was received"),
              (status = 401, description = "An API token is required"), (status = 403, description = "Origin refused")))]
pub async fn endpoint(
    State(state): State<AppState>,
    Caller(ctx, access): Caller,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    if !origin_allowed(&state, &headers) {
        return rpc(
            StatusCode::FORBIDDEN,
            json!({ "error": "This origin is not allowed." }),
        );
    }
    if body.len() > MAX_MESSAGE {
        return rpc(
            StatusCode::PAYLOAD_TOO_LARGE,
            protocol::error(&Value::Null, -32600, "The message is too large."),
        );
    }
    let Ok(msg) = serde_json::from_slice::<Value>(&body) else {
        return rpc(
            StatusCode::BAD_REQUEST,
            protocol::error(&Value::Null, -32700, "Parse error"),
        );
    };
    if msg.is_array() {
        return rpc(
            StatusCode::BAD_REQUEST,
            protocol::error(&Value::Null, -32600, "Batches are not supported."),
        );
    }
    let Some(id) = msg.get("id").filter(|i| i.is_string() || i.is_number()).cloned() else {
        // Notifications and responses need no answer.
        return StatusCode::ACCEPTED.into_response();
    };
    let Some(method) = msg["method"].as_str() else {
        return rpc(
            StatusCode::BAD_REQUEST,
            protocol::error(&id, -32600, "Invalid request"),
        );
    };
    let params = msg.get("params").cloned().unwrap_or_else(|| json!({}));
    let scope = ctx.scope();
    let older = headers
        .get("mcp-protocol-version")
        .and_then(|v| v.to_str().ok())
        .is_none_or(|v| PROTOCOL_VERSIONS.contains(&v.trim()));
    let modern = modern::declared(&params).is_some() || !older;
    if modern && let Some(refused) = refused_modern(&headers, &id, method, &params) {
        return refused;
    }
    let mut reply = match method {
        "server/discover" if modern => protocol::result(
            &id,
            json!({
                "supportedVersions": modern::MODERN.iter().chain(PROTOCOL_VERSIONS).collect::<Vec<_>>(),
                "capabilities": { "tools": {} },
                "instructions": INSTRUCTIONS,
                "ttlMs": 3_600_000,
                "cacheScope": "public"
            }),
        ),
        "initialize" if !modern => {
            let asked = params["protocolVersion"].as_str().unwrap_or_default();
            let version = if PROTOCOL_VERSIONS.contains(&asked) {
                asked
            } else {
                PROTOCOL_VERSIONS[0]
            };
            protocol::result(
                &id,
                json!({
                    "protocolVersion": version,
                    "capabilities": { "tools": { "listChanged": false } },
                    "serverInfo": itself(),
                    "instructions": INSTRUCTIONS
                }),
            )
        }
        "ping" if !modern => protocol::result(&id, json!({})),
        "tools/list" => match registry(&state, &ctx).await {
            Ok(reg) => match mcp_server::tools(&state.db, scope, &reg, access).await {
                Ok(defs) => {
                    let tools: Vec<Value> = defs
                        .iter()
                        .map(|d| {
                            let read = d.effect == bragnan_agent::tools::Effect::Read;
                            json!({
                                "name": d.name, "title": d.title, "description": d.description,
                                "inputSchema": d.parameters,
                                "annotations": { "title": d.title, "readOnlyHint": read,
                                                 "destructiveHint": false,
                                                 "openWorldHint": d.effect == bragnan_agent::tools::Effect::External }
                            })
                        })
                        .collect();
                    let mut listed = json!({ "tools": tools });
                    if modern {
                        listed["ttlMs"] = json!(TOOLS_TTL_MS);
                        listed["cacheScope"] = json!("private");
                    }
                    protocol::result(&id, listed)
                }
                Err(e) => internal(&id, &e),
            },
            Err(e) => internal(&id, &e),
        },
        "tools/call" => {
            let Some(name) = params["name"].as_str() else {
                return rpc(
                    StatusCode::OK,
                    protocol::error(&id, -32602, "A tool name is required."),
                );
            };
            let args = match params.get("arguments") {
                None | Some(Value::Null) => json!({}),
                Some(a) => a.clone(),
            };
            let reg = match registry(&state, &ctx).await {
                Ok(r) => r,
                Err(e) => return rpc(StatusCode::OK, internal(&id, &e)),
            };
            let embedder = state.embedders.for_search(&state.db, scope).await;
            match mcp_server::call(
                &state.db,
                &state.envelope,
                embedder,
                &reg,
                scope,
                access,
                name,
                args,
            )
            .await
            {
                Ok(r) => {
                    let _ = record(&state, &ctx, name, &r).await;
                    protocol::result(
                        &id,
                        json!({ "content": [{ "type": "text", "text": r.text }], "isError": r.is_error }),
                    )
                }
                Err(e) if e.kind == ErrorKind::NotFound => protocol::error(&id, -32602, &e.message),
                Err(e) => internal(&id, &e),
            }
        }
        _ => {
            let status = if modern {
                StatusCode::NOT_FOUND
            } else {
                StatusCode::OK
            };
            return rpc(status, protocol::error(&id, -32601, "Method not found"));
        }
    };
    if modern && let Some(result) = reply.get_mut("result") {
        result["resultType"] = json!("complete");
        result["_meta"] = json!({ modern::SERVER: itself() });
    }
    rpc(StatusCode::OK, reply)
}

fn internal(id: &Value, e: &Error) -> Value {
    tracing::warn!(error = %e, "MCP request failed");
    protocol::error(id, -32603, "Internal error")
}

/// The person's tools: built-in, email and their apps' (never another MCP server's).
async fn registry(state: &AppState, ctx: &AuthContext) -> Result<bragnan_agent::tools::Registry, Error> {
    let runtime = state.app_runtime()?;
    let host = std::sync::Arc::new(bragnan_agent::tools::apps::AppHost {
        runtime: runtime.clone(),
        data_dir: state.cfg.apps.data_dir.clone(),
    });
    let all = bragnan_agent::tools::apps::registry_for(&state.db, ctx.scope(), &state.tools, &host).await;
    Ok(all.with_own_checks(runtime).for_role(ctx.capabilities))
}

async fn record(
    state: &AppState,
    ctx: &AuthContext,
    tool: &str,
    r: &mcp_server::CallResult,
) -> Result<(), Error> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    audit(
        &mut tx,
        AuditEntry {
            tenant_id: Some(ctx.tenant_id),
            actor_type: "user",
            actor_id: Some(ctx.user_id),
            target_type: Some("tool"),
            target_id: Some(tool.to_owned()),
            metadata: json!({ "run_id": r.run_id, "via": "mcp" }),
            ..AuditEntry::new("mcp.tool.called", if r.is_error { "failure" } else { "success" })
        },
    )
    .await?;
    tx.commit().await.map_err(db_err)
}

/// GET (a server-to-client stream) and DELETE (sessions) are not offered.
pub async fn not_allowed() -> Response {
    (StatusCode::METHOD_NOT_ALLOWED, [(header::ALLOW, "POST")]).into_response()
}
