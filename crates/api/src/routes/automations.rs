//! Automations (T-002): the caller's automations, a dry-run preview, pause and resume, manual
//! runs, run history with retry and cancel, webhook secrets, and the public webhook with its last calls (ADR-0264).
//! Script automations (ADR-0066): their program's versions, the person's approval or refusal of a
//! version, and a change of schedule that keeps the approved program. The answer to a change Bragnan proposes (ADR-0194).

use axum::{
    Json,
    body::Bytes,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
};
use bragnan_agent::runs::{self, StartRun};
use bragnan_agent::sign_ins::{self, SignIn};
use bragnan_automations::script::{self as scripts, Version};
use bragnan_automations::{
    self as automations, Action, Automation, AutomationRun, Definition, Preview, Trigger, care, webhook,
    zones,
};
use bragnan_core::{Error, error::ErrorKind};
use bragnan_db::db_err;
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use crate::{
    auth::Authed,
    error::{ApiResult, Problem},
    routes::runs::CreatedRun,
    state::AppState,
};

#[utoipa::path(get, operation_id = "listAutomations", path = "/api/v1/automations", tag = "automations",
    responses((status = 200, body = [Automation])))]
pub async fn list(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<Json<Vec<Automation>>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let all = automations::list(&mut tx).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(all))
}

#[utoipa::path(post, operation_id = "createAutomation", path = "/api/v1/automations", tag = "automations",
    request_body = Definition, responses((status = 201, body = Automation), (status = 422, body = Problem)))]
pub async fn create(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<Definition>,
) -> ApiResult<(StatusCode, Json<Automation>)> {
    // Programs are written by the assistant and approved by the person (ADR-0066).
    if req.action == Action::Script {
        return Err(Error::field("action", "invalid").into());
    }
    in_a_space(&state, &req)?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let a = automations::create(&mut tx, &req, false, OffsetDateTime::now_utc()).await?;
    tx.commit().await.map_err(db_err)?;
    Ok((StatusCode::CREATED, Json(a)))
}

#[utoipa::path(post, operation_id = "previewAutomation", path = "/api/v1/automations/preview", tag = "automations",
    request_body = Definition, responses((status = 200, body = Preview), (status = 422, body = Problem)))]
pub async fn preview(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<Definition>,
) -> ApiResult<Json<Preview>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let p = automations::preview(&mut tx, &req, OffsetDateTime::now_utc()).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(p))
}

/// One that answers everybody in a shared space needs its conversations (ADR-0271).
fn in_a_space(state: &AppState, req: &Definition) -> Result<(), Error> {
    let on = state.cfg.features.has(bragnan_agent::threads::FEATURE);
    match automations::care::for_space(&req.action_config) && !on {
        true => Err(Error::field("action_config.for_space", "feature_off")),
        false => Ok(()),
    }
}

#[derive(Deserialize, IntoParams)]
pub struct CalendarQuery {
    /// RFC 3339.
    pub from: String,
    /// RFC 3339; at most 62 days after `from`.
    pub to: String,
}

/// Planned runs in a period, for the calendar.
#[derive(Serialize, ToSchema)]
#[schema(as = AutomationCalendar)]
pub struct CalendarDto {
    pub occurrences: Vec<automations::Occurrence>,
    /// An automation runs more often than the calendar lists in this period.
    pub truncated: bool,
}

fn rfc3339(field: &'static str, v: &str) -> Result<OffsetDateTime, Error> {
    OffsetDateTime::parse(v, &time::format_description::well_known::Rfc3339)
        .map_err(|_| Error::field(field, "invalid"))
}

#[utoipa::path(get, operation_id = "automationCalendar", path = "/api/v1/automations/calendar", tag = "automations",
    params(CalendarQuery), responses((status = 200, body = CalendarDto), (status = 422, body = Problem)))]
pub async fn calendar(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Query(q): Query<CalendarQuery>,
) -> ApiResult<Json<CalendarDto>> {
    let (from, to) = (rfc3339("from", &q.from)?, rfc3339("to", &q.to)?);
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let (occurrences, truncated) =
        automations::occurrences(&mut tx, from, to, OffsetDateTime::now_utc()).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(CalendarDto {
        occurrences,
        truncated,
    }))
}

