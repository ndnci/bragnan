//! Imports from other agents (ADR-0055): upload an archive of OpenClaw, Hermes Agent, Claude Code
//! or a ChatGPT export, read the preview, then import it with the secrets ticked one by one and
//! what Bragnan should read of it (ADR-0056); the reading can be paused, resumed and cancelled.
//! The instance can also fetch the folder itself over SSH with a key made for the import
//! (ADR-0057).

use axum::{
    Json,
    body::Body,
    extract::{Path, Query, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use bragnan_agent::imports::reading::{self, Conversations, Messages};
use bragnan_agent::imports::remote::{self, HostKey, NewRemote, Remote};
use bragnan_agent::imports::{self, AgentImport, Choice, Imports, Part, digest, job};
use bragnan_agent::runs::{self, StartRun};
use bragnan_core::access::Capability;
use bragnan_core::error::{Error, ErrorKind};
use bragnan_files::Limits;
use serde::Deserialize;
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use super::runs::CreatedRun;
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

/// Uploads an archive (zip or tar.gz, as the raw body, at most 8 GB, or `BRAGNAN_MAX_UPLOAD_MB` when it is
/// more) and returns its preview. Nothing is imported yet; the archive is kept, encrypted.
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
        imports::largest(state.cfg.files.max_upload_bytes, &state.files.staging_dir()),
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
    /// What stays in the archive, to import later or never. Everything comes by default.
    #[serde(default)]
    pub skip: Vec<Part>,
    /// The folder of the person's Files its own folder is made in. `Imports` by default.
    #[serde(default)]
    pub folder: Option<Uuid>,
    /// What the assistant is asked once it is done, in the person's language: it writes again what the old assistant ran
    /// by itself, and says what is left (ADR-0233). Nothing by default.
    #[serde(default)]
    pub then: Option<String>,
    /// What it does itself instead of what the old assistant used, by their id among the `proposals` of the import (ADR-0239).
    /// It is part of what `then` asks.
    #[serde(default)]
    pub proposals: Vec<String>,
}

#[derive(Deserialize, ToSchema)]
#[schema(as = AskAgentImport)]
pub struct AskRequest {
    /// What the person asks, in their language: a message of the conversation that takes care of the import.
    pub text: String,
    /// Once the import is done, more of its `proposals` for the assistant to do, by their id (ADR-0239).
    #[serde(default)]
    pub proposals: Vec<String>,
}

/// Asks the assistant to look at an import that waits, and to say what will not work as it is, or to finish the work of
/// one that is done (ADR-0233). It imports nothing by itself.
#[utoipa::path(post, operation_id = "askAgentImport", path = "/api/v1/imports/{id}/ask", tag = "imports",
    params(("id" = Uuid, Path)), request_body = AskRequest,
    responses((status = 201, body = CreatedRun), (status = 403, body = Problem), (status = 404, body = Problem),
        (status = 409, body = Problem), (status = 422, body = Problem)))]
pub async fn ask(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<AskRequest>,
) -> ApiResult<(StatusCode, Json<CreatedRun>)> {
    assistant_on(&state)?;
    if req.text.trim().is_empty() || req.text.chars().count() > ASKED {
        return Err(Error::field("text", "invalid").into());
    }
    let (run, message) = imports::job::ask(&state.db, ctx.scope(), id, req.text, &req.proposals).await?;
    Ok((
        StatusCode::CREATED,
        Json(CreatedRun {
            run: run.into(),
            message: message.into(),
        }),
    ))
}

/// Starts a previewed import, one that failed, one that was undone, or one that left something aside: the worker does it, step by step (`steps`), then Bragnan
/// starts reading what was chosen.
#[utoipa::path(post, operation_id = "runAgentImport", path = "/api/v1/imports/{id}/run", tag = "imports",
    params(("id" = Uuid, Path)), request_body = RunRequest,
    responses((status = 200, body = AgentImport), (status = 404, body = Problem), (status = 409, body = Problem)))]
pub async fn run(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<RunRequest>,
) -> ApiResult<Json<AgentImport>> {
    if req.then.is_some() {
        assistant_on(&state)?;
    }
    let asked = imports::job::Asked {
        secrets: req.secrets,
        digest: req.digest,
        skip: req.skip,
        folder: req.folder,
        then: req.then,
        proposals: req.proposals,
    };
    Ok(Json(
        imports::start(&imports_of(&state), ctx.scope(), id, &asked).await?,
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

/// Takes away everything an import brought, and nothing else: its files go to the trash. The present is backed
/// up first, and the archive stays, to import it again. The worker does it.
#[utoipa::path(post, operation_id = "undoAgentImport", path = "/api/v1/imports/{id}/undo", tag = "imports",
    params(("id" = Uuid, Path)), responses((status = 202, body = AgentImport), (status = 404, body = Problem), (status = 409, body = Problem)))]
pub async fn undo(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<(StatusCode, Json<AgentImport>)> {
    let started = imports::undo::start(&imports_of(&state), ctx.scope(), id).await?;
    Ok((StatusCode::ACCEPTED, Json(started)))
}

/// The archive an import came from, as it was sent. It is kept encrypted until its owner deletes it.
#[utoipa::path(get, operation_id = "getAgentImportArchive", path = "/api/v1/imports/{id}/archive", tag = "imports",
    params(("id" = Uuid, Path)),
    responses((status = 200, content_type = "application/octet-stream", body = Vec<u8>), (status = 404, body = Problem), (status = 409, body = Problem)))]
