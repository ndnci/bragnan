//! Files a person gives to the page of a run's browser while they drive it (ADR-0242): from their device, streamed
//! through here to the disk of the browser's container, or from their Files. The page asked for them with its own
//! "choose a file"; they go to the site the person was told, and are kept nowhere else.

use std::pin::pin;
use std::time::{Duration, Instant};

use axum::{
    Json,
    body::Body,
    extract::{Path, Query, State},
    http::StatusCode,
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use bragnan_agent::browser_sessions::{self as sessions, BrowserSession, Control};
use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{Scope, db_err};
use bragnan_sandbox::client::SandboxSession;
use bytes::{Bytes, BytesMut};
use futures_util::{Stream, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use time::OffsetDateTime;
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use super::browser::{BrowserInputResult, not_driven, record, refused, row, session_of};
use crate::{
    auth::Authed,
    error::{ApiResult, Problem},
    state::AppState,
};

/// The files one browser holds, all together. Its driver bounds them again (services/browser/src/handed.mjs).
pub const MAX_BYTES: u64 = 1024 * 1024 * 1024;
/// How many files answer a page at once.
const MAX_AT_ONCE: usize = 20;
/// A message to the driver carries at most 4 MB, in base64.
const PART: usize = 2 * 1024 * 1024;
/// Every so often while a file comes, who drives is read again, and their turn goes on.
const STILL_THEIRS: Duration = Duration::from_secs(60);
const PART_WAIT: Duration = Duration::from_secs(60);

#[derive(Deserialize, IntoParams)]
pub struct NewBrowserFile {
    /// The name the page sees.
    pub name: String,
    /// Its size in bytes.
    pub size: u64,
}

#[derive(Serialize, ToSchema)]
pub struct BrowserFile {
    /// What it is called until it is given to the page.
    #[serde(rename = "ref")]
    #[schema(rename = "ref")]
    pub reference: String,
}

#[derive(Deserialize, ToSchema)]
pub struct StoredBrowserFile {
    /// A file of the person's Files.
    pub file_id: Uuid,
}

#[derive(Deserialize, ToSchema)]
pub struct GiveBrowserFiles {
    /// The question of the page they answer, from the `files` event of the pictures.
    pub id: u64,
    #[schema(max_items = 20)]
    pub refs: Vec<String>,
}

#[derive(Deserialize, ToSchema)]
pub struct DropBrowserFiles {
    /// The question of the page that gets no answer.
    pub id: Option<u64>,
    #[serde(default)]
    #[schema(max_items = 20)]
    pub refs: Vec<String>,
}

/// The browser of this run, while the person drives it; their turn goes on from now.
async fn driven(state: &AppState, scope: Scope, id: Uuid) -> Result<BrowserSession, Error> {
    let current = row(state, scope, id)
        .await?
        .ok_or_else(super::browser::no_browser)?;
    if current.control(OffsetDateTime::now_utc()) != Control::Person {
        return Err(not_driven());
    }
    let mut tx = state.db.scoped(scope).await?;
    sessions::set_control(&mut tx, id, Control::Person).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(current)
}

async fn tell(
    state: &AppState,
    scope: Scope,
    id: Uuid,
    session: &SandboxSession,
    method: &str,
    params: Value,
) -> Result<Value, Error> {
    match sessions::command(session, method, params, PART_WAIT).await {
        Ok(v) => Ok(v),
        Err(e) => Err(refused(state, scope, id, e).await),
    }
}

/// Sends a file to the browser, part by part, without ever holding all of it.
async fn send<S, E>(
    state: &AppState,
    scope: Scope,
    id: Uuid,
    name: &str,
    size: u64,
    bytes: S,
) -> Result<BrowserFile, Error>
where
    S: Stream<Item = Result<Bytes, E>>,
{
    if size == 0 {
        return Err(Error::conflict("file", "browser_file", "This file is empty."));
    }
    if size > MAX_BYTES {
        return Err(Error::conflict(
            "file",
            "browser_too_large",
            "The files given to one browser take 1024 MB at most.",
        ));
    }
    let current = driven(state, scope, id).await?;
    let session = session_of(state, &current)?;
    let reference = Uuid::new_v4().simple().to_string();
    let result = parts(state, scope, id, &session, &reference, (name, size), bytes).await;
    if result.is_err() {
        // What came of it takes no room.
        let _ = sessions::command(
            &session,
            "files_drop",
            json!({ "refs": [reference] }),
            Duration::from_secs(10),
        )
        .await;
    }
    result.map(|()| BrowserFile { reference })
}

async fn parts<S, E>(
    state: &AppState,
    scope: Scope,
    id: Uuid,
    session: &SandboxSession,
    reference: &str,
    (name, size): (&str, u64),
    bytes: S,
) -> Result<(), Error>
where
    S: Stream<Item = Result<Bytes, E>>,
{
    let cut = || Error::conflict("file", "browser_file", "The file did not arrive whole.");
    let mut asked = Instant::now();
    let mut bytes = pin!(bytes);
    let mut held = BytesMut::new();
    let (mut seq, mut had) = (0u64, 0u64);
    loop {
        let next = bytes.next().await;
        let over = next.is_none();
        if let Some(chunk) = next {
            held.extend_from_slice(&chunk.map_err(|_| cut())?);
        }
        while held.len() >= PART || (over && !held.is_empty()) {
            let part = held.split_to(held.len().min(PART));
            had += part.len() as u64;
            if had > size {
                return Err(cut());
            }
            if asked.elapsed() >= STILL_THEIRS {
                driven(state, scope, id).await?;
                asked = Instant::now();
            }
            let params = json!({
                "ref": reference, "seq": seq, "name": name, "size": size, "data": STANDARD.encode(&part),
            });
            tell(state, scope, id, session, "file_part", params).await?;
            seq += 1;
        }
        if over {
            return if had == size { Ok(()) } else { Err(cut()) };
        }
    }
}

/// Sends a file from the person's device to the browser they drive, as the raw body. The page gets it with
/// `giveRunBrowserFiles`.
#[utoipa::path(post, operation_id = "sendRunBrowserFile", path = "/api/v1/runs/{id}/browser/files", tag = "runs",
    params(("id" = Uuid, Path), NewBrowserFile), request_body(content = Vec<u8>, content_type = "application/octet-stream"),
    responses((status = 201, body = BrowserFile), (status = 404, body = Problem), (status = 409, body = Problem), (status = 413, body = Problem), (status = 422, body = Problem)))]
