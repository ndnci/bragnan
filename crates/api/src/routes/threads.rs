//! Conversations of a shared space (ADR-0271): its members write in the same one, by `POST /runs`, and read what everybody was
//! answered here.

use axum::{
    Json,
    extract::{Path, Query, State},
    http::StatusCode,
};
use bragnan_agent::threads::{self, FEATURE, Said, SpaceAutomation, Thread};
use bragnan_automations::of_spaces;
use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{Tx, db_err, sqlx};
use bragnan_identity::session::AuthContext;
use bragnan_notify::text::texts;
use serde::{Deserialize, Serialize};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use crate::{
    auth::Authed,
    error::{ApiResult, Problem},
    routes::{automations::SetInBrief, runs::rfc3339},
    state::AppState,
};

#[derive(Serialize, ToSchema)]
#[schema(as = SpaceThread)]
pub struct ThreadDto {
    pub id: Uuid,
    pub workspace_id: Uuid,
    pub title: String,
    #[schema(format = DateTime)]
    pub created_at: String,
    /// When somebody last wrote in it, or was answered.
    #[schema(format = DateTime)]
    pub updated_at: String,
    /// Something was written by somebody else since the person last read it.
    pub unread: bool,
    /// The person is told when somebody else is answered in it: as they chose, else only of what an automation answers.
    pub told: bool,
    /// An automation of the space answers in it.
    pub automatic: bool,
    /// Who wrote in it, the first one first.
    pub people: Vec<String>,
    /// The start of the last thing asked.
    pub last: Option<String>,
    /// The person may write in it and name it.
    pub writes: bool,
    /// The person may delete it, for everybody.
    pub deletes: bool,
}

impl From<Thread> for ThreadDto {
    fn from(t: Thread) -> Self {
        Self {
            id: t.id,
            workspace_id: t.workspace_id,
            title: t.title,
            created_at: rfc3339(t.created_at),
            updated_at: rfc3339(t.updated_at),
            unread: t.unread,
            told: t.told,
            automatic: t.automatic,
            people: t.people,
            last: t.last,
            writes: t.writes,
            deletes: t.deletes,
        }
    }
}

/// One request of a thread, as every member of the space reads it.
#[derive(Serialize, ToSchema)]
#[schema(as = SpaceThreadSaid)]
pub struct SaidDto {
    /// The request. Only who asked it opens it (`GET /runs/{id}`), stops it or answers what it asks.
    pub run_id: Uuid,
    pub user_id: Uuid,
    /// The name of who asked.
    pub who: String,
    /// It is the person's own.
    pub mine: bool,
    /// The name of their automation that asked it; `asked` is then what it asks each time.
    pub automation: Option<String>,
    pub asked: String,
    #[schema(format = DateTime)]
    pub asked_at: String,
    /// The state of the request, as in `GET /runs/{id}`.
    pub status: String,
    /// The answer, once the request ended. That of somebody else has no live view and no button.
    pub answer: Option<String>,
    #[schema(format = DateTime)]
    pub answered_at: Option<String>,
    /// The names of the files sent with it.
    pub files: Vec<String>,
}

#[derive(Serialize, ToSchema)]
#[schema(as = SpaceThreadPage)]
pub struct ThreadPageDto {
    pub thread: ThreadDto,
    /// The oldest first.
    pub said: Vec<SaidDto>,
    /// There is more before.
    pub more: bool,
}

/// The transaction of a request here, once the switch is known to be on.
async fn open(state: &AppState, ctx: &AuthContext) -> Result<Tx, Error> {
    if !state.cfg.features.has(FEATURE) {
        return Err(Error::new(
            ErrorKind::Forbidden,
            "Conversations in shared spaces are turned off on this instance.",
        ));
    }
    state.db.scoped(ctx.scope()).await
}

async fn commit(tx: Tx) -> Result<(), Error> {
    tx.commit().await.map_err(db_err)
}

/// The conversations of a shared space.
#[utoipa::path(get, operation_id = "listSpaceThreads", path = "/api/v1/workspaces/{id}/threads", tag = "workspaces",
    params(("id" = Uuid, Path)),
    responses((status = 200, body = Vec<ThreadDto>), (status = 403, body = Problem)))]
