//! A member's own backups (ADR-0136): the list, one more, going back to one. Those of the whole instance are
//! in `server`.

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use bragnan_backups::{self as backups, Backup, Backups, Restore};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

use super::server::{confirm, sign_in};
use crate::{
    auth::Authed,
    error::{ApiResult, Problem},
    state::AppState,
};

fn backups_of(state: &AppState) -> Backups {
    Backups {
        db: state.db.clone(),
        stores: state.files.clone(),
        env: state.envelope.clone(),
    }
}

#[derive(Serialize, ToSchema)]
#[schema(as = MemberBackups)]
pub struct List {
    /// Newest first.
    pub backups: Vec<Backup>,
    /// The last times you went back to one, newest first.
    pub restores: Vec<Restore>,
    /// How many of those you ask for are kept at once.
    pub at_most: i64,
    /// Going back needs the password typed again (the sign-in is not recent). Accounts without a password
    /// sign in again instead.
    pub needs_password: bool,
    pub has_password: bool,
}

/// Your backups: everything you have in Bragnan at one moment.
#[utoipa::path(get, operation_id = "listMemberBackups", path = "/api/v1/backups", tag = "backups",
    responses((status = 200, body = List)))]
pub async fn list(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<Json<List>> {
    let (recent, has_password) = sign_in(&state, &ctx).await?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let out = List {
        backups: backups::list(&mut tx).await?,
        restores: backups::restores(&mut tx).await?,
        at_most: backups::ASKED,
        needs_password: !recent,
        has_password,
    };
    tx.commit().await.map_err(bragnan_db::db_err)?;
    Ok(Json(out))
}

/// Backs up everything you have, now. It is made by the worker: read the list again to follow it.
#[utoipa::path(post, operation_id = "createMemberBackup", path = "/api/v1/backups", tag = "backups",
    responses((status = 202, body = Backup), (status = 409, body = Problem)))]
pub async fn create(
    State(state): State<AppState>,
    Authed(ctx): Authed,
) -> ApiResult<(StatusCode, Json<Backup>)> {
    let made = backups::ask(&backups_of(&state), ctx.scope()).await?;
    Ok((StatusCode::ACCEPTED, Json(made)))
}

/// Deletes a backup. What you have does not change.
#[utoipa::path(delete, operation_id = "deleteMemberBackup", path = "/api/v1/backups/{id}", tag = "backups",
    params(("id" = Uuid, Path)),
    responses((status = 204), (status = 404, body = Problem), (status = 409, body = Problem)))]
pub async fn delete(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    backups::delete(&backups_of(&state), ctx.scope(), id).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize, ToSchema)]
#[schema(as = RestoreMemberBackup)]
pub struct RestoreRequest {
    /// Your password, when the sign-in is not recent (`needs_password`).
    pub password: Option<String>,
}

/// Goes back to a backup: everything you have becomes what it was then. The present is backed up first, to
/// come back from it.
#[utoipa::path(post, operation_id = "restoreMemberBackup", path = "/api/v1/backups/{id}/restore", tag = "backups",
    params(("id" = Uuid, Path)), request_body = RestoreRequest,
    responses((status = 202, body = Restore), (status = 404, body = Problem), (status = 409, body = Problem),
              (status = 422, body = Problem), (status = 429, body = Problem)))]
pub async fn restore(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<RestoreRequest>,
) -> ApiResult<(StatusCode, Json<Restore>)> {
    confirm(&state, &ctx, req.password).await?;
    let started = backups::go_back(&backups_of(&state), ctx.scope(), id).await?;
    Ok((StatusCode::ACCEPTED, Json(started)))
}
