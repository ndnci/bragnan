//! The homes people connect (ADR-0309): the systems each gathers, how its devices are arranged, and who else opens it. The
//! devices themselves are read and commanded with the key of who connected their system, which stays on the server.

use axum::{
    Json,
    extract::{Path, Query, State},
    http::StatusCode,
};
use bragnan_agent::home::{self as house, Action, By, Commanded, HomeDevices};
use bragnan_apis::store;
use bragnan_core::error::Error;
use bragnan_db::{Tx, db_err, sqlx};
use bragnan_homes::{self as homes, Arranged, Home, ShareRequest, Shares};
use bragnan_notify::{
    Priority,
    text::{fill, texts},
};
use serde::Deserialize;
use serde_json::json;
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use super::home::{asked_ids, not_too_often};
use crate::{
    auth::Authed,
    error::{ApiResult, Problem},
    routes::files::audit,
    state::AppState,
};

async fn commit(tx: Tx) -> Result<(), Error> {
    tx.commit().await.map_err(db_err)
}

/// The homes the caller can open: their own, then those somebody let them in.
#[utoipa::path(get, operation_id = "listHomes", path = "/api/v1/homes", tag = "homes",
    responses((status = 200, body = Vec<Home>)))]
pub async fn list(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<Json<Vec<Home>>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let all = homes::list(&mut tx).await?;
    commit(tx).await?;
    Ok(Json(all))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct HomeName {
    #[schema(min_length = 1, max_length = 80)]
    pub name: String,
}

/// Makes a home, with no system yet.
#[utoipa::path(post, operation_id = "createHome", path = "/api/v1/homes", tag = "homes", request_body = HomeName,
    responses((status = 201, body = Home), (status = 409, body = Problem), (status = 422, body = Problem)))]
pub async fn create(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<HomeName>,
) -> ApiResult<(StatusCode, Json<Home>)> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let id = homes::create(&mut tx, &req.name).await?;
    audit(&mut tx, ctx.scope(), "home.created", "home", id).await?;
    let home = homes::get(&mut tx, id).await?;
    commit(tx).await?;
    Ok((StatusCode::CREATED, Json(home)))
}

/// Gives a home another name.
#[utoipa::path(patch, operation_id = "renameHome", path = "/api/v1/homes/{id}", tag = "homes",
    params(("id" = Uuid, Path)), request_body = HomeName,
    responses((status = 200, body = Home), (status = 403, body = Problem), (status = 404, body = Problem),
        (status = 422, body = Problem)))]
pub async fn rename(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<HomeName>,
) -> ApiResult<Json<Home>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    homes::rename(&mut tx, id, &req.name).await?;
    let home = homes::get(&mut tx, id).await?;
    commit(tx).await?;
    Ok(Json(home))
}

/// Deletes a home: nobody opens it any more. Its systems stay connected to who connected them.
#[utoipa::path(delete, operation_id = "deleteHome", path = "/api/v1/homes/{id}", tag = "homes",
    params(("id" = Uuid, Path)),
    responses((status = 204), (status = 403, body = Problem), (status = 404, body = Problem)))]
pub async fn delete(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    homes::delete(&mut tx, id).await?;
    audit(&mut tx, ctx.scope(), "home.deleted", "home", id).await?;
    commit(tx).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct NewHub {
    /// A connection of the caller to the system of a home.
    pub connection_id: Uuid,
}

/// Adds a system to a home, with one of the caller's own connections: whoever opens the home sees its devices.
#[utoipa::path(post, operation_id = "addHomeHub", path = "/api/v1/homes/{id}/hubs", tag = "homes",
    params(("id" = Uuid, Path)), request_body = NewHub,
    responses((status = 200, body = Home), (status = 403, body = Problem), (status = 404, body = Problem),
        (status = 409, body = Problem), (status = 422, body = Problem)))]
pub async fn add_hub(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<NewHub>,
) -> ApiResult<Json<Home>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let connection = store::get(&mut tx, req.connection_id).await;
    if !connection.is_ok_and(|c| house::is_home(&c)) {
        return Err(Error::field("connection_id", "invalid").into());
    }
    homes::add_hub(&mut tx, id, req.connection_id).await?;
    audit(&mut tx, ctx.scope(), "home.hub_added", "home", id).await?;
    let home = homes::get(&mut tx, id).await?;
    commit(tx).await?;
    Ok(Json(home))
}

/// Takes a system off a home, with the names and rooms its devices were given there.
#[utoipa::path(delete, operation_id = "removeHomeHub", path = "/api/v1/homes/{id}/hubs/{number}", tag = "homes",
    params(("id" = Uuid, Path), ("number" = i16, Path)),
    responses((status = 204), (status = 403, body = Problem), (status = 404, body = Problem)))]
pub async fn remove_hub(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path((id, number)): Path<(Uuid, i16)>,
) -> ApiResult<StatusCode> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    homes::remove_hub(&mut tx, id, number).await?;
    audit(&mut tx, ctx.scope(), "home.hub_removed", "home", id).await?;
    commit(tx).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Who may open a home, and who can be let in: for who manages it.
#[utoipa::path(get, operation_id = "listHomeShares", path = "/api/v1/homes/{id}/shares", tag = "homes",
    params(("id" = Uuid, Path)),
    responses((status = 200, body = Shares), (status = 403, body = Problem), (status = 404, body = Problem)))]
pub async fn shares(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Shares>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let shares = homes::shares(&mut tx, id).await?;
    commit(tx).await?;
    Ok(Json(shares))
}

/// Lets a person or a whole space into a home, or changes what they may do there.
#[utoipa::path(put, operation_id = "shareHome", path = "/api/v1/homes/{id}/shares", tag = "homes",
    params(("id" = Uuid, Path)), request_body = ShareRequest,
    responses((status = 200, body = Shares), (status = 403, body = Problem), (status = 404, body = Problem),
        (status = 409, body = Problem), (status = 422, body = Problem)))]
