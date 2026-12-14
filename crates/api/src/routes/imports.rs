//! Imports from other agents (ADR-0055): upload an archive of OpenClaw, Hermes Agent, Claude Code
//! or a ChatGPT export, read the preview, then import it with the secrets ticked one by one and
//! what Bragnan should read of it (ADR-0056); the reading can be paused, resumed and cancelled.

use axum::{
    Json,
    body::Body,
    extract::{Path, Query, State},
    http::StatusCode,
};
use bragnan_agent::imports::{self, AgentImport, Choice, Imports, digest};
use bragnan_files::Limits;
use serde::Deserialize;
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use crate::{
    auth::Authed,
    error::{ApiResult, Problem},
    state::AppState,
};

fn imports_of(state: &AppState) -> Imports {
    Imports {
        db: state.db.clone(),
        stores: state.files.clone(),
        env: state.envelope.clone(),
        mode: state.cfg.mode,
        limits: Limits {
            default_quota: state.cfg.files.default_quota_bytes,
            scanning: state.cfg.files.clamav_addr.is_some(),
        },
    }
}

#[derive(Deserialize, IntoParams)]
pub struct UploadParams {
    /// The archive's file name, kept to name the import.
    pub name: Option<String>,
}

/// Uploads an archive (zip or tar.gz, as the raw body, at most `BRAGNAN_MAX_UPLOAD_MB`) and
/// returns its preview. Nothing is imported yet; the archive is unpacked and deleted.
#[utoipa::path(post, operation_id = "createAgentImport", path = "/api/v1/imports", tag = "imports",
    params(UploadParams), request_body(content = Vec<u8>, content_type = "application/octet-stream"),
    responses((status = 201, body = AgentImport), (status = 413, body = Problem), (status = 422, body = Problem)))]
pub async fn create(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Query(q): Query<UploadParams>,
    body: Body,
) -> ApiResult<(StatusCode, Json<AgentImport>)> {
    let staged = bragnan_storage::stage(
        &state.files.staging_dir(),
        body.into_data_stream(),
        state.cfg.files.max_upload_bytes,
    )
    .await
    .map_err(bragnan_files::backends::store_err)?;
    let created = imports::create(&imports_of(&state), ctx.scope(), &staged, q.name).await;
    staged.discard().await;
    Ok((StatusCode::CREATED, Json(created?)))
}

/// The caller's imports, newest first (previews older than a day are cancelled).
#[utoipa::path(get, operation_id = "listAgentImports", path = "/api/v1/imports", tag = "imports",
    responses((status = 200, body = Vec<AgentImport>)))]
pub async fn list(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<Json<Vec<AgentImport>>> {
    let scope = ctx.scope();
    let mut tx = state.db.scoped(scope).await?;
    let mut rows = imports::list(&imports_of(&state), &mut tx).await?;
    if rows.iter().any(|r| r.status == "previewed") {
        let price = digest::price(&mut tx, scope).await?;
        for r in rows.iter_mut().filter(|r| r.status == "previewed") {
            r.price = price.clone();
        }
    }
    tx.commit().await.map_err(bragnan_db::db_err)?;
    Ok(Json(rows))
}

#[utoipa::path(get, operation_id = "getAgentImport", path = "/api/v1/imports/{id}", tag = "imports",
    params(("id" = Uuid, Path)), responses((status = 200, body = AgentImport), (status = 404, body = Problem)))]
pub async fn get(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<AgentImport>> {
    let scope = ctx.scope();
    let mut tx = state.db.scoped(scope).await?;
    let mut out = imports::get(&mut tx, id).await?;
    if out.status == "previewed" {
        out.price = digest::price(&mut tx, scope).await?;
    }
    tx.commit().await.map_err(bragnan_db::db_err)?;
    Ok(Json(out))
}

#[derive(Deserialize, ToSchema)]
#[schema(as = RunAgentImport)]
pub struct RunRequest {
    /// The secrets to import, by their id in the preview; the others are left out.
    #[serde(default)]
    pub secrets: Vec<Choice>,
    /// What Bragnan reads of it afterwards, to learn from it (ADR-0056). Nothing by default.
    #[serde(default)]
    pub digest: digest::Choice,
}

/// Imports a previewed archive, then deletes its files and starts reading what was chosen.
#[utoipa::path(post, operation_id = "runAgentImport", path = "/api/v1/imports/{id}/run", tag = "imports",
    params(("id" = Uuid, Path)), request_body = RunRequest,
    responses((status = 200, body = AgentImport), (status = 404, body = Problem), (status = 409, body = Problem)))]
pub async fn run(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<RunRequest>,
) -> ApiResult<Json<AgentImport>> {
    Ok(Json(
        imports::run(&imports_of(&state), ctx.scope(), id, &req.secrets, &req.digest).await?,
    ))
}

/// Cancels a preview and deletes its files.
#[utoipa::path(delete, operation_id = "cancelAgentImport", path = "/api/v1/imports/{id}", tag = "imports",
    params(("id" = Uuid, Path)), responses((status = 200, body = AgentImport), (status = 409, body = Problem)))]
pub async fn cancel(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<AgentImport>> {
    Ok(Json(imports::cancel(&imports_of(&state), ctx.scope(), id).await?))
}

async fn current(
    state: &AppState,
    ctx: &bragnan_identity::session::AuthContext,
    id: Uuid,
) -> ApiResult<Json<AgentImport>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let out = imports::get(&mut tx, id).await?;
    tx.commit().await.map_err(bragnan_db::db_err)?;
    Ok(Json(out))
}

/// Pauses the reading of an import (the part being read is finished first).
#[utoipa::path(post, operation_id = "pauseAgentImportDigest", path = "/api/v1/imports/{id}/digest/pause", tag = "imports",
    params(("id" = Uuid, Path)), responses((status = 200, body = AgentImport), (status = 404, body = Problem), (status = 409, body = Problem)))]
pub async fn pause_digest(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<AgentImport>> {
    digest::pause(&state.db, ctx.scope(), id).await?;
    current(&state, &ctx, id).await
}

/// Resumes a paused reading.
#[utoipa::path(post, operation_id = "resumeAgentImportDigest", path = "/api/v1/imports/{id}/digest/resume", tag = "imports",
    params(("id" = Uuid, Path)), responses((status = 200, body = AgentImport), (status = 404, body = Problem), (status = 409, body = Problem)))]
pub async fn resume_digest(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<AgentImport>> {
    digest::resume(&state.db, ctx.scope(), id).await?;
    current(&state, &ctx, id).await
}

/// Stops the reading for good; what was learned stays in Memory.
#[utoipa::path(post, operation_id = "cancelAgentImportDigest", path = "/api/v1/imports/{id}/digest/cancel", tag = "imports",
    params(("id" = Uuid, Path)), responses((status = 200, body = AgentImport), (status = 404, body = Problem), (status = 409, body = Problem)))]
pub async fn cancel_digest(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<AgentImport>> {
    digest::cancel(&state.db, ctx.scope(), id).await?;
    current(&state, &ctx, id).await
}
