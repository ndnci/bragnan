//! The texts that Bragnan keeps up to date on a page (ADR-0307). Their pause, their history and "write it now" are those of
//! the automation each of them is.

use axum::{
    Json,
    extract::{Path, Query, State},
    http::StatusCode,
};
use bragnan_agent::usage::instance_currency;
use bragnan_automations::kept::{self, FEATURE, Kept, NewKept};
use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{Tx, db_err};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use crate::{
    auth::Authed,
    error::{ApiResult, Problem},
    state::AppState,
};

#[derive(Serialize, ToSchema)]
#[schema(as = KeptTextHere)]
pub struct KeptDto {
    pub text: Kept,
    /// The currency of what it costs.
    pub currency: String,
}

#[derive(Deserialize, IntoParams)]
pub struct Looked {
    /// It is read by a window in the background: nobody looks at it.
    #[serde(default)]
    pub unseen: bool,
}

fn on(state: &AppState) -> Result<(), Error> {
    if state.cfg.features.has(FEATURE) {
        Ok(())
    } else {
        Err(Error::new(
            ErrorKind::Forbidden,
            "Texts kept up to date are turned off on this instance.",
        ))
    }
}

async fn told(mut tx: Tx, text: Kept) -> ApiResult<Json<KeptDto>> {
    let currency = instance_currency(&mut tx).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(KeptDto { text, currency }))
}

/// What an automation of the caller last wrote. Reading it says that somebody looks: one that waited for that is written again.
#[utoipa::path(get, operation_id = "getKeptText", path = "/api/v1/kept-texts/{id}", tag = "pages",
    params(("id" = Uuid, Path, description = "The automation"), Looked),
    responses((status = 200, body = KeptDto), (status = 403, body = Problem),
        (status = 404, body = Problem, description = "None, or somebody else's")))]
pub async fn get(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Query(looked): Query<Looked>,
) -> ApiResult<Json<KeptDto>> {
    on(&state)?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let text = if looked.unseen {
        kept::get(&mut tx, id).await?
    } else {
        kept::look(&mut tx, id, OffsetDateTime::now_utc()).await?
    };
    told(tx, text).await
}

/// Makes one, and has its first text written at once.
#[utoipa::path(post, operation_id = "createKeptText", path = "/api/v1/kept-texts", tag = "pages", request_body = NewKept,
    responses((status = 201, body = KeptDto), (status = 403, body = Problem), (status = 422, body = Problem)))]
pub async fn create(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<NewKept>,
) -> ApiResult<(StatusCode, Json<KeptDto>)> {
    on(&state)?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let text = kept::create(&mut tx, &req, false, OffsetDateTime::now_utc()).await?;
    Ok((StatusCode::CREATED, told(tx, text).await?))
}

/// Changes one that was made for a page.
#[utoipa::path(put, operation_id = "updateKeptText", path = "/api/v1/kept-texts/{id}", tag = "pages",
    params(("id" = Uuid, Path, description = "The automation")), request_body = NewKept,
    responses((status = 200, body = KeptDto), (status = 403, body = Problem), (status = 404, body = Problem),
        (status = 422, body = Problem)))]
pub async fn update(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<NewKept>,
) -> ApiResult<Json<KeptDto>> {
    on(&state)?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let text = kept::change(&mut tx, id, &req, OffsetDateTime::now_utc()).await?;
    told(tx, text).await
}
