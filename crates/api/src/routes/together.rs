//! Writing in the same file at the same time (ADR-0219): entering its room, what the editors send each other, and who is there.

use std::{convert::Infallible, time::Duration};

use axum::{
    Json,
    extract::{Path, Query, State},
    http::{HeaderMap, HeaderName, StatusCode, header},
    response::{
        IntoResponse,
        sse::{Event, KeepAlive, Sse},
    },
};
use base64::{Engine, engine::general_purpose::STANDARD};
use bragnan_agent::hub::HubMessage;
use bragnan_core::Error;
use bragnan_db::{Scope, db_err};
use bragnan_files::together::{self, FEATURE, Room};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::broadcast::error::RecvError;
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use crate::{
    auth::Authed,
    error::{ApiResult, Problem},
    state::AppState,
};

/// How often the right to be in the room is looked at again while nothing happens there.
const AGAIN: Duration = Duration::from_secs(30);

fn on(state: &AppState) -> Result<(), Error> {
    if state.cfg.features.has(FEATURE) {
        return Ok(());
    }
    Err(Error::new(
        bragnan_core::ErrorKind::Forbidden,
        "Writing together is turned off on this instance.",
    ))
}

fn bytes(data: &str) -> Result<Vec<u8>, Error> {
    STANDARD.decode(data).map_err(|_| Error::field("data", "invalid"))
}

#[derive(Deserialize, ToSchema)]
#[schema(as = EnterRoom)]
pub struct EnterBody {
    /// The version of the file that was opened: its present one.
    pub version: i32,
    /// The text of this version as a first change of the editor, in base64. Used when nobody was writing.
    pub seed: String,
    /// The room to leave for a new one, with all that was not saved there.
    pub replaces: Option<Uuid>,
}

#[derive(Serialize, ToSchema)]
#[schema(as = FileRoom)]
pub struct RoomDto {
    pub id: Uuid,
    /// The version it was written from, or last saved as.
    pub version: i32,
    /// The last change.
    pub seq: i64,
    /// The last change that is in this version: something is not saved when `seq` is past it.
    pub saved_seq: i64,
}

impl From<Room> for RoomDto {
    fn from(r: Room) -> Self {
        RoomDto {
            id: r.id,
            version: r.version,
            seq: r.seq,
            saved_seq: r.saved_seq,
        }
    }
}

/// Enters the room where a file is being written; the first one there makes it.
#[utoipa::path(post, operation_id = "enterFileRoom", path = "/api/v1/files/{id}/together", tag = "files",
    params(("id" = Uuid, Path)), request_body = EnterBody,
    responses((status = 200, body = RoomDto), (status = 403, body = Problem), (status = 404, body = Problem),
        (status = 409, body = Problem, description = "The file has a newer version"), (status = 422, body = Problem)))]
pub async fn enter(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(body): Json<EnterBody>,
) -> ApiResult<Json<RoomDto>> {
    on(&state)?;
    let seed = bytes(&body.seed)?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let room = together::enter(&mut tx, id, body.version, &seed, body.replaces).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(room.into()))
}

#[derive(Deserialize, ToSchema)]
#[schema(as = FileRoomChange)]
pub struct ChangeBody {
    /// What the editor changed, in base64.
    pub data: String,
    /// It holds everything up to this change: those are forgotten.
    pub whole: Option<i64>,
}

#[derive(Serialize, ToSchema)]
#[schema(as = FileRoomSeq)]
pub struct SeqDto {
    pub seq: i64,
}

#[utoipa::path(post, operation_id = "changeFileRoom", path = "/api/v1/files/together/{room}/changes", tag = "files",
    params(("room" = Uuid, Path)), request_body = ChangeBody,
    responses((status = 200, body = SeqDto), (status = 403, body = Problem),
        (status = 404, body = Problem, description = "The room gave its place to another"), (status = 422, body = Problem)))]
pub async fn change(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(room): Path<Uuid>,
    Json(body): Json<ChangeBody>,
) -> ApiResult<Json<SeqDto>> {
    on(&state)?;
    let data = bytes(&body.data)?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let seq = together::change(&mut tx, room, &data, body.whole).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(SeqDto { seq }))
}

#[derive(Deserialize, ToSchema)]
#[schema(as = FileRoomSaved)]
pub struct SavedBody {
    pub version: i32,
    /// The last change that is in this version.
    pub seq: i64,
}

/// Says that what the room held is now a version of the file.
#[utoipa::path(post, operation_id = "fileRoomSaved", path = "/api/v1/files/together/{room}/saved", tag = "files",
    params(("room" = Uuid, Path)), request_body = SavedBody,
    responses((status = 204), (status = 403, body = Problem), (status = 404, body = Problem),
        (status = 422, body = Problem)))]
