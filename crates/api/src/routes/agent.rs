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
    approvals::{self, Answer, Approval, Remember},
    autonomy::{self, Autonomy},
    grants::{self, Kind, Lasting},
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

/// Something allowed by an answer, for longer than its request (ADR-0117).
#[derive(Serialize, ToSchema)]
pub struct ToolGrantDto {
    pub id: Uuid,
    /// `addresses` (opening an address nobody gave), `tool`, `service` (everything of a connected service),
    /// `doubt` (no second look before a tool) or `everything`.
    pub kind: String,
    /// The tool, and its title, for `tool` and `doubt`. For `service`, the title is the name of the service.
    pub tool: Option<String>,
    pub title: Option<String>,
    /// The name of the only automation it counts for; absent: everywhere, or see `automations`.
    pub automation: Option<String>,
    /// It counts for every automation, and not for the person's own requests.
    pub automations: bool,
    /// Absent: until it is taken back.
    #[schema(format = DateTime)]
    pub expires_at: Option<String>,
}

fn grant_dto(g: Lasting, tools: &[ToolDto]) -> ToolGrantDto {
    let (kind, tool) = match g.kind {
        Kind::Addresses => ("addresses", None),
        Kind::Tool(name) => ("tool", Some(name)),
        Kind::Service(_) => ("service", None),
        Kind::Doubt(name) => ("doubt", Some(name)),
        Kind::Everything => ("everything", None),
    };
    ToolGrantDto {
        id: g.id,
        kind: kind.into(),
        title: match &tool {
            Some(n) => tools
                .iter()
                .find(|t| t.name == *n)
                .map(|t| t.title.clone())
                .or(g.title)
                .or_else(|| Some(n.clone())),
            None => g.title,
        },
        tool,
        automation: g.automation,
        automations: g.automations,
        expires_at: g.expires_at.map(rfc3339),
    }
}