pub async fn archive(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Response> {
    let name = {
        let mut tx = state.db.scoped(ctx.scope()).await?;
        imports::get(&mut tx, id).await?.file_name
    };
    let file = job::archive_file(&imports_of(&state), ctx.scope(), id).await?;
    let name = name.unwrap_or_else(|| "import.tar.gz".into());
    Ok((
        [
            (header::CONTENT_TYPE, "application/octet-stream".to_owned()),
            (
                header::CONTENT_DISPOSITION,
                bragnan_files::names::content_disposition("attachment", &name),
            ),
        ],
        Body::from_stream(tokio_util::io::ReaderStream::new(file)),
    )
        .into_response())
}

/// Deletes the archive an import came from. What it brought stays.
#[utoipa::path(delete, operation_id = "deleteAgentImportArchive", path = "/api/v1/imports/{id}/archive", tag = "imports",
    params(("id" = Uuid, Path)), responses((status = 200, body = AgentImport), (status = 404, body = Problem), (status = 409, body = Problem)))]
pub async fn forget_archive(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<AgentImport>> {
    Ok(Json(
        imports::forget_archive(&imports_of(&state), ctx.scope(), id).await?,
    ))
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct ImportedQuery {
    /// Words of the title or of a message.
    pub search: Option<String>,
    /// What the other assistant ran by itself, instead of the conversations.
    #[serde(default)]
    pub by_itself: bool,
    /// What goes with this conversation: other ways it took, work of helpers.
    pub beside: Option<Uuid>,
    /// The page after this conversation.
    pub before: Option<Uuid>,
    pub limit: Option<i64>,
}

/// The conversations that came from other assistants, the latest first.
#[utoipa::path(get, operation_id = "listImportedConversations", path = "/api/v1/imports/conversations", tag = "imports",
    params(ImportedQuery), responses((status = 200, body = Conversations)))]
pub async fn conversations(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Query(q): Query<ImportedQuery>,
) -> ApiResult<Json<Conversations>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let asked = reading::Asked {
        search: q.search,
        by_itself: q.by_itself,
        beside: q.beside,
        before: q.before,
        limit: q.limit,
    };
    Ok(Json(reading::conversations(&mut tx, &asked).await?))
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct ImportedMessagesQuery {
    /// The page after this message.
    pub after: Option<Uuid>,
    pub limit: Option<i64>,
}

/// The messages of an imported conversation, the first ones first, with what the other assistant did.
#[utoipa::path(get, operation_id = "listImportedMessages", path = "/api/v1/imports/conversations/{id}/messages", tag = "imports",
    params(("id" = Uuid, Path), ImportedMessagesQuery), responses((status = 200, body = Messages), (status = 404, body = Problem)))]
pub async fn conversation_messages(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Query(q): Query<ImportedMessagesQuery>,
) -> ApiResult<Json<Messages>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    Ok(Json(reading::messages(&mut tx, id, q.after, q.limit).await?))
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

fn remote_settings(state: &AppState) -> remote::Settings {
    remote::Settings {
        private_hosts: state.cfg.import_ssh_private_hosts.clone(),
        max_bytes: imports::largest(state.cfg.files.max_upload_bytes, &state.files.staging_dir()),
    }
}

/// Each attempt reaches another server: limited like sign-in attempts.
fn limit(state: &AppState, ctx: &bragnan_identity::session::AuthContext) -> Result<(), Error> {
    if !state.auth_limiter.check(&format!("import-ssh|{}", ctx.user_id)) {
        return Err(Error::new(
            ErrorKind::RateLimited,
            "Too many attempts. Try again in a few minutes.",
        ));
    }
    Ok(())
}

/// Starts an import over SSH (ADR-0057): makes a key pair for it alone and returns the line to
/// add to `authorized_keys` on the old server. Nothing is contacted yet; no password is asked.
#[utoipa::path(post, operation_id = "createAgentImportRemote", path = "/api/v1/imports/remote", tag = "imports",
    request_body = NewRemote,
    responses((status = 201, body = Remote), (status = 422, body = Problem)))]
pub async fn create_remote(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<NewRemote>,
) -> ApiResult<(StatusCode, Json<Remote>)> {
    if req.mode == remote::Mode::Assistant {
        assistant_on(&state)?;
    }
    let out = remote::create(&state.db, &state.envelope, ctx.scope(), &req).await?;
    Ok((StatusCode::CREATED, Json(out)))
}

/// The caller's imports over SSH still waiting for their folder (keys expire after a day).
#[utoipa::path(get, operation_id = "listAgentImportRemotes", path = "/api/v1/imports/remote", tag = "imports",
    responses((status = 200, body = Vec<Remote>)))]
