//! The person's workshop (ADR-0090): what their assistant installed, the space it takes, its
//! snapshots, and what the person may do with it. What takes time is done by the worker.

use axum::{Json, extract::State, http::StatusCode};
use bragnan_agent::workshops::{self, Bench, Package, Space, Work};
use bragnan_core::Error;
use bragnan_core::error::ErrorKind;
use bragnan_db::db_err;
use bragnan_identity::session::AuthContext;
use serde::Serialize;
use time::OffsetDateTime;
use utoipa::ToSchema;

use crate::{
    auth::Authed,
    error::{ApiResult, Problem},
    state::AppState,
};

/// The person's workshop, as Bragnan knows it.
#[derive(Serialize, ToSchema)]
#[schema(as = Workshop)]
pub struct WorkshopDto {
    /// An administrator turned the workshop on (Administration, Assistant).
    pub available: bool,
    /// It was used at least once.
    pub exists: bool,
    #[serde(with = "time::serde::rfc3339::option")]
    pub created_at: Option<OffsetDateTime>,
    /// What is installed, latest first.
    pub packages: Vec<Package>,
    /// What is being done at the person's request: `uninstall`, `snapshot`, `restore`, `reinstall`
    /// or `reset`.
    pub working: Option<String>,
    /// Why the last thing asked from here failed.
    pub error: Option<String>,
}

async fn view(state: &AppState, ctx: &AuthContext) -> Result<WorkshopDto, Error> {
    let on = super::sandbox::features_on(state, ctx.scope()).await?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let w = workshops::get(&mut tx).await?;
    let packages = workshops::packages(&mut tx).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(WorkshopDto {
        available: on.workshop,
        exists: w.is_some(),
        created_at: w.as_ref().map(|w| w.created_at),
        working: w.as_ref().and_then(|w| w.working()).map(str::to_owned),
        error: w.and_then(|w| w.work_error),
        packages,
    })
}

#[utoipa::path(get, operation_id = "getWorkshop", path = "/api/v1/workshop", tag = "agent",
    responses((status = 200, body = WorkshopDto)))]
pub async fn get(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<Json<WorkshopDto>> {
    Ok(Json(view(&state, &ctx).await?))
}

/// The space the workshop takes now, and its snapshots. Measured each time: a second or two.
#[utoipa::path(get, operation_id = "getWorkshopSpace", path = "/api/v1/workshop/space", tag = "agent",
    responses((status = 200, body = Space), (status = 503, body = Problem)))]
pub async fn space(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<Json<Space>> {
    let Some(client) = &state.sandbox else {
        return Ok(Json(Space::default()));
    };
    let bench = Bench {
        db: &state.db,
        client,
        scope: ctx.scope(),
    };
    Ok(Json(bench.space().await?))
}

/// Asks for something to be done to the workshop. The answer comes at once: `working` says when it
/// is finished.
#[utoipa::path(post, operation_id = "workOnWorkshop", path = "/api/v1/workshop/work", tag = "agent",
    request_body = Work,
    responses((status = 202, body = WorkshopDto), (status = 404, body = Problem), (status = 409, body = Problem),
              (status = 422, body = Problem)))]
pub async fn work(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<Work>,
) -> ApiResult<(StatusCode, Json<WorkshopDto>)> {
    let on = super::sandbox::features_on(&state, ctx.scope()).await?;
    // Emptying a workshop stays possible once it is turned off.
    if !on.workshop && req != Work::Reset {
        return Err(Error::new(
            ErrorKind::Conflict,
            "The workshop is turned off on this instance.",
        )
        .into());
    }
    let mut tx = state.db.scoped(ctx.scope()).await?;
    workshops::ask(&mut tx, ctx.scope(), &req).await?;
    tx.commit().await.map_err(db_err)?;
    Ok((StatusCode::ACCEPTED, Json(view(&state, &ctx).await?)))
}
