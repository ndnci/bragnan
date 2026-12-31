//! Data that the widgets of pages share (ADR-0285).

use axum::{
    Json,
    extract::{Path, Query, State},
    http::StatusCode,
};
use bragnan_db::db_err;
// `Value` alone would be any JSON in the API document.
use bragnan_pages::values::{self, Request, Value as PageValue};
use serde::Deserialize;
use utoipa::IntoParams;
use uuid::Uuid;

use super::pages::open;
use crate::{
    auth::Authed,
    error::{ApiResult, Problem},
    state::AppState,
};

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct ValuesQuery {
    /// Only what this page can use; of somebody else's, only what it uses.
    pub page: Option<Uuid>,
}

#[utoipa::path(get, operation_id = "listPageValues", path = "/api/v1/values", tag = "pages", params(ValuesQuery),
    responses((status = 200, body = Vec<PageValue>, description = "With what each is worth now"),
        (status = 403, body = Problem), (status = 404, body = Problem)))]
pub async fn list(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Query(q): Query<ValuesQuery>,
) -> ApiResult<Json<Vec<PageValue>>> {
    let mut tx = open(&state, &ctx).await?;
    let all = match q.page {
        Some(page) => values::on_page(&mut tx, page).await?,
        None => values::list(&mut tx).await?,
    };
    tx.commit().await.map_err(db_err)?;
    Ok(Json(all))
}

#[utoipa::path(post, operation_id = "createPageValue", path = "/api/v1/values", tag = "pages", request_body = Request,
    responses((status = 201, body = PageValue), (status = 403, body = Problem), (status = 422, body = Problem)))]
pub async fn create(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<Request>,
) -> ApiResult<(StatusCode, Json<PageValue>)> {
    let mut tx = open(&state, &ctx).await?;
    let made = values::create(&mut tx, &req).await?;
    tx.commit().await.map_err(db_err)?;
    Ok((StatusCode::CREATED, Json(made)))
}

/// Changes what it is worth, or what it is: that is for its owner alone.
#[utoipa::path(patch, operation_id = "updatePageValue", path = "/api/v1/values/{id}", tag = "pages",
    params(("id" = Uuid, Path)), request_body = Request,
    responses((status = 200, body = PageValue), (status = 403, body = Problem), (status = 404, body = Problem),
        (status = 422, body = Problem)))]
pub async fn update(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<Request>,
) -> ApiResult<Json<PageValue>> {
    let mut tx = open(&state, &ctx).await?;
    let value = values::update(&mut tx, id, &req).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(value))
}

#[utoipa::path(delete, operation_id = "deletePageValue", path = "/api/v1/values/{id}", tag = "pages",
    params(("id" = Uuid, Path)),
    responses((status = 204), (status = 403, body = Problem), (status = 404, body = Problem),
        (status = 409, body = Problem, description = "Another one is worked out from it")))]
pub async fn delete(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    let mut tx = open(&state, &ctx).await?;
    values::delete(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(StatusCode::NO_CONTENT)
}
