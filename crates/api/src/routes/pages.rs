//! Pages people arrange (ADR-0260): each person sees and changes only their own.

use axum::{
    Json,
    extract::{Path, Query, State},
    http::{HeaderValue, StatusCode, header},
    response::Response,
};
use bragnan_core::access::Capability;
use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{Tx, db_err};
use bragnan_identity::avatar::StoredPicture;
use bragnan_pages::habits::Habits;
use bragnan_pages::people::PagePeople;
use bragnan_pages::history::{self, Version};
use bragnan_pages::items::ItemRequest;
use bragnan_pages::picture::{self, PictureRequest, Stored};
use bragnan_pages::{self as pages, FEATURE, Page, PageRequest, Place, TileRequest};
use serde::Deserialize;
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use crate::{
    auth::Authed,
    error::{ApiResult, Problem},
    routes::avatars::serve,
    state::AppState,
};

pub(crate) async fn open(
    state: &AppState,
    ctx: &bragnan_identity::session::AuthContext,
) -> Result<Tx, Error> {
    if !state.cfg.features.has(FEATURE) {
        return Err(Error::new(
            ErrorKind::Forbidden,
            "Pages are turned off on this instance.",
        ));
    }
    state.db.scoped(ctx.scope()).await
}

async fn commit(tx: Tx) -> Result<(), Error> {
    tx.commit().await.map_err(db_err)
}

#[utoipa::path(get, operation_id = "listPages", path = "/api/v1/pages", tag = "pages",
    responses((status = 200, body = Vec<Page>, description = "Of an answer or a note, only the first words"),
        (status = 403, body = Problem)))]
pub async fn list(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<Json<Vec<Page>>> {
    let mut tx = open(&state, &ctx).await?;
    let all = pages::list(&mut tx).await?;
    commit(tx).await?;
    Ok(Json(all))
}

#[utoipa::path(post, operation_id = "createPage", path = "/api/v1/pages", tag = "pages", request_body = PageRequest,
    responses((status = 201, body = Page), (status = 403, body = Problem), (status = 422, body = Problem)))]
pub async fn create(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<PageRequest>,
) -> ApiResult<(StatusCode, Json<Page>)> {
    let mut tx = open(&state, &ctx).await?;
    let here = pages::Here {
        has: &|switch| state.cfg.features.has(switch),
        may_connect: ctx.can(Capability::Connect),
    };
    let made = pages::create(&mut tx, &req, &here).await?;
    commit(tx).await?;
    Ok((StatusCode::CREATED, Json(made)))
}

#[utoipa::path(get, operation_id = "getPage", path = "/api/v1/pages/{id}", tag = "pages", params(("id" = Uuid, Path)),
    responses((status = 200, body = Page), (status = 403, body = Problem), (status = 404, body = Problem)))]
pub async fn get(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Page>> {
    let mut tx = open(&state, &ctx).await?;
    let page = pages::get(&mut tx, id).await?;
    commit(tx).await?;
    Ok(Json(page))
}

#[utoipa::path(patch, operation_id = "updatePage", path = "/api/v1/pages/{id}", tag = "pages",
    params(("id" = Uuid, Path)), request_body = PageRequest,
    responses((status = 200, body = Page), (status = 403, body = Problem), (status = 404, body = Problem),
        (status = 422, body = Problem)))]
pub async fn update(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<PageRequest>,
) -> ApiResult<Json<Page>> {
    let mut tx = open(&state, &ctx).await?;
    let page = pages::update(&mut tx, id, &req).await?;
    commit(tx).await?;
    Ok(Json(page))
}

#[utoipa::path(delete, operation_id = "deletePage", path = "/api/v1/pages/{id}", tag = "pages",
    params(("id" = Uuid, Path)),
    responses((status = 204), (status = 403, body = Problem), (status = 404, body = Problem)))]
pub async fn delete(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    let mut tx = open(&state, &ctx).await?;
    pages::delete(&mut tx, id).await?;
    commit(tx).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(post, operation_id = "addPageTile", path = "/api/v1/pages/{id}/tiles", tag = "pages",
    params(("id" = Uuid, Path)), request_body = TileRequest,
    responses((status = 201, body = Page), (status = 403, body = Problem), (status = 404, body = Problem),
        (status = 422, body = Problem)))]
pub async fn add_tile(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<TileRequest>,
) -> ApiResult<(StatusCode, Json<Page>)> {
    let mut tx = open(&state, &ctx).await?;
    let (page, _) = pages::add(&mut tx, id, &req).await?;
    commit(tx).await?;
    Ok((StatusCode::CREATED, Json(page)))
}