pub async fn saved(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(room): Path<Uuid>,
    Json(body): Json<SavedBody>,
) -> ApiResult<StatusCode> {
    on(&state)?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    together::saved(&mut tx, room, body.version, body.seq).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize, ToSchema)]
#[schema(as = FileRoomHere)]
pub struct HereBody {
    /// One open editor: a person may have two.
    pub client: String,
    /// Their cursor, as the editors understand it.
    pub at: Option<String>,
    #[serde(default)]
    pub gone: bool,
}

/// Tells the others where one is in the text, or that one leaves. Nothing of it is kept.
#[utoipa::path(post, operation_id = "hereInFileRoom", path = "/api/v1/files/together/{room}/here", tag = "files",
    params(("room" = Uuid, Path)), request_body = HereBody,
    responses((status = 204), (status = 403, body = Problem), (status = 404, body = Problem)))]
pub async fn here(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(room): Path<Uuid>,
    Json(body): Json<HereBody>,
) -> ApiResult<StatusCode> {
    on(&state)?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    together::here(&mut tx, room, &body.client, body.at.as_deref(), body.gone).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize, IntoParams)]
pub struct AfterQuery {
    /// The last change one has.
    pub after: Option<i64>,
}

/// What came after a change; `None` once the room is gone, or closed to this person.
async fn read(state: &AppState, scope: Scope, room: Uuid, after: i64) -> Option<Vec<(i64, Vec<u8>)>> {
    let read = async {
        let mut tx = state.db.scoped(scope).await?;
        together::get(&mut tx, room).await?;
        together::changes(&mut tx, room, after).await
    };
    read.await.ok()
}

fn event(name: &str, data: &Value) -> Event {
    Event::default().event(name).data(data.to_string())
}

/// Server-Sent Events of a room: `change` (`id` = its number, `data` in base64; resumable with `Last-Event-ID` or `?after=`),
/// `saved`, `here`, and `over` when the room gave its place to another or is closed to this person.
#[utoipa::path(get, operation_id = "streamFileRoom", path = "/api/v1/files/together/{room}/events", tag = "files",
    params(("room" = Uuid, Path), AfterQuery),
    responses((status = 200, description = "text/event-stream of the room", content_type = "text/event-stream"),
        (status = 403, body = Problem), (status = 404, body = Problem)))]
pub async fn events(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(room): Path<Uuid>,
    Query(q): Query<AfterQuery>,
    headers: HeaderMap,
) -> ApiResult<impl IntoResponse> {
    on(&state)?;
    let scope = ctx.scope();
    // Subscribe before the first read so nothing committed in between is missed.
    let mut rx = state.hub.subscribe();
    {
        let mut tx = state.db.scoped(scope).await?;
        together::get(&mut tx, room).await?;
    }
    let mut cursor = headers
        .get("last-event-id")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<i64>().ok())
        .or(q.after)
        .unwrap_or(0)
        .max(0);
    let stream = async_stream::stream! {
        'outer: loop {
            // All that is new.
            loop {
                let Some(batch) = read(&state, scope, room, cursor).await else {
                    yield Ok::<Event, Infallible>(event("over", &json!({})));
                    break 'outer;
                };
                if batch.is_empty() {
                    break;
                }
                for (seq, data) in batch {
                    cursor = seq;
                    let data = json!({ "seq": seq, "data": STANDARD.encode(data) });
                    yield Ok(event("change", &data).id(seq.to_string()));
                }
            }
            let until = tokio::time::Instant::now() + AGAIN;
            loop {
                match tokio::time::timeout_at(until, rx.recv()).await {
                    Ok(Ok(HubMessage::Room { room: r, what })) if r == room => {
                        if what["over"] == true {
                            yield Ok(event("over", &json!({})));
                            break 'outer;
                        }
                        if what["here"].is_object() {
                            yield Ok(event("here", &what["here"]));
                        } else if what["saved"].is_i64() {
                            let said = json!({ "version": what["saved"], "seq": what["upto"] });
                            yield Ok(event("saved", &said));
                        } else if what["seq"].as_i64().is_some_and(|seq| seq > cursor) {
                            break;
                        }
                    }
                    Ok(Ok(HubMessage::Resync) | Err(RecvError::Lagged(_))) => break,
                    Ok(Ok(_)) => {}
                    Ok(Err(RecvError::Closed)) => break 'outer,
                    Err(_) => break,
                }
            }
        }
    };
    // As for a run's stream: proxies neither compress nor hold it back.
    Ok((
        [
            (header::CACHE_CONTROL, "no-store, no-transform"),
            (HeaderName::from_static("x-accel-buffering"), "no"),
        ],
        Sse::new(stream).keep_alive(KeepAlive::new().interval(Duration::from_secs(15))),
    ))
}
