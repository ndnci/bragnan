//! Teaching a small model one task (ADR-0114, level 2): the examples, read and corrected by the person, then
//! sent by them to a training service. The worker writes and follows; the screen asks again meanwhile.

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use bragnan_agent::teaching::services::Service;
use bragnan_agent::teaching::{self, Example, ExampleChange, New, NewExample, SendTo, Teaching};
use bragnan_core::Error;
use bragnan_core::access::Capability;
use bragnan_db::db_err;
use bragnan_identity::session::AuthContext;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    auth::Authed,
    error::{ApiResult, Problem},
    state::AppState,
};

/// A small model a service can start from.
#[derive(Serialize, ToSchema)]
pub struct TeachingBase {
    pub id: &'static str,
    pub name: &'static str,
}

/// A service an administrator set up.
#[derive(Serialize, ToSchema)]
pub struct TeachingService {
    pub id: Service,
    pub bases: Vec<TeachingBase>,
    /// Any other model of Hugging Face can be named.
    pub any_base: bool,
    /// What everyone's trainings may still cost there these thirty days, in millionths of a US dollar;
    /// none where nothing is billed.
    pub left_micros: Option<i64>,
}

#[derive(Serialize, ToSchema)]
pub struct Teachings {
    /// Where a small model can be trained; none until an administrator sets one up.
    pub services: Vec<TeachingService>,
    /// Latest first.
    pub teachings: Vec<Teaching>,
}

/// One, with its examples.
#[derive(Serialize, ToSchema)]
pub struct TeachingDetail {
    #[serde(flatten)]
    pub teaching: Teaching,
    /// Oldest first.
    pub list: Vec<Example>,
}

#[derive(Deserialize, ToSchema)]
#[schema(as = RenameTeaching)]
pub struct Rename {
    pub name: String,
}

#[derive(Deserialize, ToSchema)]
#[schema(as = MoreExamples)]
pub struct More {
    /// How many to add.
    pub examples: i32,
}

/// A model of one's own, trained on the account of the instance.
fn may(ctx: &AuthContext) -> Result<(), Error> {
    if ctx.can(Capability::OwnModels) {
        Ok(())
    } else {
        Err(Error::forbidden())
    }
}

#[utoipa::path(get, operation_id = "listTeachings", path = "/api/v1/teachings", tag = "agent",
    responses((status = 200, body = Teachings)))]
pub async fn list(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<Json<Teachings>> {
    let cfg = &state.cfg.teaching;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let teachings = teaching::list(&mut tx).await?;
    let left = teaching::left_this_month(&mut tx, cfg).await?;
    tx.commit().await.map_err(db_err)?;
    let there = [
        (Service::Localai, cfg.localai.is_some()),
        (Service::Together, cfg.together.is_some()),
    ];
    let services = there
        .into_iter()
        .filter(|(_, on)| *on)
        .map(|(id, _)| TeachingService {
            id,
            bases: id
                .bases()
                .iter()
                .map(|(id, name)| TeachingBase { id, name })
                .collect(),
            any_base: id == Service::Localai,
            left_micros: left.filter(|_| id == Service::Together),
        })
        .collect();
    Ok(Json(Teachings { services, teachings }))
}

/// Has examples written by the person's main model. The answer comes at once: `status` says where it is.
#[utoipa::path(post, operation_id = "startTeaching", path = "/api/v1/teachings", tag = "agent",
    request_body = New,
    responses((status = 202, body = Teaching), (status = 403, body = Problem), (status = 409, body = Problem),
              (status = 422, body = Problem)))]
pub async fn start(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<New>,
) -> ApiResult<(StatusCode, Json<Teaching>)> {
    may(&ctx)?;
    let t = teaching::start(&state.db, ctx.scope(), &req).await?;
    Ok((StatusCode::ACCEPTED, Json(t)))
}

#[utoipa::path(get, operation_id = "getTeaching", path = "/api/v1/teachings/{id}", tag = "agent",
    params(("id" = Uuid, Path)),
    responses((status = 200, body = TeachingDetail), (status = 404, body = Problem)))]
pub async fn get(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<TeachingDetail>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let teaching = teaching::get(&mut tx, id).await?;
    let list = teaching::examples(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(TeachingDetail { teaching, list }))
}