pub async fn list(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(space): Path<Uuid>,
) -> ApiResult<Json<Vec<ThreadDto>>> {
    let mut tx = open(&state, &ctx).await?;
    let found = threads::list(&mut tx, space).await?;
    commit(tx).await?;
    Ok(Json(found.into_iter().map(Into::into).collect()))
}

#[derive(Deserialize, IntoParams)]
pub struct Before {
    /// Only what was asked before this moment.
    pub before: Option<String>,
}

/// What was said in a conversation of a space.
#[utoipa::path(get, operation_id = "getSpaceThread", path = "/api/v1/threads/{id}", tag = "workspaces",
    params(("id" = Uuid, Path), Before),
    responses((status = 200, body = ThreadPageDto), (status = 403, body = Problem), (status = 404, body = Problem)))]
pub async fn get(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Query(q): Query<Before>,
) -> ApiResult<Json<ThreadPageDto>> {
    let before = q
        .before
        .map(|b| OffsetDateTime::parse(&b, &Rfc3339).map_err(|_| Error::field("before", "invalid")))
        .transpose()?;
    let mut tx = open(&state, &ctx).await?;
    let thread = threads::get(&mut tx, id).await?;
    // One more says whether there is anything before.
    let mut said = threads::said(&mut tx, id, before, threads::SAID + 1).await?;
    let locale: String = sqlx::query_scalar("SELECT locale FROM users WHERE id = app_user()")
        .fetch_one(&mut *tx)
        .await
        .map_err(db_err)?;
    commit(tx).await?;
    let more = said.len() as i64 > threads::SAID;
    if more {
        said.remove(0);
    }
    let words = &texts(&locale).views;
    let shown = |s: Said| SaidDto {
        run_id: s.run_id,
        user_id: s.user_id,
        who: s.who,
        mine: s.mine,
        automation: s.automation,
        asked: s.asked,
        asked_at: rfc3339(s.asked_at),
        status: s.status,
        // A view that reads by itself, or a button, would work with the rights of who looks at it.
        answer: s.answer.map(|a| match s.mine {
            true => a,
            false => bragnan_views::for_visitors(&a, |_| None, words, &locale),
        }),
        answered_at: s.answered_at.map(rfc3339),
        files: s.files,
    };
    Ok(Json(ThreadPageDto {
        thread: thread.into(),
        said: said.into_iter().map(shown).collect(),
        more,
    }))
}

#[derive(Deserialize, ToSchema)]
#[schema(as = NameSpaceThread)]
pub struct NameRequest {
    pub title: String,
}

/// Gives a conversation of a space another name, for everybody.
#[utoipa::path(patch, operation_id = "renameSpaceThread", path = "/api/v1/threads/{id}", tag = "workspaces",
    params(("id" = Uuid, Path)), request_body = NameRequest,
    responses((status = 200, body = ThreadDto), (status = 403, body = Problem), (status = 404, body = Problem),
        (status = 422, body = Problem)))]
pub async fn rename(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<NameRequest>,
) -> ApiResult<Json<ThreadDto>> {
    let mut tx = open(&state, &ctx).await?;
    let thread = threads::rename(&mut tx, id, &req.title).await?;
    commit(tx).await?;
    Ok(Json(thread.into()))
}

#[derive(Deserialize, ToSchema)]
#[schema(as = MarkSpaceThread)]
pub struct MarkRequest {
    /// The person read it up to now.
    #[serde(default)]
    pub seen: bool,
    /// They want to be told when somebody else is answered in it, or no longer.
    pub told: Option<bool>,
}

/// What the person read of a conversation of a space, and whether they are told of what is written in it.
#[utoipa::path(put, operation_id = "markSpaceThread", path = "/api/v1/threads/{id}/mark", tag = "workspaces",
    params(("id" = Uuid, Path)), request_body = MarkRequest,
    responses((status = 200, body = ThreadDto), (status = 403, body = Problem), (status = 404, body = Problem)))]