#[utoipa::path(patch, operation_id = "updatePageTile", path = "/api/v1/pages/{id}/tiles/{tile_id}", tag = "pages",
    params(("id" = Uuid, Path), ("tile_id" = Uuid, Path)), request_body = TileRequest,
    responses((status = 200, body = Page), (status = 403, body = Problem), (status = 404, body = Problem),
        (status = 422, body = Problem)))]
pub async fn update_tile(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path((id, tile)): Path<(Uuid, Uuid)>,
    Json(req): Json<TileRequest>,
) -> ApiResult<Json<Page>> {
    let mut tx = open(&state, &ctx).await?;
    let page = pages::change(&mut tx, id, tile, &req).await?;
    commit(tx).await?;
    Ok(Json(page))
}

#[utoipa::path(delete, operation_id = "deletePageTile", path = "/api/v1/pages/{id}/tiles/{tile_id}", tag = "pages",
    params(("id" = Uuid, Path), ("tile_id" = Uuid, Path)),
    responses((status = 200, body = Page), (status = 403, body = Problem), (status = 404, body = Problem)))]
pub async fn delete_tile(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path((id, tile)): Path<(Uuid, Uuid)>,
) -> ApiResult<Json<Page>> {
    let mut tx = open(&state, &ctx).await?;
    let page = pages::remove(&mut tx, id, tile).await?;
    commit(tx).await?;
    Ok(Json(page))
}

#[utoipa::path(patch, operation_id = "changePageItem", path = "/api/v1/pages/{id}/tiles/{tile_id}/items", tag = "pages",
    params(("id" = Uuid, Path), ("tile_id" = Uuid, Path)), request_body = ItemRequest,
    responses((status = 200, body = Page, description = "Ticks, adds or takes away one line of a checklist, votes in a poll, says that a habit was done, or passes, exchanges or ends a turn"),
        (status = 403, body = Problem), (status = 404, body = Problem), (status = 409, body = Problem), (status = 422, body = Problem)))]
pub async fn change_item(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path((id, tile)): Path<(Uuid, Uuid)>,
    Json(req): Json<ItemRequest>,
) -> ApiResult<Json<Page>> {
    let mut tx = open(&state, &ctx).await?;
    let page = pages::items::act(&mut tx, id, tile, &req).await?;
    commit(tx).await?;
    Ok(Json(page))
}

/// The days the caller did the habits of a widget, over a year. Nobody else's are ever given.
#[utoipa::path(get, operation_id = "getPageHabits", path = "/api/v1/pages/{id}/tiles/{tile_id}/habits", tag = "pages",
    params(("id" = Uuid, Path), ("tile_id" = Uuid, Path)),
    responses((status = 200, body = Habits), (status = 403, body = Problem), (status = 404, body = Problem)))]
pub async fn habits(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path((id, tile)): Path<(Uuid, Uuid)>,
) -> ApiResult<Json<Habits>> {
    let mut tx = open(&state, &ctx).await?;
    let days = pages::habits::days(&mut tx, id, tile).await?;
    commit(tx).await?;
    Ok(Json(days))
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct PeopleQuery {
    /// What their name holds.
    pub q: Option<String>,
}

/// Whom a widget of turns can name (ADR-0308): who can open the page, and those of the shared spaces of its owner that the
/// caller is in. Nobody for who only sees the page.
#[utoipa::path(get, operation_id = "listPagePeople", path = "/api/v1/pages/{id}/people", tag = "pages",
    params(("id" = Uuid, Path), PeopleQuery),
    responses((status = 200, body = PagePeople), (status = 404, body = Problem)))]
pub async fn people(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Query(q): Query<PeopleQuery>,
) -> ApiResult<Json<PagePeople>> {
    let mut tx = open(&state, &ctx).await?;
    pages::get(&mut tx, id).await?;
    let people = pages::people::offered(&mut tx, id, q.q.as_deref().unwrap_or_default()).await?;
    commit(tx).await?;
    Ok(Json(people))
}

#[derive(Deserialize, ToSchema)]
pub struct PageTurnNoticesRequest {
    pub on: bool,
}

/// The caller, who takes turns in a widget, wants to be told of theirs, or no longer (ADR-0308).
#[utoipa::path(put, operation_id = "setPageTurnNotices", path = "/api/v1/pages/{id}/tiles/{tile_id}/turn-notices", tag = "pages",
    params(("id" = Uuid, Path), ("tile_id" = Uuid, Path)), request_body = PageTurnNoticesRequest,
    responses((status = 200, body = Page), (status = 404, body = Problem)))]
pub async fn turn_notices(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path((id, tile)): Path<(Uuid, Uuid)>,
    Json(req): Json<PageTurnNoticesRequest>,
) -> ApiResult<Json<Page>> {
    let mut tx = open(&state, &ctx).await?;
    let page = pages::people::tell_me(&mut tx, id, tile, req.on).await?;
    commit(tx).await?;
    Ok(Json(page))
}

