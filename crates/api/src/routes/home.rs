//! The devices of a person's home, on the pages people arrange (ADR-0306): read and commanded through the Home Assistant they
//! connected, whose key stays on the server.

use axum::{
    Json,
    extract::{Path, Query, State},
};
use bragnan_agent::home::{Action, Commanded, Home};
use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::db_err;
use serde::Deserialize;
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use crate::{
    auth::Authed,
    error::{ApiResult, Problem},
    state::AppState,
};

/// More than what a widget holds: the ids come in an address.
const MAX_ASKED: usize = 8_000;

#[derive(Deserialize, IntoParams)]
pub struct Shown {
    /// The ids of the devices, separated by commas, in the order they come back. Without it, every device that can be shown.
    pub devices: Option<String>,
}

pub(super) fn not_too_often(state: &AppState, what: &str, user: Uuid) -> Result<(), Error> {
    if state.app_call_limiter.check(&format!("home|{what}|{user}")) {
        Ok(())
    } else {
        Err(Error::new(
            ErrorKind::RateLimited,
            "Too many questions to your home in a row. Try again in a minute.",
        ))
    }
}

/// The ids of an address.
pub(super) fn asked_ids(devices: Option<String>) -> Result<Option<Vec<String>>, Error> {
    match devices {
        Some(ids) if ids.len() > MAX_ASKED => Err(Error::field("devices", "too_long")),
        Some(ids) => Ok(Some(ids.split(',').map(str::to_owned).collect())),
        None => Ok(None),
    }
}

/// The devices of a home, as they are now.
#[utoipa::path(get, operation_id = "getHome", path = "/api/v1/home/{id}", tag = "pages",
    params(("id" = Uuid, Path, description = "The connection to Home Assistant"), Shown),
    responses((status = 200, body = Home, description = "As they are now; why there is nothing is in `problem`"),
        (status = 403, body = Problem), (status = 422, body = Problem), (status = 429, body = Problem)))]
pub async fn get(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Query(shown): Query<Shown>,
) -> ApiResult<Json<Home>> {
    super::pages::open(&state, &ctx)
        .await?
        .commit()
        .await
        .map_err(db_err)?;
    not_too_often(&state, "read", ctx.user_id)?;
    let only = asked_ids(shown.devices)?;
    Ok(Json(
        super::live::live(&state, &ctx).home(id, only.as_deref()).await?,
    ))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CommandHome {
    /// `light.kitchen`
    pub device: String,
    pub action: Action,
    /// For `level`, in percent, and for `temperature`, in degrees.
    #[serde(default)]
    pub value: Option<f64>,
}

/// What a person asks of a device by pressing. Home Assistant answers once it is done.
#[utoipa::path(post, operation_id = "commandHome", path = "/api/v1/home/{id}/command", tag = "pages",
    params(("id" = Uuid, Path, description = "The connection to Home Assistant")), request_body = CommandHome,
    responses((status = 200, body = Commanded, description = "Done, or why it was not in `problem`"),
        (status = 403, body = Problem), (status = 422, body = Problem), (status = 429, body = Problem)))]
pub async fn command(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<CommandHome>,
) -> ApiResult<Json<Commanded>> {
    super::pages::open(&state, &ctx)
        .await?
        .commit()
        .await
        .map_err(db_err)?;
    not_too_often(&state, "command", ctx.user_id)?;
    Ok(Json(
        super::live::live(&state, &ctx)
            .command(id, &req.device, req.action, req.value)
            .await?,
    ))
}