pub async fn list_remotes(
    State(state): State<AppState>,
    Authed(ctx): Authed,
) -> ApiResult<Json<Vec<Remote>>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let out = remote::list(&mut tx).await?;
    tx.commit().await.map_err(bragnan_db::db_err)?;
    Ok(Json(out))
}

/// Connects to the old server and returns its host key fingerprint, for the person to compare
/// with the server's own (`ssh-keygen -lf`). Nothing else is sent.
#[utoipa::path(post, operation_id = "getAgentImportHostKey", path = "/api/v1/imports/remote/{id}/host-key", tag = "imports",
    params(("id" = Uuid, Path)),
    responses((status = 200, body = HostKey), (status = 404, body = Problem), (status = 409, body = Problem),
        (status = 422, body = Problem), (status = 429, body = Problem)))]
pub async fn remote_host_key(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<HostKey>> {
    limit(&state, &ctx)?;
    Ok(Json(
        remote::host_key(&state.db, &remote_settings(&state), ctx.scope(), id).await?,
    ))
}

#[derive(Deserialize, ToSchema)]
#[schema(as = FetchAgentImportRemote)]
pub struct FetchRequest {
    /// The host key fingerprint the person confirmed (`SHA256:…`).
    pub host_key: String,
}

/// Fetches the folder over SSH from the server with the confirmed host key, deletes the import's
/// key and returns the preview, as for an uploaded archive.
#[utoipa::path(post, operation_id = "fetchAgentImportRemote", path = "/api/v1/imports/remote/{id}/fetch", tag = "imports",
    params(("id" = Uuid, Path)), request_body = FetchRequest,
    responses((status = 201, body = AgentImport), (status = 404, body = Problem), (status = 409, body = Problem),
        (status = 413, body = Problem), (status = 422, body = Problem), (status = 429, body = Problem)))]
pub async fn fetch_remote(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<FetchRequest>,
) -> ApiResult<(StatusCode, Json<AgentImport>)> {
    limit(&state, &ctx)?;
    let out = remote::fetch(
        &imports_of(&state),
        &remote_settings(&state),
        ctx.scope(),
        id,
        &req.host_key,
    )
    .await?;
    Ok((StatusCode::CREATED, Json(out)))
}

#[derive(Deserialize, ToSchema)]
#[schema(as = StartAgentImportRemote)]
pub struct StartRequest {
    /// The host key fingerprint the person confirmed (`SHA256:…`).
    pub host_key: String,
    /// What the person asks, in their language: the first message of the conversation.
    pub text: String,
}

/// The longest first message.
const ASKED: usize = 2_000;

/// Lets the assistant take care of the old server (ADR-0181): checks that it is the one the person confirmed and
/// that it lets the key in, then starts the conversation that moves them in. The key is deleted when the assistant is
/// done, when the person stops it, or after a day.
#[utoipa::path(post, operation_id = "startAgentImportRemote", path = "/api/v1/imports/remote/{id}/start", tag = "imports",
    params(("id" = Uuid, Path)), request_body = StartRequest,
    responses((status = 201, body = CreatedRun), (status = 403, body = Problem), (status = 404, body = Problem),
        (status = 409, body = Problem), (status = 422, body = Problem), (status = 429, body = Problem)))]
pub async fn start_remote(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<StartRequest>,
) -> ApiResult<(StatusCode, Json<CreatedRun>)> {
    assistant_on(&state)?;
    ctx.capabilities.require(Capability::Connect)?;
    if req.text.trim().is_empty() || req.text.chars().count() > ASKED {
        return Err(Error::field("text", "invalid").into());
    }
    limit(&state, &ctx)?;
    let settings = remote_settings(&state);
    remote::begin(
        &state.db,
        &state.envelope,
        &settings,
        ctx.scope(),
        id,
        &req.host_key,
    )
    .await?;
    let (run, message) = runs::start(
        &state.db,
        ctx.scope(),
        StartRun {
            text: req.text,
            new_topic: true,
            moving: Some(id),
            ..StartRun::default()
        },
    )
    .await?;
    Ok((
        StatusCode::CREATED,
        Json(CreatedRun {
            run: run.into(),
            message: message.into(),
        }),
    ))
}

/// Whether the instance lets the assistant take care of an old server.
fn assistant_on(state: &AppState) -> Result<(), Error> {
    if state.cfg.features.has(bragnan_agent::moving::FEATURE) {
        Ok(())
    } else {
        Err(Error::new(
            ErrorKind::Forbidden,
            "Moving in with the help of the assistant is turned off on this instance.",
        ))
    }
}

/// Stops waiting for the folder and deletes the import's key.
#[utoipa::path(delete, operation_id = "cancelAgentImportRemote", path = "/api/v1/imports/remote/{id}", tag = "imports",
    params(("id" = Uuid, Path)), responses((status = 200, body = Remote), (status = 404, body = Problem)))]
pub async fn cancel_remote(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Remote>> {
    Ok(Json(remote::cancel(&state.db, ctx.scope(), id).await?))
}
