//! Ways out to the internet (ADR-0137): the proxies and the VPNs a member's requests go through, and those an
//! administrator sets for everyone. Their secrets come in and never go out.

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use bragnan_core::Error;
use bragnan_core::access::Capability;
use bragnan_db::db_err;
use bragnan_ways_out::{self as ways, Changes, New, Seen, WayOut};
use serde::Serialize;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    auth::Authed,
    error::{ApiResult, Problem},
    state::AppState,
};

#[derive(Serialize, ToSchema)]
#[schema(as = WayOutList)]
pub struct ListDto {
    /// The caller's own first, then those of the instance.
    pub ways: Vec<WayOut>,
    /// Whether this instance keeps tunnels open: a WireGuard file and Tailscale need it.
    pub tunnels: bool,
}

/// A device of the person's Tailscale network that lets others go out by it.
#[derive(Serialize, ToSchema)]
#[schema(as = WayOutDevice)]
pub struct DeviceDto {
    /// What `exit_node` takes.
    pub address: String,
    pub name: String,
    /// `windows`, `macOS`, `tvOS`, `linux`…
    pub system: String,
    pub online: bool,
}

#[derive(Serialize, ToSchema)]
#[schema(as = WayOutCheck)]
pub struct CheckDto {
    pub way: WayOut,
    /// To choose from, when `way.status` is `device`: none means that no device lets others out yet.
    pub devices: Vec<DeviceDto>,
}

#[utoipa::path(get, operation_id = "listWaysOut", path = "/api/v1/ways-out", tag = "ways-out",
    responses((status = 200, body = ListDto), (status = 401, body = Problem)))]
pub async fn list(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<Json<ListDto>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let ways = ways::list(&mut tx).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(ListDto {
        ways,
        tunnels: state.tunnels.is_some(),
    }))
}

#[utoipa::path(post, operation_id = "addWayOut", path = "/api/v1/ways-out", tag = "ways-out",
    request_body = New,
    responses((status = 201, body = WayOut), (status = 403, body = Problem), (status = 422, body = Problem)))]
pub async fn add(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(n): Json<New>,
) -> ApiResult<(StatusCode, Json<WayOut>)> {
    if n.instance && !ctx.can(Capability::Server) {
        return Err(Error::forbidden().into());
    }
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let made = ways::create(&mut tx, &state.envelope, ctx.scope(), n).await?;
    tx.commit().await.map_err(db_err)?;
    Ok((StatusCode::CREATED, Json(made)))
}

#[utoipa::path(patch, operation_id = "updateWayOut", path = "/api/v1/ways-out/{id}", tag = "ways-out",
    params(("id" = Uuid, Path)), request_body = Changes,
    responses((status = 200, body = WayOut), (status = 403, body = Problem), (status = 404, body = Problem),
        (status = 422, body = Problem)))]
pub async fn update(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(c): Json<Changes>,
) -> ApiResult<Json<WayOut>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let now = ways::update(&mut tx, &state.envelope, ctx.scope(), id, c).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(now))
}

#[utoipa::path(delete, operation_id = "deleteWayOut", path = "/api/v1/ways-out/{id}", tag = "ways-out",
    params(("id" = Uuid, Path)),
    responses((status = 204), (status = 403, body = Problem), (status = 404, body = Problem)))]
pub async fn delete(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    ways::delete(&mut tx, ctx.scope(), id).await?;
    tx.commit().await.map_err(db_err)?;
    if let Some(tunnels) = &state.tunnels {
        tunnels.forget(id).await;
    }
    Ok(StatusCode::NO_CONTENT)
}

/// Goes out by it once, to see the address sites see. Takes up to a minute the first time with a tunnel.
#[utoipa::path(post, operation_id = "checkWayOut", path = "/api/v1/ways-out/{id}/check", tag = "ways-out",
    params(("id" = Uuid, Path)),
    responses((status = 200, body = CheckDto, description = "What was seen, in `way.status`"),
        (status = 403, body = Problem), (status = 404, body = Problem), (status = 429, body = Problem)))]
pub async fn check(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<CheckDto>> {
    super::oauth::limit(&state, ctx.user_id)?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let way = ways::get(&mut tx, id).await?;
    if way.instance && !ctx.can(Capability::Server) {
        return Err(Error::forbidden().into());
    }
    let picked = ways::one(&mut tx, &state.envelope, id).await?;
    tx.commit().await.map_err(db_err)?;
    let (seen, devices) = match picked.open(state.tunnels.as_ref()).await {
        Ok(out) => (ways::look(&out).await, Vec::new()),
        Err(closed) => (Seen::Nothing(closed.why), closed.devices),
    };
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let way = ways::checked(&mut tx, id, &seen).await?;
    tx.commit().await.map_err(db_err)?;
    let devices = devices
        .into_iter()
        .map(|d| DeviceDto {
            address: d.address,
            name: d.name,
            system: d.system,
            online: d.online,
        })
        .collect();
    Ok(Json(CheckDto { way, devices }))
}