pub async fn from_device(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Query(q): Query<NewBrowserFile>,
    body: Body,
) -> ApiResult<(StatusCode, Json<BrowserFile>)> {
    let sent = send(&state, ctx.scope(), id, &q.name, q.size, body.into_data_stream()).await?;
    Ok((StatusCode::CREATED, Json(sent)))
}

/// Sends a file of the person's Files to the browser they drive.
#[utoipa::path(post, operation_id = "sendRunBrowserStoredFile", path = "/api/v1/runs/{id}/browser/files/stored", tag = "runs",
    params(("id" = Uuid, Path)), request_body = StoredBrowserFile,
    responses((status = 201, body = BrowserFile), (status = 403, body = Problem), (status = 404, body = Problem), (status = 409, body = Problem), (status = 422, body = Problem)))]
pub async fn from_files(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<StoredBrowserFile>,
) -> ApiResult<(StatusCode, Json<BrowserFile>)> {
    let scope = ctx.scope();
    let mut tx = state.db.scoped(scope).await?;
    // Under their identity: the file of somebody else does not exist, one held back is refused.
    let file = bragnan_files::get(&mut tx, req.file_id).await?;
    if file.deleted_at.is_some() {
        return Err(Error::not_found().into());
    }
    let d = bragnan_files::download(&mut tx, req.file_id, None).await?;
    tx.commit().await.map_err(db_err)?;
    let bytes = bragnan_files::open(&state.files, state.db.system(), &d).await?;
    let size = u64::try_from(d.size).unwrap_or(0);
    let sent = send(&state, scope, id, &d.name, size, bytes).await?;
    Ok((StatusCode::CREATED, Json(sent)))
}

/// Answers the page that asks for files with those that were sent.
#[utoipa::path(post, operation_id = "giveRunBrowserFiles", path = "/api/v1/runs/{id}/browser/files/give", tag = "runs",
    params(("id" = Uuid, Path)), request_body = GiveBrowserFiles,
    responses((status = 200, body = BrowserInputResult), (status = 404, body = Problem), (status = 409, body = Problem), (status = 422, body = Problem)))]
pub async fn give(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<GiveBrowserFiles>,
) -> ApiResult<Json<BrowserInputResult>> {
    if req.refs.is_empty() || req.refs.len() > MAX_AT_ONCE {
        return Err(Error::field("refs", "invalid").into());
    }
    let scope = ctx.scope();
    let current = driven(&state, scope, id).await?;
    let session = session_of(&state, &current)?;
    let params = json!({ "id": req.id, "refs": req.refs });
    let v = tell(&state, scope, id, &session, "files_give", params).await?;
    record(
        &state,
        &ctx,
        id,
        "browser.files.given",
        json!({ "files": req.refs.len() }),
    )
    .await?;
    Ok(Json(BrowserInputResult::of(&v)))
}

/// Leaves the page without an answer, and takes back what was sent for it.
#[utoipa::path(post, operation_id = "dropRunBrowserFiles", path = "/api/v1/runs/{id}/browser/files/drop", tag = "runs",
    params(("id" = Uuid, Path)), request_body = DropBrowserFiles,
    responses((status = 204), (status = 404, body = Problem), (status = 409, body = Problem), (status = 422, body = Problem)))]
pub async fn drop_them(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<DropBrowserFiles>,
) -> ApiResult<StatusCode> {
    if req.refs.len() > MAX_AT_ONCE {
        return Err(Error::field("refs", "invalid").into());
    }
    let scope = ctx.scope();
    let current = driven(&state, scope, id).await?;
    let session = session_of(&state, &current)?;
    let params = json!({ "id": req.id, "refs": req.refs });
    tell(&state, scope, id, &session, "files_drop", params).await?;
    Ok(StatusCode::NO_CONTENT)
}
