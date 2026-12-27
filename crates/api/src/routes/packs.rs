//! Packs (ADR-0211): what there is, what a file holds, adding one, taking one away, making one. The caller only ever
//! sees their own.

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use bragnan_agent::packs::{self, Candidate, Choice, FEATURE, NewPack, Pack, Removed, View, Which};
use bragnan_core::error::ErrorKind;
use bragnan_core::{Error, access::Capability};
use bragnan_db::db_err;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    auth::Authed,
    error::{ApiResult, Problem},
    state::AppState,
};

fn offered(state: &AppState) -> Result<(), Error> {
    if state.cfg.features.has(FEATURE) {
        return Ok(());
    }
    Err(Error::new(
        ErrorKind::Forbidden,
        "packs are turned off on this instance",
    ))
}

#[derive(Serialize, ToSchema)]
#[schema(as = Packs)]
pub struct PacksDto {
    /// Those that come with Bragnan, then those that came in a file.
    pub packs: Vec<View>,
    /// Off: what was added stays, and can still be taken away.
    pub on: bool,
}

#[utoipa::path(get, operation_id = "listPacks", path = "/api/v1/packs", tag = "packs",
    responses((status = 200, body = PacksDto), (status = 401, body = Problem)))]
pub async fn list(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<Json<PacksDto>> {
    let on = state.cfg.features.has(FEATURE);
    let mut packs = packs::list(&state.db, ctx.scope()).await?;
    if !on {
        packs.retain(|p| p.added_id.is_some());
    }
    Ok(Json(PacksDto { packs, on }))
}

/// What a file holds, whole, and what the caller has of it already. Nothing is kept nor added.
#[utoipa::path(post, operation_id = "readPack", path = "/api/v1/packs/read", tag = "packs", request_body = Pack,
    responses((status = 200, body = View), (status = 403, body = Problem), (status = 422, body = Problem)))]
pub async fn read(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(file): Json<Value>,
) -> ApiResult<Json<View>> {
    offered(&state)?;
    let pack = Pack::from_value(file)?;
    Ok(Json(packs::look(&state.db, ctx.scope(), &pack).await?))
}

#[derive(Deserialize, ToSchema)]
#[schema(as = PackChoice)]
pub struct Add {
    /// One of the list, by its `id`.
    #[serde(default)]
    pub pack: Option<String>,
    /// Or a file.
    #[serde(default)]
    #[schema(value_type = Option<Pack>)]
    pub file: Option<Value>,
    /// The keys of what is added; without it, what is usually added.
    #[serde(default)]
    pub items: Option<Vec<String>>,
    /// The automations of a pack of Bragnan begin at once. Those of a file always arrive paused.
    #[serde(default)]
    pub start: bool,
}

/// Adds what was chosen of a pack, all of it or nothing.
#[utoipa::path(post, operation_id = "addPack", path = "/api/v1/packs", tag = "packs", request_body = Add,
    responses((status = 201, body = View), (status = 403, body = Problem), (status = 404, body = Problem),
        (status = 409, body = Problem), (status = 422, body = Problem)))]
pub async fn add(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<Add>,
) -> ApiResult<(StatusCode, Json<View>)> {
    offered(&state)?;
    let which = match (&req.pack, req.file) {
        (Some(id), None) => Which::Named(id),
        (None, Some(file)) => Which::File(Box::new(Pack::from_value(file)?)),
        _ => return Err(Error::field("pack", "required").into()),
    };
    let choice = Choice {
        items: req.items.as_deref(),
        start: req.start,
        by_agent: false,
    };
    let view = packs::add(&state.db, ctx.scope(), which, choice).await?;
    Ok((StatusCode::CREATED, Json(view)))
}

/// Takes away what a pack brought; what the caller changed since is theirs, and stays.
#[utoipa::path(delete, operation_id = "removePack", path = "/api/v1/packs/{id}", tag = "packs",
    params(("id" = Uuid, Path)),
    responses((status = 200, body = Removed), (status = 404, body = Problem)))]
pub async fn remove(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Removed>> {
    ctx.require(Capability::Write)?;
    let scope = ctx.scope();
    let mut tx = state.db.scoped(scope).await?;
    let removed = packs::remove(&mut tx, scope, id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(removed))
}

/// What the caller has that could go in a pack, and why the rest cannot.
#[utoipa::path(get, operation_id = "packParts", path = "/api/v1/packs/parts", tag = "packs",
    responses((status = 200, body = Vec<Candidate>), (status = 401, body = Problem)))]
pub async fn parts(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<Json<Vec<Candidate>>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let all = packs::candidates(&mut tx).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(all))
}

/// The file of a pack made from what the caller has. Nothing is kept here, and nothing is sent.
#[utoipa::path(post, operation_id = "makePack", path = "/api/v1/packs/make", tag = "packs", request_body = NewPack,
    responses((status = 200, body = Pack), (status = 403, body = Problem), (status = 413, body = Problem),
        (status = 422, body = Problem)))]
pub async fn make(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(new): Json<NewPack>,
) -> ApiResult<Json<Pack>> {
    offered(&state)?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let pack = packs::make(&mut tx, new).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(pack))
}
