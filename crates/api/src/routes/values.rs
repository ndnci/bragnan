//! Data that the widgets of pages share (ADR-0285), some of it read in an API its owner connected (ADR-0289).

use axum::{
    Json,
    extract::{Path, Query, State},
    http::StatusCode,
};
use bragnan_db::db_err;
// `Value` alone would be any JSON in the API document.
use bragnan_core::error::{Error, ErrorKind};
use bragnan_identity::session::AuthContext;
use bragnan_pages::values::{self, Request, Source, Value as PageValue};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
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
    let mut made = values::create(&mut tx, &req).await?;
    if chosen(&req) {
        values::approve(&mut tx, made.id).await?;
        made = values::get(&mut tx, made.id).await?;
    }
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
    let mut value = values::update(&mut tx, id, &req).await?;
    if chosen(&req) {
        values::approve(&mut tx, id).await?;
        value = values::get(&mut tx, id).await?;
    }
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

/// The person chose this address of an API themselves: it is read without asking them each time.
fn chosen(req: &Request) -> bool {
    matches!(req.source, Some(Some(Source::Api { .. })))
}

fn not_too_often(state: &AppState, ctx: &AuthContext) -> Result<(), Error> {
    if state.app_call_limiter.check(&format!("values|{}", ctx.user_id)) {
        Ok(())
    } else {
        Err(Error::new(
            ErrorKind::RateLimited,
            "Too many readings in a row. Try again in a minute.",
        ))
    }
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct ReadPageValue {
    /// The person asks for it: at once, even after it failed, and they agree that this address is read.
    #[serde(default)]
    pub pressed: bool,
}

/// Reads it again in its API when it is time, with the key of its owner: for a screen of theirs that shows it.
#[utoipa::path(post, operation_id = "readPageValue", path = "/api/v1/values/{id}/read", tag = "pages",
    params(("id" = Uuid, Path)), request_body = ReadPageValue,
    responses((status = 200, body = PageValue, description = "As it is now; why it could not be read is in `reading`"),
        (status = 403, body = Problem), (status = 404, body = Problem), (status = 422, body = Problem),
        (status = 429, body = Problem)))]
pub async fn read_again(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<ReadPageValue>,
) -> ApiResult<Json<PageValue>> {
    open(&state, &ctx).await?.commit().await.map_err(db_err)?;
    not_too_often(&state, &ctx)?;
    Ok(Json(
        super::live::live(&state, &ctx)
            .read_value(id, req.pressed)
            .await?,
    ))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct TryPageValue {
    /// An API of the person.
    pub connection_id: Uuid,
    /// `/v1/stations/12?units=metric`
    pub path: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct TriedPageValue {
    /// What it answered, its long lists and texts cut: the person presses the value they want in it.
    #[schema(value_type = Option<serde_json::Value>)]
    pub answer: Option<serde_json::Value>,
    /// Why there is nothing: the codes of `LiveView`.
    pub problem: Option<String>,
}

/// What an API of the person answers at an address, before data is made from it. It only reads.
#[utoipa::path(post, operation_id = "tryPageValue", path = "/api/v1/values/try", tag = "pages", request_body = TryPageValue,
    responses((status = 200, body = TriedPageValue), (status = 403, body = Problem), (status = 404, body = Problem),
        (status = 422, body = Problem), (status = 429, body = Problem)))]
pub async fn try_address(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<TryPageValue>,
) -> ApiResult<Json<TriedPageValue>> {
    open(&state, &ctx).await?.commit().await.map_err(db_err)?;
    not_too_often(&state, &ctx)?;
    let path = req.path.trim();
    if path.len() > 2_000 || !path.starts_with('/') || path.chars().any(char::is_control) {
        return Err(Error::field("path", "invalid").into());
    }
    let (answer, problem) = match super::live::live(&state, &ctx)
        .try_value(req.connection_id, path)
        .await?
    {
        Ok(answer) => (Some(answer), None),
        Err(code) => (None, Some(code)),
    };
    Ok(Json(TriedPageValue { answer, problem }))
}