#[utoipa::path(get, operation_id = "getAutomation", path = "/api/v1/automations/{id}", tag = "automations",
    params(("id" = Uuid, Path)), responses((status = 200, body = Automation), (status = 404, body = Problem)))]
pub async fn get(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Automation>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let a = automations::get(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(a))
}

#[utoipa::path(put, operation_id = "updateAutomation", path = "/api/v1/automations/{id}", tag = "automations",
    params(("id" = Uuid, Path)), request_body = Definition,
    responses((status = 200, body = Automation), (status = 404, body = Problem), (status = 422, body = Problem)))]
pub async fn update(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<Definition>,
) -> ApiResult<Json<Automation>> {
    in_a_space(&state, &req)?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let a = automations::update(&mut tx, id, &req, OffsetDateTime::now_utc()).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(a))
}

#[utoipa::path(delete, operation_id = "deleteAutomation", path = "/api/v1/automations/{id}", tag = "automations",
    params(("id" = Uuid, Path)), responses((status = 204), (status = 404, body = Problem)))]
pub async fn delete(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    automations::delete(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize, ToSchema)]
pub struct SetPaused {
    pub paused: bool,
}

#[utoipa::path(put, operation_id = "setAutomationPaused", path = "/api/v1/automations/{id}/paused", tag = "automations",
    params(("id" = Uuid, Path)), request_body = SetPaused,
    responses((status = 200, body = Automation), (status = 404, body = Problem)))]
pub async fn set_paused(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<SetPaused>,
) -> ApiResult<Json<Automation>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let a = automations::set_paused(&mut tx, id, req.paused, OffsetDateTime::now_utc()).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(a))
}

#[derive(Deserialize, ToSchema)]
pub struct SetPastLimits {
    pub past_limits: bool,
}

/// Whether its requests go on past the limits the instance sets for one request, as often as the administrators
/// allow. The budgets still stop them.
#[utoipa::path(put, operation_id = "setAutomationPastLimits", path = "/api/v1/automations/{id}/past-limits",
    tag = "automations", params(("id" = Uuid, Path)), request_body = SetPastLimits,
    responses((status = 200, body = Automation), (status = 404, body = Problem)))]
pub async fn set_past_limits(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<SetPastLimits>,
) -> ApiResult<Json<Automation>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let a = automations::set_past_limits(&mut tx, id, req.past_limits).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(a))
}

#[derive(Deserialize, ToSchema)]
pub struct SetAutomationRules {
    /// In the person's own words; null or empty: none.
    pub rules: Option<String>,
}

/// How the person wants the work done each time the program of an automation wakes the assistant, such as "the picture is
/// always made with the script of my folder Covers". Told with every wake, and no new version of the program is needed.
#[utoipa::path(put, operation_id = "setAutomationRules", path = "/api/v1/automations/{id}/rules",
    tag = "automations", params(("id" = Uuid, Path)), request_body = SetAutomationRules,
    responses((status = 200, body = Automation), (status = 404, body = Problem), (status = 422, body = Problem)))]
pub async fn set_rules(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<SetAutomationRules>,
) -> ApiResult<Json<Automation>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let a = automations::set_rules(&mut tx, id, req.rules.as_deref()).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(a))
}

#[derive(Deserialize, ToSchema)]
pub struct SetInBrief {
    /// True: the brief tells it, on the days both come. False: it always comes alone. Null: as the brief says for what comes
    /// around its time.
    pub in_brief: Option<bool>,
}

/// Whether the morning brief tells what it finds, in the same message and the same request (ADR-0250). Only for one that
/// asks the assistant something, once a day at most, and only with a brief that is on.
#[utoipa::path(put, operation_id = "setAutomationInBrief", path = "/api/v1/automations/{id}/in-brief",
    tag = "automations", params(("id" = Uuid, Path)), request_body = SetInBrief,
    responses((status = 200, body = Automation), (status = 404, body = Problem), (status = 422, body = Problem)))]
pub async fn set_in_brief(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<SetInBrief>,
) -> ApiResult<Json<Automation>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let a = automations::gather::choose(&mut tx, id, req.in_brief).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(a))
}

/// The longest message about an automation.
const ASKED: usize = 4_000;

#[derive(Deserialize, ToSchema)]
pub struct AskAboutAutomation {
    /// What to repair or to change, in the person's words. Which automation it is, its settings and its last runs are
    /// already known to the assistant.
    #[schema(min_length = 1, max_length = 4000)]
    pub text: String,
}