#[derive(Deserialize, ToSchema)]
pub struct PagePlacesRequest {
    /// Every tile of the page, none covering another.
    pub places: Vec<Place>,
}

#[utoipa::path(put, operation_id = "arrangePage", path = "/api/v1/pages/{id}/places", tag = "pages",
    params(("id" = Uuid, Path)), request_body = PagePlacesRequest,
    responses((status = 200, body = Page), (status = 403, body = Problem), (status = 404, body = Problem),
        (status = 409, body = Problem, description = "A tile was added or removed meanwhile"),
        (status = 422, body = Problem)))]
pub async fn arrange(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<PagePlacesRequest>,
) -> ApiResult<Json<Page>> {
    let mut tx = open(&state, &ctx).await?;
    let page = pages::arrange(&mut tx, id, &req.places).await?;
    commit(tx).await?;
    Ok(Json(page))
}

/// What a page was before each change, the last one first (ADR-0291). Somebody a page is shared with only has what they changed.
#[utoipa::path(get, operation_id = "listPageVersions", path = "/api/v1/pages/{id}/versions", tag = "pages",
    params(("id" = Uuid, Path)),
    responses((status = 200, body = Vec<Version>), (status = 403, body = Problem), (status = 404, body = Problem)))]
pub async fn versions(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Vec<Version>>> {
    let mut tx = open(&state, &ctx).await?;
    let all = history::list(&mut tx, id).await?;
    commit(tx).await?;
    Ok(Json(all))
}

/// Puts a page back as it was then. What it was until now becomes a version too.
#[utoipa::path(post, operation_id = "restorePageVersion", path = "/api/v1/pages/{id}/versions/{version_id}/restore",
    tag = "pages", params(("id" = Uuid, Path), ("version_id" = Uuid, Path)),
    responses((status = 200, body = Page), (status = 403, body = Problem), (status = 404, body = Problem)))]
pub async fn restore(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path((id, version)): Path<(Uuid, Uuid)>,
) -> ApiResult<Json<Page>> {
    let mut tx = open(&state, &ctx).await?;
    let page = history::go_back(&mut tx, id, Some(version)).await?;
    commit(tx).await?;
    Ok(Json(page))
}

/// Puts a picture of Files behind a page, or changes how the one it has is shown.
#[utoipa::path(put, operation_id = "setPagePicture", path = "/api/v1/pages/{id}/picture", tag = "pages",
    params(("id" = Uuid, Path)), request_body = PictureRequest,
    responses((status = 200, body = Page), (status = 403, body = Problem), (status = 404, body = Problem),
        (status = 422, body = Problem)))]
pub async fn set_picture(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<PictureRequest>,
) -> ApiResult<Json<Page>> {
    commit(open(&state, &ctx).await?).await?;
    Ok(Json(
        picture::put(&state.db, ctx.scope(), &state.files, id, &req).await?,
    ))
}

#[utoipa::path(delete, operation_id = "deletePagePicture", path = "/api/v1/pages/{id}/picture", tag = "pages",
    params(("id" = Uuid, Path)),
    responses((status = 200, body = Page), (status = 403, body = Problem), (status = 404, body = Problem)))]
pub async fn delete_picture(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Page>> {
    let mut tx = open(&state, &ctx).await?;
    let page = picture::remove(&mut tx, id).await?;
    commit(tx).await?;
    Ok(Json(page))
}

/// The picture behind a page, for whoever sees the page.
#[utoipa::path(get, operation_id = "getPagePicture", path = "/api/v1/pages/{id}/picture/{picture_id}", tag = "pages",
    params(("id" = Uuid, Path), ("picture_id" = Uuid, Path)),
    responses((status = 200, content_type = "image/jpeg", body = Vec<u8>), (status = 403, body = Problem),
        (status = 404, body = Problem)))]
pub async fn get_picture(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path((id, picture)): Path<(Uuid, Uuid)>,
) -> ApiResult<Response> {
    let mut tx = open(&state, &ctx).await?;
    let stored = picture::read(&mut tx, id, picture).await?;
    commit(tx).await?;
    Ok(served(stored)?)
}

/// The bytes of one never change: another picture has another address. A day, and never by what stands between: a page that is no
/// longer shared, or whose file was deleted, does not show it for long.
pub(crate) fn served(p: Stored) -> Result<Response, Error> {
    let mut res = serve(StoredPicture {
        content_type: p.content_type,
        bytes: p.bytes,
    })?;
    res.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, max-age=86400"),
    );
    Ok(res)
}