#[derive(Serialize, ToSchema)]
pub struct ToolsDto {
    pub tools: Vec<ToolDto>,
    /// What the person's answers allowed beyond one request, besides the rules of the tools.
    pub grants: Vec<ToolGrantDto>,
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
    let grants = grants::lasting(&mut tx).await?;
    let halted = policy::agent_halted(&mut tx, ctx.scope()).await?;
    let instance_halted = policy::instance_halted(&mut tx).await?;
    let role = bragnan_db::capabilities(&mut tx).await?;
    let autonomy = autonomy::mine(&mut tx).await?;
    tx.commit().await.map_err(db_err)?;
    let apps = bragnan_agent::tools::apps::tool_defs(&state.db, ctx.scope()).await?;
    // Tools of sandbox features that are off (ADR-0045), or that the role of the person does not
    // allow (ADR-0096), are not listed.
    let off = super::sandbox::features_on(state, ctx.scope()).await?.off_tools();
    let tools: Vec<ToolDto> = state
        .tools
        .defs()
        .filter(|d| !d.internal && !off.contains(&d.name) && needs::missing(d.name, role).is_none())
        .chain(apps.iter())
        .map(|d| tool_dto(d, rules.iter().find(|r| r.tool == d.name), &autonomy))
        .collect();
    Ok(ToolsDto {
        grants: grants.into_iter().map(|g| grant_dto(g, &tools)).collect(),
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

#[utoipa::path(delete, operation_id = "revokeToolGrant", path = "/api/v1/tool-grants/{id}", tag = "agent",
    params(("id" = Uuid, Path)),
    responses((status = 200, body = ToolsDto), (status = 404, body = Problem)))]
pub async fn revoke_grant(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<ToolsDto>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    grants::revoke(&mut tx, id).await?;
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
#[schema(as = ApprovalShown)]
pub struct ShownDto {
    /// The name of an argument (`url`, `body`), or `request`, `key`, `sent_as`, `note`.
    pub name: String,
    pub text: String,
    /// The language of a text that is code (`json`).
    pub code: Option<String>,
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
    /// What it shows, one thing after the other, for a client that lays it out; empty when `summary` says
    /// everything.
    pub shown: Vec<ShownDto>,
    /// Arguments of the call (secrets redacted).
    pub arguments: serde_json::Value,
    /// `pending`, `approved`, `denied`, `expired` or `cancelled`.
    pub status: String,
    /// `once`, `site`, `request`, `hour`, `day`, `automation`, `automations` or `always` once answered.
    pub remember: Option<String>,
    /// False when the answer counts for this call only: critical tools, except those of a connected service.
    pub can_remember: bool,
    /// The connected service it goes to: with `service`, a longer answer covers everything of it.
    pub service: Option<ApprovalServiceDto>,
    /// The name of the automation that asks, and will again at each run: `remember: "automation"` allows it in all of
    /// them.
    pub automation: Option<String>,
    /// `outside_content` when asked because the request had read outside content (a web page, an
    /// email, another service's answer) before this outgoing action, though the person's rules
    /// would have let it run; `unknown_address` when, after such content, it wants to open an address
    /// that nobody gave it; `secret` when it would send a private key, the key of a service or the number of
    /// a card; `trap` when the request met a text made to steer the assistant; `second_opinion` when another look
    /// found that it does not fit what was asked; `own_check` when a check that the person or their
    /// administrator wrote asks; `own_check_failed` when such a check did not work; absent when the tool's own
    /// rule asked.
    pub reason: Option<String>,
    /// For `secret`, what it would send: `private_key`, `key` or `card`. For `second_opinion`, what does not fit,
    /// in the person's language; absent when no opinion could be given. For `own_check`, its name and what it says;
    /// for `own_check_failed`, its name.
    pub reason_detail: Option<String>,
    /// The site of that address, for `unknown_address`: `remember: "site"` accepts it for the rest of the
    /// request.
    pub site: Option<String>,
    /// Those asked at the same time share it: one answer with `all` settles them.
    pub batch_id: Uuid,
    /// The request keeps asking for addresses, and nothing lets it search the web here.
    pub search_missing: bool,
    /// A connected service asks the person something, instead of an approval: answered with `reply`, or
    /// declined with `approve: false`. With `phone`, the assistant asks the person's phone.
    pub question: Option<bragnan_agent::asks::Asks>,
    #[schema(format = DateTime)]
    pub expires_at: String,
    #[schema(format = DateTime)]
    pub decided_at: Option<String>,
    #[schema(format = DateTime)]
    pub created_at: String,
}

#[derive(Serialize, ToSchema)]
#[schema(as = ApprovalService)]
pub struct ApprovalServiceDto {
    pub name: String,
    /// Whether everything of it can be allowed for good from here: not when the service says that this action destroys
    /// something, which is allowed by itself.
    pub always: bool,
}

fn approval_dto(state: &AppState, a: Approval) -> ApprovalDto {
    let title = state
        .tools
        .get(&a.tool)
        .map(|t| t.def().title.to_string())
        .or_else(|| a.tool_title.clone())
        .unwrap_or_else(|| a.tool.clone());
    ApprovalDto {
        id: a.id,
        run_id: a.run_id,
        title,
        can_remember: a.can_remember(),
        service: a.service_name.map(|name| ApprovalServiceDto {
            name,
            always: a.service_always,
        }),
        automation: a.automation_name,
        tool: a.tool,
        risk: a.risk,
        summary: a.summary,
        shown: a
            .shown
            .0
            .into_iter()
            .map(|s| ShownDto {
                name: s.name,
                text: s.text,
                code: s.code,
            })
            .collect(),
        arguments: a.arguments,
        status: a.status,
        remember: a.remember,
        reason: a.reason,
        reason_detail: a.reason_detail,
        site: a.site,
        batch_id: a.batch_id,
        search_missing: a.search_missing,
        question: a.question.map(|q| q.0),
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
    /// How far it counts, for everything of the same kind (the tool; or, for `unknown_address`, any
    /// address): `once` (default), `request` (until this request ends), `hour`, `day` or `always`.
    /// For an approval with an `automation`: `automation` is every run of that one, `automations` every run of every
    /// automation, and nothing else.
    /// `site`, for an approval with a site: that site, until this request ends. Only `once` is accepted
    /// for critical tools, except those of a connected service.
    pub remember: Option<String>,
    /// For an approval with a `service`: `remember` counts for everything of that service. `always`, `automation` and
    /// `automations` leave out what the service says destroys something.
    #[serde(default)]
    pub service: bool,
    /// `remember` (`request` or `hour`) counts for whatever could be allowed one by one. What spends, uses a secret,
    /// deletes for good or asks every time still asks.
    #[serde(default)]
    pub everything: bool,
    /// The same answer for those asked at the same time (`batch_id`).
    #[serde(default)]
    pub all: bool,
    /// The answers to a `question`: for each one, by its `key`, an object with the value of each field, by its
    /// `name`. A question with a `url` needs none.
    #[schema(value_type = Option<Object>)]
    pub reply: Option<serde_json::Value>,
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
    if let Some(reply) = req.reply.as_ref().filter(|_| req.approve) {
        let a = approvals::reply(&state.db, ctx.scope(), id, reply).await?;
        return Ok(Json(approval_dto(&state, a)));
    }
    let remember = Remember::parse(req.remember.as_deref().unwrap_or("once"))
        .ok_or_else(|| Error::field("remember", "invalid"))?;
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
    // A tool that is gone, or an app that was removed, gets no lasting rule.
    let def = match find_tool(&state, &ctx, &tool).await {
        Ok(def) => Some(def),
        Err(e) if e.kind == bragnan_core::error::ErrorKind::NotFound => None,
        Err(e) => return Err(e.into()),
    };
    let answer = Answer {
        approve: req.approve,
        remember,
        all: req.all,
        service: req.service,
        everything: req.everything,
    };
    let a = approvals::answer(&state.db, ctx.scope(), id, answer, def.as_ref()).await?;
    Ok(Json(approval_dto(&state, a)))
}