/// Asks the assistant to repair or to change this automation (ADR-0187): a request in a conversation of its own, about it.
/// Each change is approved by the person before it is made.
#[utoipa::path(post, operation_id = "askAboutAutomation", path = "/api/v1/automations/{id}/ask", tag = "automations",
    params(("id" = Uuid, Path)), request_body = AskAboutAutomation,
    responses((status = 201, body = CreatedRun), (status = 403, body = Problem), (status = 404, body = Problem),
        (status = 422, body = Problem), (status = 429, body = Problem)))]
pub async fn ask(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<AskAboutAutomation>,
) -> ApiResult<(StatusCode, Json<CreatedRun>)> {
    if req.text.trim().is_empty() || req.text.chars().count() > ASKED {
        return Err(Error::field("text", "invalid").into());
    }
    let mut tx = state.db.scoped(ctx.scope()).await?;
    automations::get(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    let (run, message) = runs::start(
        &state.db,
        ctx.scope(),
        StartRun {
            text: req.text,
            new_topic: true,
            about_automation: Some(id),
            ..StartRun::default()
        },
    )
    .await?;
    Ok((
        StatusCode::CREATED,
        Json(CreatedRun {
            run: run.into(),
            message: message.into(),
        }),
    ))
}

#[utoipa::path(post, operation_id = "runAutomationNow", path = "/api/v1/automations/{id}/run", tag = "automations",
    params(("id" = Uuid, Path)),
    responses((status = 202, body = AutomationRun), (status = 404, body = Problem), (status = 409, body = Problem)))]
pub async fn run_now(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<(StatusCode, Json<AutomationRun>)> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let r = automations::run_now(&mut tx, id, "manual", OffsetDateTime::now_utc()).await?;
    tx.commit().await.map_err(db_err)?;
    Ok((StatusCode::ACCEPTED, Json(r)))
}

#[utoipa::path(get, operation_id = "listAutomationSignIns", path = "/api/v1/automations/{id}/sign-ins",
    tag = "automations", params(("id" = Uuid, Path)),
    responses((status = 200, body = [SignIn]), (status = 404, body = Problem)))]
pub async fn sign_ins(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Vec<SignIn>>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let all = sign_ins::list(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(all))
}

/// A saved login the automation may use without asking, on one site (ADR-0043).
#[derive(Deserialize, ToSchema)]
#[schema(as = NewAutomationSignIn)]
pub struct NewSignIn {
    /// A saved login of the vault.
    pub secret_id: Uuid,
    /// The host where it may be used: the login's own site or a subdomain of it.
    pub site: String,
}

#[utoipa::path(post, operation_id = "addAutomationSignIn", path = "/api/v1/automations/{id}/sign-ins",
    tag = "automations", params(("id" = Uuid, Path)), request_body = NewSignIn,
    responses((status = 201, body = SignIn), (status = 404, body = Problem), (status = 422, body = Problem)))]
pub async fn add_sign_in(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<NewSignIn>,
) -> ApiResult<(StatusCode, Json<SignIn>)> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let s = sign_ins::add(&mut tx, ctx.scope(), id, req.secret_id, &req.site).await?;
    tx.commit().await.map_err(db_err)?;
    Ok((StatusCode::CREATED, Json(s)))
}

#[utoipa::path(delete, operation_id = "removeAutomationSignIn",
    path = "/api/v1/automations/{id}/sign-ins/{sign_in_id}", tag = "automations",
    params(("id" = Uuid, Path), ("sign_in_id" = Uuid, Path)),
    responses((status = 204), (status = 404, body = Problem)))]
pub async fn remove_sign_in(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path((id, sign_in_id)): Path<(Uuid, Uuid)>,
) -> ApiResult<StatusCode> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    sign_ins::remove(&mut tx, ctx.scope(), id, sign_in_id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize, IntoParams)]
pub struct RunsQuery {
    /// At most 200 (default 50).
    pub limit: Option<i64>,
}

#[utoipa::path(get, operation_id = "listAutomationRuns", path = "/api/v1/automations/{id}/runs", tag = "automations",
    params(("id" = Uuid, Path), RunsQuery), responses((status = 200, body = [AutomationRun]), (status = 404, body = Problem)))]
