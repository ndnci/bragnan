//! Tools, permissions, approvals and kill switches (ADR-0009).
//!
//! Every write here comes from the signed-in user. The agent has no route to these endpoints and no
//! tool that reaches them, so it can never widen its own permissions.

use axum::{
    Json,
    extract::{Path, State},
};
use bragnan_agent::tools::needs;
use bragnan_agent::{
    approvals::{self, Approval, Remember},
    autonomy::{self, Autonomy},
    policy::{self, Origin, Rule},
    tools::ToolDef,
};
use bragnan_core::Error;
use bragnan_db::db_err;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    auth::Authed,
    error::{ApiResult, Problem},
    state::AppState,
};

fn rfc3339(t: time::OffsetDateTime) -> String {
    t.format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_default()
}

#[derive(Serialize, ToSchema)]
pub struct ToolDto {
    pub name: String,
    pub title: String,
    pub description: String,
    /// `read`, `write` or `external`.
    pub effect: String,
    /// `low`, `sensitive` or `critical`.
    pub risk: String,
    /// The user's rule, if any: `allow`, `ask` or `deny`.
    pub rule: Option<String>,
    /// `user` (set in Settings) or `approval` (remembered from an answer).
    pub rule_origin: Option<String>,
    #[schema(format = DateTime)]
    pub rule_expires_at: Option<String>,
    /// What happens on the next call: `allow`, `ask` or `deny`.
    pub effective: String,
    /// False for critical tools: they ask every time.
    pub can_allow: bool,
}

#[derive(Serialize, ToSchema)]
pub struct ToolsDto {
    pub tools: Vec<ToolDto>,
    /// The user's kill switch is on: the agent does nothing until it is turned off.
    pub halted: bool,
    /// An administrator paused every agent on this instance.
    pub instance_halted: bool,
    /// The assistant of this person acts without asking, except for what stays on the list of the
    /// instance and for their own rules (ADR-0097).
    pub free: bool,
}

fn effect_str(def: &ToolDef) -> String {
    serde_json::to_value(def.effect)
        .ok()
        .and_then(|v| v.as_str().map(str::to_string))
        .unwrap_or_default()
}

fn tool_dto(def: &ToolDef, rule: Option<&policy::PolicyRow>, autonomy: &Autonomy) -> ToolDto {
    let parsed = rule.and_then(|r| Rule::parse(&r.decision));
    ToolDto {
        name: def.name.into(),
        title: def.title.into(),
        description: def.description.into(),
        effect: effect_str(def),
        risk: def.risk.as_str().into(),
        rule: rule.map(|r| r.decision.clone()),
        rule_origin: rule.map(|r| r.origin.clone()),
        rule_expires_at: rule.and_then(|r| r.expires_at).map(rfc3339),
        effective: policy::effective(parsed, def, autonomy::stake(def, None), autonomy)
            .as_str()
            .into(),
        can_allow: def.risk != bragnan_agent::tools::Risk::Critical,
    }
}

async fn tools_view(
    state: &AppState,
    ctx: &bragnan_identity::session::AuthContext,
) -> Result<ToolsDto, Error> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let rules = policy::list(&mut tx).await?;
    let halted = policy::agent_halted(&mut tx, ctx.scope()).await?;
    let instance_halted = policy::instance_halted(&mut tx).await?;
    let role = bragnan_db::capabilities(&mut tx).await?;
    let autonomy = autonomy::mine(&mut tx).await?;
    tx.commit().await.map_err(db_err)?;
    let apps = bragnan_agent::tools::apps::tool_defs(&state.db, ctx.scope()).await?;
    // Tools of sandbox features that are off (ADR-0045), or that the role of the person does not
    // allow (ADR-0096), are not listed.
    let off = super::sandbox::features_on(state, ctx.scope()).await?.off_tools();
    let tools = state
        .tools
        .defs()
        .filter(|d| !d.internal && !off.contains(&d.name) && needs::missing(d.name, role).is_none())
        .chain(apps.iter())
        .map(|d| tool_dto(d, rules.iter().find(|r| r.tool == d.name), &autonomy))
        .collect();
    Ok(ToolsDto {
        tools,
        halted,
        instance_halted,
        free: autonomy.free,
    })
}

