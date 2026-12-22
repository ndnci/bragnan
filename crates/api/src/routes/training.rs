//! Training (ADR-0114): the person's own models, what they were measured to be worth, and their uses. The
//! worker does the work; the screen asks again while something is going on.

use axum::{
    Json,
    extract::{Path, Query, State},
    http::StatusCode,
};
use bragnan_agent::training::{self, Ask, Missing, New, Prediction, Table, Training};
use bragnan_core::Error;
use bragnan_core::access::Capability;
use bragnan_core::error::ErrorKind;
use bragnan_db::db_err;
use bragnan_identity::session::AuthContext;
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use crate::{
    auth::Authed,
    error::{ApiResult, Problem},
    state::AppState,
};

#[derive(Serialize, ToSchema)]
pub struct Trainings {
    /// What keeps a model from being trained here now.
    pub missing: Option<Missing>,
    /// Latest first.
    pub trainings: Vec<Training>,
}

/// A training, with the latest uses of its model.
#[derive(Serialize, ToSchema)]
pub struct TrainingDetail {
    #[serde(flatten)]
    pub training: Training,
    pub predictions: Vec<Prediction>,
}

#[derive(Deserialize, IntoParams)]
pub struct TableQuery {
    /// A file of Files.
    pub file_id: Uuid,
}

#[derive(Deserialize, ToSchema)]
#[schema(as = RenameTraining)]
pub struct Rename {
    pub name: String,
}

async fn missing(state: &AppState, ctx: &AuthContext) -> Result<Option<Missing>, Error> {
    let on = super::sandbox::features_on(state, ctx.scope()).await?;
    Ok(training::kit(&state.db, on.workshop).await?.err())
}

/// Training runs programs of the workshop: the same role, and what it needs must be there.
async fn may_work(state: &AppState, ctx: &AuthContext) -> Result<(), Error> {
    if !ctx.can(Capability::Workshop) {
        return Err(Error::forbidden());
    }
    match missing(state, ctx).await? {
        None => Ok(()),
        Some(_) => Err(Error::new(
            ErrorKind::Conflict,
            "Training needs the workshop and its machine learning kit.",
        )),
    }
}

async fn detail(state: &AppState, ctx: &AuthContext, id: Uuid) -> Result<TrainingDetail, Error> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let training = training::get(&mut tx, id).await?;
    let predictions = training::predictions(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(TrainingDetail {
        training,
        predictions,
    })
}

#[utoipa::path(get, operation_id = "listTrainings", path = "/api/v1/trainings", tag = "agent",
    responses((status = 200, body = Trainings)))]
pub async fn list(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<Json<Trainings>> {
    let missing = missing(&state, &ctx).await?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let trainings = training::list(&mut tx).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(Trainings { missing, trainings }))
}

/// The columns of a table of Files, to choose what to foresee.
#[utoipa::path(get, operation_id = "readTrainingTable", path = "/api/v1/trainings/table", tag = "agent",
    params(TableQuery),
    responses((status = 200, body = Table), (status = 404, body = Problem), (status = 422, body = Problem)))]
pub async fn table(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Query(q): Query<TableQuery>,
) -> ApiResult<Json<Table>> {
    let (table, _) = training::table(&state.db, &state.files, ctx.scope(), q.file_id).await?;
    Ok(Json(table))
}

/// Trains a model. The answer comes at once: `status` says when it is finished.
#[utoipa::path(post, operation_id = "startTraining", path = "/api/v1/trainings", tag = "agent",
    request_body = New,
    responses((status = 202, body = Training), (status = 403, body = Problem), (status = 404, body = Problem),
              (status = 409, body = Problem), (status = 422, body = Problem)))]
pub async fn start(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<New>,
) -> ApiResult<(StatusCode, Json<Training>)> {
    may_work(&state, &ctx).await?;
    let t = training::start(&state.db, &state.files, ctx.scope(), &req, None).await?;
    Ok((StatusCode::ACCEPTED, Json(t)))
}

#[utoipa::path(get, operation_id = "getTraining", path = "/api/v1/trainings/{id}", tag = "agent",
    params(("id" = Uuid, Path)),
    responses((status = 200, body = TrainingDetail), (status = 404, body = Problem)))]
pub async fn get(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<TrainingDetail>> {
    Ok(Json(detail(&state, &ctx, id).await?))
}

#[utoipa::path(patch, operation_id = "renameTraining", path = "/api/v1/trainings/{id}", tag = "agent",
    params(("id" = Uuid, Path)), request_body = Rename,
    responses((status = 200, body = Training), (status = 404, body = Problem), (status = 422, body = Problem)))]
pub async fn rename(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<Rename>,
) -> ApiResult<Json<Training>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let t = training::rename(&mut tx, id, &req.name).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(t))
}

/// Deletes a training and its report. The model stays in Files.
#[utoipa::path(delete, operation_id = "deleteTraining", path = "/api/v1/trainings/{id}", tag = "agent",
    params(("id" = Uuid, Path)),
    responses((status = 204), (status = 404, body = Problem)))]
pub async fn remove(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    training::delete(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(post, operation_id = "stopTraining", path = "/api/v1/trainings/{id}/stop", tag = "agent",
    params(("id" = Uuid, Path)),
    responses((status = 200, body = Training), (status = 404, body = Problem)))]
pub async fn stop(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Training>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let t = training::stop(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(t))
}

/// Asks the model: for a table of Files, or a few rows typed by hand.
#[utoipa::path(post, operation_id = "askTrainedModel", path = "/api/v1/trainings/{id}/predictions", tag = "agent",
    params(("id" = Uuid, Path)), request_body = Ask,
    responses((status = 202, body = Prediction), (status = 403, body = Problem), (status = 404, body = Problem),
              (status = 409, body = Problem), (status = 422, body = Problem), (status = 429, body = Problem)))]
pub async fn ask(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<Ask>,
) -> ApiResult<(StatusCode, Json<Prediction>)> {
    may_work(&state, &ctx).await?;
    let p = training::ask(&state.db, &state.files, ctx.scope(), id, &req).await?;
    Ok((StatusCode::ACCEPTED, Json(p)))
}