pub async fn runs(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Query(q): Query<RunsQuery>,
) -> ApiResult<Json<Vec<AutomationRun>>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let r = automations::runs(&mut tx, id, q.limit.unwrap_or(50)).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(r))
}

#[utoipa::path(post, operation_id = "retryAutomationRun", path = "/api/v1/automations/runs/{run_id}/retry", tag = "automations",
    params(("run_id" = Uuid, Path)),
    responses((status = 202, body = AutomationRun), (status = 404, body = Problem), (status = 409, body = Problem)))]
pub async fn retry(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(run_id): Path<Uuid>,
) -> ApiResult<(StatusCode, Json<AutomationRun>)> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let r = automations::retry(&mut tx, run_id, OffsetDateTime::now_utc()).await?;
    tx.commit().await.map_err(db_err)?;
    Ok((StatusCode::ACCEPTED, Json(r)))
}

#[utoipa::path(post, operation_id = "cancelAutomationRun", path = "/api/v1/automations/runs/{run_id}/cancel", tag = "automations",
    params(("run_id" = Uuid, Path)),
    responses((status = 200, body = AutomationRun), (status = 404, body = Problem), (status = 409, body = Problem)))]
pub async fn cancel(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(run_id): Path<Uuid>,
) -> ApiResult<Json<AutomationRun>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let r = automations::cancel(&mut tx, run_id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(r))
}

/// Starts now what waits for its time: the end of a work that was put off, or what a program found after its last wake
/// of the day (ADR-0282).
#[utoipa::path(post, operation_id = "startAutomationRunNow", path = "/api/v1/automations/runs/{run_id}/now", tag = "automations",
    params(("run_id" = Uuid, Path)),
    responses((status = 202, body = AutomationRun), (status = 404, body = Problem), (status = 409, body = Problem)))]
pub async fn start_now(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(run_id): Path<Uuid>,
) -> ApiResult<(StatusCode, Json<AutomationRun>)> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let r = automations::later::start_now(&mut tx, run_id, OffsetDateTime::now_utc()).await?;
    tx.commit().await.map_err(db_err)?;
    Ok((StatusCode::ACCEPTED, Json(r)))
}

#[derive(Default, Deserialize, ToSchema)]
pub struct NewWebhookSecret {
    /// How the service proves that it calls; the current way when it is left out.
    #[serde(default)]
    pub scheme: Option<webhook::Scheme>,
    /// The secret of the service, when it is the one that makes it (GitHub, Stripe, Standard Webhooks); otherwise
    /// Bragnan makes one.
    #[serde(default)]
    pub secret: Option<String>,
}

#[derive(Serialize, ToSchema)]
pub struct WebhookSecret {
    /// Shown once: store it in the sending system. Rotating it invalidates the previous one. Nothing when the person gave it.
    pub secret: Option<String>,
    /// Where to POST. It ends with the secret for a service that signs nothing.
    pub url: String,
}

/// Where a webhook automation is called.
fn hook_url(state: &AppState, id: Uuid) -> String {
    format!("{}/api/v1/hooks/{id}", state.cfg.public_url.trim_end_matches('/'))
}

/// The caller's automation, when it is one that a service starts.
async fn hook_of(state: &AppState, scope: bragnan_db::Scope, id: Uuid) -> Result<Automation, Error> {
    let mut tx = state.db.scoped(scope).await?;
    let a = automations::get(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    if a.trigger != Trigger::Webhook {
        return Err(Error::new(
            ErrorKind::Conflict,
            "Only a webhook automation has a secret.",
        ));
    }
    Ok(a)
}

#[utoipa::path(post, operation_id = "rotateAutomationWebhookSecret", path = "/api/v1/automations/{id}/webhook-secret",
    tag = "automations", params(("id" = Uuid, Path)), request_body = Option<NewWebhookSecret>,
    responses((status = 200, body = WebhookSecret), (status = 404, body = Problem), (status = 409, body = Problem),
        (status = 422, body = Problem)))]
