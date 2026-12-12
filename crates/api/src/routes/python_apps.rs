//! Apps written in Python (ADR-0049): administrators turn them on or off, and see whether the
//! worker has the runtime ready. The switch only changes through here (never from the chat).

use axum::{Json, extract::State};
use bragnan_apps::python::instance;
use bragnan_core::Error;
use bragnan_db::db_err;
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use utoipa::ToSchema;

use crate::{
    auth::Authed,
    error::{ApiResult, Problem},
    state::AppState,
};

#[derive(Serialize, ToSchema)]
#[schema(as = PythonApps)]
pub struct PythonAppsDto {
    /// An administrator turned Python apps on.
    pub enabled: bool,
    /// What the worker last did with the runtime: `off`, `downloading`, `ready` or `failed`.
    pub state: String,
    /// Why the last download failed.
    pub error: Option<String>,
    #[schema(value_type = String, format = DateTime)]
    #[serde(with = "time::serde::rfc3339")]
    pub changed_at: OffsetDateTime,
    /// The runtime's file name in the release, for an instance that cannot download it.
    pub file: String,
    /// This server knows where its release is and downloads the runtime itself.
    pub downloadable: bool,
}

#[derive(Deserialize, ToSchema)]
#[schema(as = PythonAppsSwitch)]
pub struct SwitchBody {
    pub enabled: bool,
}

fn admin_only(ctx: &bragnan_identity::session::AuthContext) -> Result<(), Error> {
    if ctx.is_instance_admin {
        Ok(())
    } else {
        Err(Error::forbidden())
    }
}

async fn view(state: &AppState) -> Result<PythonAppsDto, Error> {
    let s = instance::status(&state.db).await?;
    Ok(PythonAppsDto {
        enabled: s.enabled,
        state: s.state,
        error: s.error,
        changed_at: s.changed_at,
        file: s.file,
        downloadable: s.downloadable,
    })
}

#[utoipa::path(get, operation_id = "getPythonApps", path = "/api/v1/admin/apps/python", tag = "apps",
    responses((status = 200, body = PythonAppsDto), (status = 403, body = Problem)))]
pub async fn status(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<Json<PythonAppsDto>> {
    admin_only(&ctx)?;
    Ok(Json(view(&state).await?))
}

#[utoipa::path(put, operation_id = "setPythonApps", path = "/api/v1/admin/apps/python", tag = "apps",
    request_body = SwitchBody,
    responses((status = 200, body = PythonAppsDto), (status = 403, body = Problem)))]
pub async fn set(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<SwitchBody>,
) -> ApiResult<Json<PythonAppsDto>> {
    admin_only(&ctx)?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    instance::set(&mut tx, ctx.scope(), req.enabled).await?;
    tx.commit().await.map_err(db_err)?;
    tracing::warn!(enabled = req.enabled, "Python apps switched");
    // The worker downloads or deletes the runtime now rather than at the next hour.
    let second = OffsetDateTime::now_utc().unix_timestamp();
    let job = bragnan_queue::NewJob::new("default", instance::KIND, serde_json::json!({}))
        .idempotency_key(format!("apps.python_runtime:{}:{second}", req.enabled))
        .priority(5)
        .max_attempts(1);
    state.queue.enqueue(job).await?;
    Ok(Json(view(&state).await?))
}