pub async fn share(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<ShareRequest>,
) -> ApiResult<Json<Shares>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let share = homes::share(&mut tx, id, &req).await?;
    audit(&mut tx, ctx.scope(), "home.shared", "home_share", share).await?;
    tell(&mut tx, id, share).await?;
    let shares = homes::shares(&mut tx, id).await?;
    commit(tx).await?;
    Ok(Json(shares))
}

/// Says it once to whoever can open the home from now on: another right, later, is not news.
async fn tell(tx: &mut Tx, home: Uuid, share: Uuid) -> Result<(), Error> {
    let who: Vec<(Uuid, String, String, String)> = sqlx::query_as(
        "SELECT u.id, u.locale, h.name, me.display_name
         FROM home_shares s
         JOIN homes h ON h.id = s.home_id
         JOIN users me ON me.id = app_user()
         JOIN users u ON u.id = s.user_id
              OR u.id IN (SELECT m.user_id FROM memberships m WHERE m.workspace_id = s.workspace_id)
         WHERE s.id = $1 AND u.id NOT IN (app_user(), h.user_id) AND u.disabled_at IS NULL",
    )
    .bind(share)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    for (user_id, locale, title, by) in who {
        bragnan_notify::notify(
            tx,
            bragnan_notify::New {
                user_id,
                kind: "home.shared",
                title,
                body: Some(fill(texts(&locale).home_shared, &[("name", &by)])),
                subject: json!({ "kind": "home", "id": home }),
                priority: Priority::Normal,
                group_key: Some(format!("home.shared:{home}")),
                dedup_key: Some(format!("home.shared:{share}:{user_id}")),
            },
        )
        .await?;
    }
    Ok(())
}

/// They no longer open the home; the systems they connected to it leave with them.
#[utoipa::path(delete, operation_id = "stopSharingHome", path = "/api/v1/homes/{id}/shares/{share_id}", tag = "homes",
    params(("id" = Uuid, Path), ("share_id" = Uuid, Path)),
    responses((status = 204), (status = 403, body = Problem), (status = 404, body = Problem)))]
pub async fn stop(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path((id, share)): Path<(Uuid, Uuid)>,
) -> ApiResult<StatusCode> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    homes::stop(&mut tx, id, share).await?;
    audit(&mut tx, ctx.scope(), "home.share_stopped", "home_share", share).await?;
    commit(tx).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Takes a home somebody let the caller in off their list.
#[utoipa::path(delete, operation_id = "leaveHome", path = "/api/v1/homes/{id}/mine", tag = "homes",
    params(("id" = Uuid, Path)),
    responses((status = 204), (status = 404, body = Problem),
        (status = 409, body = Problem, description = "It is theirs, or open to a whole space")))]
pub async fn leave(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    homes::leave(&mut tx, id).await?;
    commit(tx).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize, IntoParams)]
pub struct Wanted {
    /// The ids of the devices, separated by commas, in the order they come back. Without it, all of them by their names.
    pub devices: Option<String>,
    /// With those that are hidden, for who manages the home.
    #[serde(default)]
    pub all: bool,
}

/// The devices of a home, as they are now: each system is asked, and says by itself why it has nothing to show.
#[utoipa::path(get, operation_id = "listHomeDevices", path = "/api/v1/homes/{id}/devices", tag = "homes",
    params(("id" = Uuid, Path), Wanted),
    responses((status = 200, body = HomeDevices), (status = 404, body = Problem), (status = 422, body = Problem),
        (status = 429, body = Problem)))]
pub async fn devices(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Query(wanted): Query<Wanted>,
) -> ApiResult<Json<HomeDevices>> {
    not_too_often(&state, "read", ctx.user_id)?;
    let only = asked_ids(wanted.devices)?;
    let read = super::live::live(&state, &ctx)
        .devices(id, only.as_deref(), wanted.all)
        .await?;
    Ok(Json(read))
}

/// Says how a device is called in a home, where it is, and whether it is shown; with nothing, it is as its system says again.
#[utoipa::path(put, operation_id = "arrangeHomeDevice", path = "/api/v1/homes/{id}/devices", tag = "homes",
    params(("id" = Uuid, Path)), request_body = Arranged,
    responses((status = 204), (status = 403, body = Problem), (status = 404, body = Problem), (status = 409, body = Problem),
        (status = 422, body = Problem)))]
pub async fn arrange(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<Arranged>,
) -> ApiResult<StatusCode> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    homes::arrange(&mut tx, id, &req).await?;
    commit(tx).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CommandHomeDevice {
    /// `1/light.kitchen`
    pub device: String,
    pub action: Action,
    /// For `level`, in percent, and for `temperature`, in degrees.
    #[serde(default)]
    pub value: Option<f64>,
}

/// What a person asks of a device by pressing, in a home where they may. Its system answers once it is done.
#[utoipa::path(post, operation_id = "commandHomeDevice", path = "/api/v1/homes/{id}/command", tag = "homes",
    params(("id" = Uuid, Path)), request_body = CommandHomeDevice,
    responses((status = 200, body = Commanded, description = "Done, or why it was not in `problem`"),
        (status = 403, body = Problem), (status = 404, body = Problem), (status = 422, body = Problem),
        (status = 429, body = Problem)))]
pub async fn command(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<CommandHomeDevice>,
) -> ApiResult<Json<Commanded>> {
    not_too_often(&state, "command", ctx.user_id)?;
    Ok(Json(
        super::live::live(&state, &ctx)
            .command_device(id, &req.device, req.action, req.value, By::Person)
            .await?,
    ))
}