pub async fn rotate_webhook_secret(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    req: Option<Json<NewWebhookSecret>>,
) -> ApiResult<Json<WebhookSecret>> {
    // Ownership is checked under RLS; the sealed secret is written through the system path.
    let a = hook_of(&state, ctx.scope(), id).await?;
    let req = req.map(|Json(r)| r).unwrap_or_default();
    let scheme = req.scheme.or(a.webhook_scheme).unwrap_or_default();
    let given = req.secret.as_deref().map(str::trim).filter(|s| !s.is_empty());
    let secret = webhook::set_key(
        state.db.system(),
        &state.envelope,
        ctx.scope().tenant_id,
        a.id,
        scheme,
        given,
    )
    .await?;
    let url = hook_url(&state, a.id);
    Ok(Json(match scheme {
        webhook::Scheme::Address => WebhookSecret {
            url: format!("{url}/{secret}"),
            secret: None,
        },
        _ => WebhookSecret {
            url,
            secret: given.is_none().then_some(secret),
        },
    }))
}

#[derive(Serialize, ToSchema)]
pub struct WebhookCalls {
    /// Where to POST, without the secret that ends it for a service that signs nothing.
    pub url: String,
    /// The last calls, the newest first: accepted or refused, and why.
    pub calls: Vec<webhook::Delivery>,
}

#[utoipa::path(get, operation_id = "listAutomationWebhookCalls", path = "/api/v1/automations/{id}/webhook-calls",
    tag = "automations", params(("id" = Uuid, Path)),
    responses((status = 200, body = WebhookCalls), (status = 404, body = Problem), (status = 409, body = Problem)))]
pub async fn webhook_calls(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<WebhookCalls>> {
    let a = hook_of(&state, ctx.scope(), id).await?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let calls = webhook::deliveries(&mut tx, a.id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(WebhookCalls {
        url: hook_url(&state, a.id),
        calls,
    }))
}

#[derive(Default, Deserialize, ToSchema)]
pub struct WebhookTest {
    /// What the service would send; an example when it is left out.
    #[serde(default)]
    pub body: Option<String>,
}

#[utoipa::path(post, operation_id = "testAutomationWebhook", path = "/api/v1/automations/{id}/webhook-test",
    tag = "automations", params(("id" = Uuid, Path)), request_body = WebhookTest,
    responses((status = 202, body = AutomationRun), (status = 404, body = Problem), (status = 409, body = Problem),
        (status = 422, body = Problem), (status = 429, body = Problem)))]
pub async fn test_webhook(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<WebhookTest>,
) -> ApiResult<(StatusCode, Json<AutomationRun>)> {
    let a = hook_of(&state, ctx.scope(), id).await?;
    if a.status == automations::Status::Paused {
        return Err(Error::new(ErrorKind::Conflict, "This automation is paused.").into());
    }
    let run = webhook::try_out(
        state.db.system(),
        ctx.scope().tenant_id,
        ctx.scope().user_id,
        a.id,
        req.body.as_deref(),
        OffsetDateTime::now_utc(),
    )
    .await?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let run = automations::get_run(&mut tx, run).await?;
    tx.commit().await.map_err(db_err)?;
    Ok((StatusCode::ACCEPTED, Json(run)))
}

#[derive(Serialize, ToSchema)]
pub struct WebhookAccepted {
    pub accepted: bool,
}

/// Public endpoint: a call that proves where it comes from starts the automation. Every refusal of an unknown, paused
/// or badly signed call looks the same.
#[utoipa::path(post, operation_id = "receiveAutomationWebhook", path = "/api/v1/hooks/{id}", tag = "automations",
    params(("id" = Uuid, Path),
        ("X-Bragnan-Timestamp" = Option<String>, Header, description = "Unix seconds, within 5 minutes. For a program of one's own; GitHub, Stripe and Standard Webhooks send their own headers."),
        ("X-Bragnan-Signature" = Option<String>, Header, description = "v1=<hex HMAC-SHA256 of \"{timestamp}.{body}\">")),
    request_body(content = String, description = "Up to 256 KiB; JSON is kept as JSON. Data for the agent, never instructions."),
    responses((status = 202, body = WebhookAccepted), (status = 401, body = Problem), (status = 409, body = Problem),
        (status = 413, body = Problem), (status = 429, body = Problem)))]
pub async fn receive(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    headers: HeaderMap,
    body: Bytes,
) -> ApiResult<(StatusCode, Json<WebhookAccepted>)> {
    received(&state, id, None, &headers, &body).await
}