pub async fn mark(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<MarkRequest>,
) -> ApiResult<Json<ThreadDto>> {
    let mut tx = open(&state, &ctx).await?;
    let thread = threads::mark(&mut tx, ctx.scope(), id, req.seen, req.told).await?;
    commit(tx).await?;
    Ok(Json(thread.into()))
}

/// Deletes a conversation of a space, with what everybody wrote in it.
#[utoipa::path(delete, operation_id = "deleteSpaceThread", path = "/api/v1/threads/{id}", tag = "workspaces",
    params(("id" = Uuid, Path)),
    responses((status = 204), (status = 403, body = Problem), (status = 404, body = Problem)))]
pub async fn remove(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    let mut tx = open(&state, &ctx).await?;
    threads::delete(&mut tx, ctx.scope(), id).await?;
    commit(tx).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// The automations that answer everybody in a space: whose they are, when they come and where they answer.
#[utoipa::path(get, operation_id = "listSpaceAutomations", path = "/api/v1/workspaces/{id}/automations", tag = "workspaces",
    params(("id" = Uuid, Path)),
    responses((status = 200, body = Vec<SpaceAutomation>), (status = 403, body = Problem)))]
pub async fn automations(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(space): Path<Uuid>,
) -> ApiResult<Json<Vec<SpaceAutomation>>> {
    let mut tx = open(&state, &ctx).await?;
    let found = threads::automations(&mut tx, space).await?;
    commit(tx).await?;
    Ok(Json(found))
}

#[derive(Deserialize, ToSchema)]
#[schema(as = SpaceAutomationToldRequest)]
pub struct ToldRequest {
    pub told: bool,
}

/// Whether the person is told of what an automation of the space answers. It changes nothing for the other members.
#[utoipa::path(put, operation_id = "tellOfSpaceAutomation", path = "/api/v1/workspaces/{id}/automations/{automation_id}/told",
    tag = "workspaces", params(("id" = Uuid, Path), ("automation_id" = Uuid, Path)), request_body = ToldRequest,
    responses((status = 204), (status = 403, body = Problem), (status = 404, body = Problem)))]
pub async fn tell_of_automation(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path((space, id)): Path<(Uuid, Uuid)>,
    Json(req): Json<ToldRequest>,
) -> ApiResult<StatusCode> {
    let mut tx = open(&state, &ctx).await?;
    threads::tell_of_automation(&mut tx, ctx.scope(), space, id, req.told).await?;
    commit(tx).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Whether the person's morning brief tells what an automation of the space answers (ADR-0274). It changes nothing for the other members.
/// Refused (field `in_brief`) with `after_brief` when it comes after the brief, `not_for_brief` when none can tell it.
#[utoipa::path(put, operation_id = "setSpaceAutomationInBrief", path = "/api/v1/workspaces/{id}/automations/{automation_id}/in-brief",
    tag = "workspaces", params(("id" = Uuid, Path), ("automation_id" = Uuid, Path)), request_body = SetInBrief,
    responses((status = 204), (status = 404, body = Problem), (status = 422, body = Problem)))]
pub async fn set_in_brief(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path((space, id)): Path<(Uuid, Uuid)>,
    Json(req): Json<SetInBrief>,
) -> ApiResult<StatusCode> {
    let mut tx = open(&state, &ctx).await?;
    of_spaces::choose(&mut tx, space, id, req.in_brief, OffsetDateTime::now_utc()).await?;
    commit(tx).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// An owner or an administrator of the space pauses one of its automations, whoever made it. Its owner is told, and lets it go on.
#[utoipa::path(post, operation_id = "pauseSpaceAutomation", path = "/api/v1/workspaces/{id}/automations/{automation_id}/pause",
    tag = "workspaces", params(("id" = Uuid, Path), ("automation_id" = Uuid, Path)),
    responses((status = 204), (status = 403, body = Problem), (status = 404, body = Problem)))]
pub async fn pause_automation(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path((space, id)): Path<(Uuid, Uuid)>,
) -> ApiResult<StatusCode> {
    let mut tx = open(&state, &ctx).await?;
    threads::pause_automation(&mut tx, ctx.scope(), space, id).await?;
    commit(tx).await?;
    Ok(StatusCode::NO_CONTENT)
}