#[utoipa::path(patch, operation_id = "renameTeaching", path = "/api/v1/teachings/{id}", tag = "agent",
    params(("id" = Uuid, Path)), request_body = Rename,
    responses((status = 200, body = Teaching), (status = 404, body = Problem), (status = 422, body = Problem)))]
pub async fn rename(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<Rename>,
) -> ApiResult<Json<Teaching>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let t = teaching::rename(&mut tx, id, &req.name).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(t))
}

/// Deletes it with its examples. What the service made stays at the service.
#[utoipa::path(delete, operation_id = "deleteTeaching", path = "/api/v1/teachings/{id}", tag = "agent",
    params(("id" = Uuid, Path)),
    responses((status = 204), (status = 404, body = Problem), (status = 409, body = Problem)))]
pub async fn remove(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    teaching::delete(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(StatusCode::NO_CONTENT)
}

/// Stops the writing, whose examples stay, or the training, here and at its service.
#[utoipa::path(post, operation_id = "stopTeaching", path = "/api/v1/teachings/{id}/stop", tag = "agent",
    params(("id" = Uuid, Path)),
    responses((status = 200, body = Teaching), (status = 404, body = Problem)))]
pub async fn stop(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Teaching>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let t = teaching::stop(&mut tx, ctx.scope(), id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(t))
}

/// Has more examples written.
#[utoipa::path(post, operation_id = "writeMoreExamples", path = "/api/v1/teachings/{id}/more", tag = "agent",
    params(("id" = Uuid, Path)), request_body = More,
    responses((status = 202, body = Teaching), (status = 403, body = Problem), (status = 404, body = Problem),
              (status = 409, body = Problem), (status = 422, body = Problem)))]
pub async fn more(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<More>,
) -> ApiResult<(StatusCode, Json<Teaching>)> {
    may(&ctx)?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let t = teaching::write_more(&mut tx, ctx.scope(), id, req.examples).await?;
    tx.commit().await.map_err(db_err)?;
    Ok((StatusCode::ACCEPTED, Json(t)))
}

/// Adds an example the person writes.
#[utoipa::path(post, operation_id = "addTeachingExample", path = "/api/v1/teachings/{id}/examples", tag = "agent",
    params(("id" = Uuid, Path)), request_body = NewExample,
    responses((status = 201, body = Example), (status = 404, body = Problem), (status = 409, body = Problem),
              (status = 422, body = Problem)))]
pub async fn add(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<NewExample>,
) -> ApiResult<(StatusCode, Json<Example>)> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let e = teaching::add(&mut tx, ctx.scope(), id, &req).await?;
    tx.commit().await.map_err(db_err)?;
    Ok((StatusCode::CREATED, Json(e)))
}

/// Corrects an example, leaves it out, or takes it back.
#[utoipa::path(patch, operation_id = "changeTeachingExample", path = "/api/v1/teachings/{id}/examples/{example}",
    tag = "agent", params(("id" = Uuid, Path), ("example" = Uuid, Path)), request_body = ExampleChange,
    responses((status = 200, body = Example), (status = 404, body = Problem), (status = 409, body = Problem),
              (status = 422, body = Problem)))]
pub async fn change(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path((id, example)): Path<(Uuid, Uuid)>,
    Json(req): Json<ExampleChange>,
) -> ApiResult<Json<Example>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let e = teaching::change(&mut tx, id, example, &req).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(e))
}

/// Sends the kept examples to a training service, which starts only when its price is under both limits.
#[utoipa::path(post, operation_id = "sendTeaching", path = "/api/v1/teachings/{id}/send", tag = "agent",
    params(("id" = Uuid, Path)), request_body = SendTo,
    responses((status = 202, body = Teaching), (status = 403, body = Problem), (status = 404, body = Problem),
              (status = 409, body = Problem), (status = 422, body = Problem)))]
pub async fn send(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<SendTo>,
) -> ApiResult<(StatusCode, Json<Teaching>)> {
    may(&ctx)?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let t = teaching::send(&mut tx, ctx.scope(), &state.cfg.teaching, id, &req).await?;
    tx.commit().await.map_err(db_err)?;
    Ok((StatusCode::ACCEPTED, Json(t)))
}