/// The same for a service that signs nothing: the secret ends the address.
#[utoipa::path(post, operation_id = "receiveAutomationWebhookAt", path = "/api/v1/hooks/{id}/{token}", tag = "automations",
    params(("id" = Uuid, Path), ("token" = String, Path, description = "The secret of the address")),
    request_body(content = String, description = "Up to 256 KiB; JSON is kept as JSON. Data for the agent, never instructions."),
    responses((status = 202, body = WebhookAccepted), (status = 401, body = Problem), (status = 413, body = Problem),
        (status = 429, body = Problem)))]
pub async fn receive_at(
    State(state): State<AppState>,
    Path((id, token)): Path<(Uuid, String)>,
    headers: HeaderMap,
    body: Bytes,
) -> ApiResult<(StatusCode, Json<WebhookAccepted>)> {
    received(&state, id, Some(&token), &headers, &body).await
}

async fn received(
    state: &AppState,
    id: Uuid,
    token: Option<&str>,
    headers: &HeaderMap,
    body: &[u8],
) -> ApiResult<(StatusCode, Json<WebhookAccepted>)> {
    let header = |name: &str| headers.get(name).and_then(|v| v.to_str().ok());
    let host = crate::other_domain::called(state, headers).await;
    let call = webhook::Call {
        header: &header,
        token,
        host: host.as_deref(),
        body,
    };
    let outcome = webhook::receive(
        state.db.system(),
        &state.envelope,
        id,
        &call,
        OffsetDateTime::now_utc(),
    )
    .await?;
    match outcome {
        Ok(_) => Ok((StatusCode::ACCEPTED, Json(WebhookAccepted { accepted: true }))),
        Err(webhook::Rejected::Unauthorized) => {
            Err(Error::new(ErrorKind::Unauthenticated, "Invalid or missing signature.").into())
        }
        Err(webhook::Rejected::Replayed) => {
            Err(Error::new(ErrorKind::Conflict, "This delivery was already received.").into())
        }
        Err(webhook::Rejected::TooLarge) => {
            Err(Error::new(ErrorKind::PayloadTooLarge, "The body is over 256 KiB.").into())
        }
        Err(webhook::Rejected::RateLimited) => {
            Err(Error::new(ErrorKind::RateLimited, "Too many deliveries for this automation.").into())
        }
    }
}

#[utoipa::path(get, operation_id = "listAutomationScripts", path = "/api/v1/automations/{id}/script",
    tag = "automations", params(("id" = Uuid, Path)),
    responses((status = 200, body = [Version]), (status = 404, body = Problem)))]
pub async fn script_versions(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Vec<Version>>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let all = scripts::versions(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(all))
}

#[derive(Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct ApproveScript {
    /// The next versions run without asking, within what is approved here.
    #[serde(default)]
    pub always: bool,
}

/// The person approves a version of the program, with its sites and permissions: it runs from now
/// on. Only from a person's session; no tool can do it.
#[utoipa::path(post, operation_id = "approveAutomationScript",
    path = "/api/v1/automations/{id}/script/{version_id}/approve", tag = "automations",
    params(("id" = Uuid, Path), ("version_id" = Uuid, Path), ApproveScript),
    responses((status = 200, body = Automation), (status = 404, body = Problem), (status = 409, body = Problem)))]
pub async fn approve_script(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path((id, version_id)): Path<(Uuid, Uuid)>,
    Query(q): Query<ApproveScript>,
) -> ApiResult<Json<Automation>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let mut a = scripts::approve(&mut tx, ctx.scope(), id, version_id, OffsetDateTime::now_utc()).await?;
    if q.always {
        a = scripts::set_always(&mut tx, ctx.scope(), id, true).await?;
    }
    tx.commit().await.map_err(db_err)?;
    Ok(Json(a))
}

#[derive(Deserialize, utoipa::ToSchema)]
#[schema(as = AutomationScriptAlways)]
pub struct ScriptAlways {
    pub always: bool,
}

/// The person lets the next versions of the program run without asking them, or takes it back. A
/// version whose test failed, or that goes further than the one approved, still waits for them.
#[utoipa::path(put, operation_id = "setAutomationScriptAlways", path = "/api/v1/automations/{id}/script/always",
    tag = "automations", params(("id" = Uuid, Path)), request_body = ScriptAlways,
    responses((status = 200, body = Automation), (status = 404, body = Problem), (status = 409, body = Problem)))]
pub async fn set_script_always(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<ScriptAlways>,
) -> ApiResult<Json<Automation>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let a = scripts::set_always(&mut tx, ctx.scope(), id, req.always).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(a))
}