#[utoipa::path(get, operation_id = "listTools", path = "/api/v1/tools", tag = "agent",
    responses((status = 200, body = ToolsDto), (status = 401, body = Problem)))]
pub async fn list_tools(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<Json<ToolsDto>> {
    Ok(Json(tools_view(&state, &ctx).await?))
}

/// A built-in tool, or one of the user's app tools.
async fn find_tool(
    state: &AppState,
    ctx: &bragnan_identity::session::AuthContext,
    name: &str,
) -> Result<ToolDef, Error> {
    if let Some(t) = state.tools.get(name) {
        return Some(t.def().clone())
            .filter(|d| !d.internal)
            .ok_or_else(Error::not_found);
    }
    bragnan_agent::tools::apps::tool_defs(&state.db, ctx.scope())
        .await?
        .into_iter()
        .find(|d| d.name == name)
        .ok_or_else(Error::not_found)
}

#[derive(Deserialize, ToSchema)]
pub struct SetToolPolicyRequest {
    /// `allow`, `ask` or `deny`. `allow` is refused for critical tools.
    pub decision: String,
}

#[utoipa::path(put, operation_id = "setToolPolicy", path = "/api/v1/tools/{name}/policy", tag = "agent",
    params(("name" = String, Path)), request_body = SetToolPolicyRequest,
    responses((status = 200, body = ToolsDto), (status = 404, body = Problem), (status = 422, body = Problem)))]
pub async fn set_policy(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(name): Path<String>,
    Json(req): Json<SetToolPolicyRequest>,
) -> ApiResult<Json<ToolsDto>> {
    let def = &find_tool(&state, &ctx, &name).await?;
    let rule = Rule::parse(&req.decision).ok_or_else(|| Error::field("decision", "invalid"))?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    policy::set(&mut tx, ctx.scope(), def, rule, Origin::User, None).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(tools_view(&state, &ctx).await?))
}

#[utoipa::path(delete, operation_id = "resetToolPolicy", path = "/api/v1/tools/{name}/policy", tag = "agent",
    params(("name" = String, Path)),
    responses((status = 200, body = ToolsDto), (status = 404, body = Problem)))]
pub async fn reset_policy(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(name): Path<String>,
) -> ApiResult<Json<ToolsDto>> {
    let def = &find_tool(&state, &ctx, &name).await?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    policy::reset(&mut tx, def.name).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(tools_view(&state, &ctx).await?))
}

#[derive(Deserialize, ToSchema)]
pub struct HaltRequest {
    /// True stops the agent at once (and every active request); false turns it back on.
    pub halted: bool,
}

#[utoipa::path(put, operation_id = "setAgentHalted", path = "/api/v1/agent/halt", tag = "agent",
    request_body = HaltRequest,
    responses((status = 200, body = ToolsDto), (status = 401, body = Problem)))]
pub async fn set_agent_halted(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<HaltRequest>,
) -> ApiResult<Json<ToolsDto>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let stopped = policy::set_agent_halted(&mut tx, ctx.scope(), req.halted).await?;
    tx.commit().await.map_err(db_err)?;
    tracing::info!(halted = req.halted, stopped, "agent kill switch changed");
    Ok(Json(tools_view(&state, &ctx).await?))
}

#[utoipa::path(put, operation_id = "setInstanceAgentsHalted", path = "/api/v1/admin/agents/halt", tag = "agent",
    request_body = HaltRequest,
    responses((status = 200, body = ToolsDto), (status = 403, body = Problem)))]
pub async fn set_instance_halted(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<HaltRequest>,
) -> ApiResult<Json<ToolsDto>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    policy::set_instance_halted(&mut tx, req.halted).await?;
    tx.commit().await.map_err(db_err)?;
    tracing::warn!(halted = req.halted, "instance-wide agent kill switch changed");
    Ok(Json(tools_view(&state, &ctx).await?))
}

