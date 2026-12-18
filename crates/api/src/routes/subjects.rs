//! Subjects and reminders (ADR-0068): the inbox grouped by subject, how each subject reaches the
//! person (at once, a daily digest, or silently), and simple reminders. Everything is the
//! caller's own: another person's subject or reminder is not found.

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use bragnan_automations::reminders::{self, NewReminder, Reminder};
use bragnan_db::db_err;
use bragnan_notify::subjects::{self, Delivery, Subject};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    auth::Authed,
    error::{ApiResult, Problem},
    state::AppState,
};

#[utoipa::path(get, operation_id = "listSubjects", path = "/api/v1/subjects", tag = "notifications",
    responses((status = 200, body = [Subject])))]
pub async fn list(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<Json<Vec<Subject>>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let all = subjects::list(&mut tx).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(all))
}

#[utoipa::path(get, operation_id = "getSubject", path = "/api/v1/subjects/{id}", tag = "notifications",
    params(("id" = Uuid, Path)), responses((status = 200, body = Subject), (status = 404, body = Problem)))]
pub async fn get(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Subject>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let s = subjects::get(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(s))
}

#[derive(Deserialize, ToSchema)]
pub struct SubjectUpdate {
    pub delivery: Delivery,
    /// Local hour of the daily digest (0–23); kept when omitted.
    pub digest_hour: Option<i16>,
}

#[utoipa::path(patch, operation_id = "updateSubject", path = "/api/v1/subjects/{id}", tag = "notifications",
    params(("id" = Uuid, Path)), request_body = SubjectUpdate,
    responses((status = 200, body = Subject), (status = 404, body = Problem), (status = 422, body = Problem)))]
pub async fn update(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<SubjectUpdate>,
) -> ApiResult<Json<Subject>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let s = subjects::set_delivery(&mut tx, id, req.delivery, req.digest_hour).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(s))
}

#[derive(Serialize, ToSchema)]
pub struct SubjectRead {
    pub updated: u64,
}

#[utoipa::path(post, operation_id = "markSubjectRead", path = "/api/v1/subjects/{id}/read", tag = "notifications",
    params(("id" = Uuid, Path)), responses((status = 200, body = SubjectRead), (status = 404, body = Problem)))]
pub async fn mark_read(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<SubjectRead>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let updated = subjects::mark_read(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(SubjectRead { updated }))
}

#[utoipa::path(get, operation_id = "listReminders", path = "/api/v1/reminders", tag = "notifications",
    responses((status = 200, body = [Reminder])))]
pub async fn list_reminders(
    State(state): State<AppState>,
    Authed(ctx): Authed,
) -> ApiResult<Json<Vec<Reminder>>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let all = reminders::list(&mut tx).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(all))
}

#[utoipa::path(post, operation_id = "createReminder", path = "/api/v1/reminders", tag = "notifications",
    request_body = NewReminder, responses((status = 201, body = Reminder), (status = 422, body = Problem)))]
pub async fn create_reminder(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<NewReminder>,
) -> ApiResult<(StatusCode, Json<Reminder>)> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let r = reminders::create(&mut tx, &req, false, OffsetDateTime::now_utc()).await?;
    tx.commit().await.map_err(db_err)?;
    Ok((StatusCode::CREATED, Json(r)))
}

#[utoipa::path(delete, operation_id = "deleteReminder", path = "/api/v1/reminders/{id}", tag = "notifications",
    params(("id" = Uuid, Path)), responses((status = 204), (status = 404, body = Problem)))]
pub async fn delete_reminder(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    reminders::delete(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(StatusCode::NO_CONTENT)
}