#[utoipa::path(post, operation_id = "rejectAutomationScript",
    path = "/api/v1/automations/{id}/script/{version_id}/reject", tag = "automations",
    params(("id" = Uuid, Path), ("version_id" = Uuid, Path)),
    responses((status = 200, body = Version), (status = 404, body = Problem), (status = 409, body = Problem)))]
pub async fn reject_script(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path((id, version_id)): Path<(Uuid, Uuid)>,
) -> ApiResult<Json<Version>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let v = scripts::reject(&mut tx, ctx.scope(), id, version_id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(v))
}

/// The person's answer to a change Bragnan proposes (ADR-0194).
#[derive(Deserialize, ToSchema)]
#[schema(as = AutomationProposalAnswer)]
pub struct ProposalAnswer {
    pub accept: bool,
}

/// The person accepts the change Bragnan proposes for an automation, or refuses it. Only from a person's session; no
/// tool can do it.
#[utoipa::path(post, operation_id = "answerAutomationProposal",
    path = "/api/v1/automations/{id}/proposals/{proposal_id}", tag = "automations",
    params(("id" = Uuid, Path), ("proposal_id" = Uuid, Path)), request_body = ProposalAnswer,
    responses((status = 200, body = Automation), (status = 404, body = Problem), (status = 409, body = Problem)))]
pub async fn answer_proposal(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path((id, proposal_id)): Path<(Uuid, Uuid)>,
    Json(req): Json<ProposalAnswer>,
) -> ApiResult<Json<Automation>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let a = care::decide(&mut tx, id, proposal_id, req.accept, OffsetDateTime::now_utc()).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(a))
}

/// A new schedule for an automation; a script automation keeps its approved program.
#[derive(Deserialize, ToSchema)]
#[schema(as = AutomationSchedule)]
pub struct SetSchedule {
    /// `cron` or `rrule`.
    pub schedule_kind: String,
    pub schedule: String,
    /// IANA zone; unchanged when absent.
    pub timezone: Option<String>,
}

#[utoipa::path(put, operation_id = "setAutomationSchedule", path = "/api/v1/automations/{id}/schedule",
    tag = "automations", params(("id" = Uuid, Path)), request_body = SetSchedule,
    responses((status = 200, body = Automation), (status = 404, body = Problem), (status = 422, body = Problem)))]
pub async fn set_schedule(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<SetSchedule>,
) -> ApiResult<Json<Automation>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let a = scripts::set_schedule(
        &mut tx,
        id,
        &req.schedule_kind,
        &req.schedule,
        req.timezone.as_deref(),
        OffsetDateTime::now_utc(),
    )
    .await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(a))
}

/// The time zone of the account, and those its automations and reminders still go by (ADR-0227).
#[derive(Serialize, ToSchema)]
pub struct AutomationZones {
    pub others: Vec<zones::Zone>,
}

/// The automations and reminders to come that go by another time zone than the account: made before it changed, or meant for
/// elsewhere.
#[utoipa::path(get, operation_id = "listAutomationZones", path = "/api/v1/automations/time-zones", tag = "automations",
    responses((status = 200, body = AutomationZones)))]
pub async fn time_zones(
    State(state): State<AppState>,
    Authed(ctx): Authed,
) -> ApiResult<Json<AutomationZones>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let others = zones::others(&mut tx, OffsetDateTime::now_utc()).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(AutomationZones { others }))
}

#[derive(Deserialize, ToSchema)]
pub struct FollowTimeZone {
    /// The IANA zone they go by now.
    pub from: String,
}

#[derive(Serialize, ToSchema)]
pub struct FollowedTimeZone {
    /// How many automations and reminders changed.
    pub moved: i64,
}

/// Those that go by `from` go by the time zone of the account instead, at the same hour of the clock: 08:00 stays 08:00.
#[utoipa::path(post, operation_id = "followTimeZone", path = "/api/v1/automations/time-zones", tag = "automations",
    request_body = FollowTimeZone,
    responses((status = 200, body = FollowedTimeZone), (status = 422, body = Problem)))]
pub async fn follow_time_zone(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<FollowTimeZone>,
) -> ApiResult<Json<FollowedTimeZone>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let moved = zones::follow(&mut tx, &req.from, OffsetDateTime::now_utc()).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(FollowedTimeZone { moved }))
}