#[derive(Serialize, ToSchema)]
pub struct ApprovalDto {
    pub id: Uuid,
    pub run_id: Uuid,
    pub tool: String,
    pub title: String,
    /// `low`, `sensitive` or `critical`.
    pub risk: String,
    /// Readable description of the call (secrets redacted).
    pub summary: String,
    /// Arguments of the call (secrets redacted).
    pub arguments: serde_json::Value,
    /// `pending`, `approved`, `denied`, `expired` or `cancelled`.
    pub status: String,
    /// `once`, `site`, `day` or `always` once answered.
    pub remember: Option<String>,
    /// False when the answer counts for this call only: critical tools, and what is asked because of
    /// what the request read.
    pub can_remember: bool,
    /// `outside_content` when asked because the request had read outside content (a web page, an
    /// email, another service's answer) before this outgoing action, though the person's rules
    /// would have let it run; `unknown_address` when, after such content, it wants to open an address
    /// that nobody gave it; absent when the tool's own rule asked.
    pub reason: Option<String>,
    /// The site of that address, for `unknown_address`: `remember: "site"` accepts it for the rest of the
    /// request.
    pub site: Option<String>,
    #[schema(format = DateTime)]
    pub expires_at: String,
    #[schema(format = DateTime)]
    pub decided_at: Option<String>,
    #[schema(format = DateTime)]
    pub created_at: String,
}

fn approval_dto(state: &AppState, a: Approval) -> ApprovalDto {
    let title = state
        .tools
        .get(&a.tool)
        .map(|t| t.def().title.to_string())
        .unwrap_or_else(|| a.tool.clone());
    ApprovalDto {
        id: a.id,
        run_id: a.run_id,
        title,
        can_remember: a.can_remember(),
        tool: a.tool,
        risk: a.risk,
        summary: a.summary,
        arguments: a.arguments,
        status: a.status,
        remember: a.remember,
        reason: a.reason,
        site: a.site,
        expires_at: rfc3339(a.expires_at),
        decided_at: a.decided_at.map(rfc3339),
        created_at: rfc3339(a.created_at),
    }
}

#[utoipa::path(get, operation_id = "listPendingApprovals", path = "/api/v1/approvals", tag = "agent",
    responses((status = 200, body = Vec<ApprovalDto>), (status = 401, body = Problem)))]
pub async fn list_approvals(
    State(state): State<AppState>,
    Authed(ctx): Authed,
) -> ApiResult<Json<Vec<ApprovalDto>>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let rows = approvals::list_pending(&mut tx).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(rows.into_iter().map(|a| approval_dto(&state, a)).collect()))
}

#[derive(Deserialize, ToSchema)]
pub struct DecideApprovalRequest {
    pub approve: bool,
    /// `once` (default), `day` or `always`; `site` for an approval with a site. Only `once` is accepted
    /// for critical tools.
    pub remember: Option<String>,
}

#[utoipa::path(post, operation_id = "decideApproval", path = "/api/v1/approvals/{id}/decide", tag = "agent",
    params(("id" = Uuid, Path)), request_body = DecideApprovalRequest,
    responses((status = 200, body = ApprovalDto), (status = 404, body = Problem), (status = 409, body = Problem), (status = 422, body = Problem)))]
pub async fn decide_approval(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<DecideApprovalRequest>,
) -> ApiResult<Json<ApprovalDto>> {
    let remember = match req.remember.as_deref().unwrap_or("once") {
        "once" => Remember::Once,
        "site" => Remember::Site,
        "day" => Remember::Day,
        "always" => Remember::Always,
        _ => return Err(Error::field("remember", "invalid").into()),
    };
    // The tool definition is looked up from the approval itself, never from the request.
    let tool = {
        let mut tx = state.db.scoped(ctx.scope()).await?;
        let tool: Option<String> = bragnan_db::sqlx::query_scalar("SELECT tool FROM approvals WHERE id = $1")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(db_err)?;
        tool.ok_or_else(Error::not_found)?
    };
    let def = state.tools.get(&tool).map(|t| t.def());
    let a = approvals::decide(&state.db, ctx.scope(), id, req.approve, remember, def).await?;
    Ok(Json(approval_dto(&state, a)))
}
