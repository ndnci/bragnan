//! A terminal of the server, in Administration (ADR-0263). This server only passes on what is typed and what is shown: the
//! manager opens the shell, and it alone checks the code of the authenticator app, whose key is not here. The
//! assistant has no tool that reaches any of this, and an API token neither.

use std::convert::Infallible;
use std::time::Duration;

use axum::{
    Json,
    body::Body,
    extract::{Path, Query, State},
    http::{HeaderMap, HeaderName, StatusCode, header},
    response::{
        IntoResponse,
        sse::{Event, KeepAlive, Sse},
    },
};
use bragnan_core::Error;
use bragnan_core::access::Capability;
use bragnan_core::error::ErrorKind;
use bragnan_db::{AuditEntry, audit, db_err, sqlx};
use bragnan_identity::session::AuthContext;
use bragnan_manager::ManagerClient;
use bragnan_manager::received::{Landed, Lost, Place};
use bragnan_manager::terminal::{Can, MOST_TYPED, Open, Why};
use bragnan_notify::{New, Priority, notify_system, text};
use serde::{Deserialize, Serialize};
use serde_json::json;
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use crate::{
    auth::Authed,
    error::{ApiResult, Problem},
    state::AppState,
};

const FEATURE: &str = "server_terminal";
/// How often an open terminal is compared with what its person may still do.
const LOOK_AGAIN: Duration = Duration::from_secs(20);

/// Whether a terminal can be opened, and what is missing when it cannot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = ServerTerminalState)]
pub enum Now {
    Ready,
    /// The feature is off.
    Off,
    /// This install has no manager, which opens it.
    NoManager,
    /// The manager does not answer, or is older than this.
    Silent,
    /// Somebody has to allow it on the server itself, once.
    NotAllowed,
    /// The container engine runs without root: it has no hold on the machine.
    Rootless,
}

#[derive(Serialize, ToSchema)]
#[schema(as = ServerTerminal)]
pub struct AboutDto {
    pub state: Now,
    /// Seconds during which every code is refused, after too many wrong ones.
    pub wait: i64,
    /// Seconds during which this session needs no other code.
    pub trusted: u64,
    /// How many minutes a code is good for, for this session: 0 when each terminal asks for one.
    pub code_minutes: u64,
    /// The folder of the install on the server, for the command that allows it.
    pub folder: Option<String>,
}

#[derive(Deserialize, ToSchema)]
#[schema(as = OpenServerTerminal)]
pub struct OpenRequest {
    /// The six digits the authenticator app shows for this server; none while the one before is still good.
    #[serde(default)]
    pub code: Option<String>,
    pub cols: u16,
    pub rows: u16,
}

#[derive(Serialize, ToSchema)]
#[schema(as = OpenedServerTerminal)]
pub struct OpenedDto {
    pub id: Uuid,
}

#[derive(Deserialize, ToSchema)]
#[schema(as = TypedInServerTerminal)]
pub struct Typed {
    pub text: String,
}

#[derive(Deserialize, ToSchema)]
#[schema(as = ServerTerminalSize)]
pub struct Size {
    pub cols: u16,
    pub rows: u16,
}

/// A file for the server.
#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct NewFile {
    pub name: String,
    /// Its bytes: a file that did not come whole is not kept.
    pub size: u64,
    #[serde(default)]
    #[param(inline)]
    pub place: Place,
}

#[derive(Serialize, ToSchema)]
#[schema(as = ServerTerminalFile)]
pub struct FileDto {
    /// Where it is on the server, whole.
    pub path: String,
    pub landed: Landed,
}

#[derive(Deserialize)]
pub struct After {
    #[serde(default)]
    after: u64,
}

fn manager(state: &AppState) -> Result<&ManagerClient, Error> {
    if !state.cfg.features.has(FEATURE) {
        return Err(Error::new(ErrorKind::Forbidden, "The terminal is turned off."));
    }
    state
        .manager
        .as_ref()
        .ok_or_else(|| Error::new(ErrorKind::Conflict, "This install has no manager."))
}

/// A window in front of the person: a browser, the phone app or the app of a computer.
async fn in_person(state: &AppState, ctx: &AuthContext) -> Result<(), Error> {
    let kind: Option<String> = sqlx::query_scalar(
        "SELECT kind::text FROM sessions WHERE id = $1 AND user_id = $2 AND revoked_at IS NULL",
    )
    .bind(ctx.session_id)
    .bind(ctx.user_id)
    .fetch_optional(state.db.system())
    .await
    .map_err(db_err)?;
    match kind.as_deref() {
        Some("web" | "mobile" | "desktop") => Ok(()),
        _ => Err(Error::new(
            ErrorKind::Forbidden,
            "A terminal is opened from the app, by a person.",
        )),
    }
}

/// The address and the name of who asks.
async fn person(state: &AppState, ctx: &AuthContext) -> Result<(String, String), Error> {
    sqlx::query_as("SELECT email::text, display_name FROM users WHERE id = $1")
        .bind(ctx.user_id)
        .fetch_one(state.db.system())
        .await
        .map_err(db_err)
}

async fn record(
    state: &AppState,
    ctx: &AuthContext,
    action: &str,
    outcome: &str,
    metadata: serde_json::Value,
) -> Result<(), Error> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let entry = AuditEntry {
        tenant_id: Some(ctx.tenant_id),
        actor_type: "user",
        actor_id: Some(ctx.user_id),
        target_type: Some("instance"),
        metadata,
        ..AuditEntry::new(action, outcome)
    };
    audit(&mut tx, entry).await?;
    tx.commit().await.map_err(db_err)
}

#[utoipa::path(get, operation_id = "getServerTerminal", path = "/api/v1/admin/terminal", tag = "health",
    responses((status = 200, body = AboutDto), (status = 403, body = Problem)))]
pub async fn about(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<Json<AboutDto>> {
    let keep = state.cfg.server_terminal_code.as_secs();
    let is = |state| AboutDto {
        state,
        wait: 0,
        trusted: 0,
        code_minutes: keep / 60,
        folder: None,
    };
    if !state.cfg.features.has(FEATURE) {
        return Ok(Json(is(Now::Off)));
    }
    let Some(manager) = &state.manager else {
        return Ok(Json(is(Now::NoManager)));
    };
    Ok(Json(
        match manager.terminals(&ctx.session_id.to_string(), keep).await {
            Err(_) => is(Now::Silent),
            Ok(a) => AboutDto {
                state: match a.can {
                    Can::Ready => Now::Ready,
                    Can::NotAllowed => Now::NotAllowed,
                    Can::Rootless => Now::Rootless,
                },
                wait: a.wait,
                trusted: a.trusted,
                folder: Some(a.folder),
                ..is(Now::Ready)
            },
        },
    ))
}

/// Who administers the server learns that somebody opened one, the person included: it may not have been them.
async fn tell(state: &AppState, ctx: &AuthContext, id: Uuid, who: &str) -> Result<(), Error> {
    let pool = state.db.system();
    for (user, locale) in bragnan_db::who_can(pool, Capability::Server, Some(ctx.tenant_id)).await? {
        let t = text::texts(&locale);
        let new = New {
            user_id: user,
            kind: "instance.terminal",
            title: text::fill(t.terminal_title, &[("person", who)]),
            body: Some(t.terminal_body.to_owned()),
            subject: json!({ "kind": "settings", "id": "terminal" }),
            priority: Priority::High,
            group_key: None,
            dedup_key: Some(format!("terminal:{id}")),
        };
        notify_system(pool, new).await?;
    }
    Ok(())
}

#[utoipa::path(post, operation_id = "openServerTerminal", path = "/api/v1/admin/terminal", tag = "health",
    request_body = OpenRequest,
    responses((status = 201, body = OpenedDto), (status = 403, body = Problem), (status = 409, body = Problem),
              (status = 422, body = Problem), (status = 429, body = Problem), (status = 503, body = Problem)))]
pub async fn open(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<OpenRequest>,
) -> ApiResult<(StatusCode, Json<OpenedDto>)> {
    let manager = manager(&state)?;
    in_person(&state, &ctx).await?;
    let (email, name) = person(&state, &ctx).await?;
    let asked = Open {
        owner: ctx.session_id.to_string(),
        who: email,
        code: req.code.unwrap_or_default(),
        keep: state.cfg.server_terminal_code.as_secs(),
        cols: req.cols,
        rows: req.rows,
    };
    let why = match manager.open_terminal(&asked).await? {
        Ok(opened) => {
            record(
                &state,
                &ctx,
                "admin.terminal.open",
                "success",
                json!({ "terminal": opened.id }),
            )
            .await?;
            if let Err(e) = tell(&state, &ctx, opened.id, &name).await {
                tracing::error!(error = %e.message, "the administrators could not be told that a terminal was opened");
            }
            return Ok((StatusCode::CREATED, Json(OpenedDto { id: opened.id })));
        }
        // The time ran out between the screen and here: nobody tried anything.
        Err(Why::CodeNeeded) => return Err(Error::field("code", "required").into()),
        Err(why) => why,
    };
    record(
        &state,
        &ctx,
        "admin.terminal.open",
        "failure",
        json!({ "why": why }),
    )
    .await?;
    Err(match why {
        Why::WrongCode | Why::CodeNeeded => Error::field("code", "incorrect"),
        Why::Wait => Error::new(ErrorKind::RateLimited, "Too many wrong codes. Try again later."),
        Why::TooMany => Error::conflict(
            "terminal",
            "too_many",
            "Too many terminals are open. Close one first.",
        ),
        Why::NotAllowed => Error::conflict(
            "terminal",
            "not_allowed",
            "Terminals were not allowed on the server itself.",
        ),
        Why::Rootless => Error::conflict(
            "terminal",
            "rootless",
            "The container engine of this server has no hold on the machine.",
        ),
        Why::Failed => Error::new(ErrorKind::Unavailable, "The terminal could not be opened."),
    }
    .into())
}

/// Whether the person may still have it: signed in, in charge of the server, and the feature on.
async fn still_may(state: &AppState, ctx: &AuthContext) -> bool {
    let on = state.environment.load(state.db.system(), &state.envelope).await;
    // What cannot be read now was allowed a moment ago.
    if on.is_ok_and(|cfg| !cfg.features.has(FEATURE)) || in_person(state, ctx).await.is_err_and(refused) {
        return false;
    }
    bragnan_db::who_can(state.db.system(), Capability::Server, Some(ctx.tenant_id))
        .await
        .map_or(true, |all| all.iter().any(|(id, _)| *id == ctx.user_id))
}

fn refused(e: Error) -> bool {
    e.kind == ErrorKind::Forbidden
}

#[utoipa::path(get, operation_id = "watchServerTerminal", path = "/api/v1/admin/terminal/{id}/shown", tag = "health",
    params(("id" = Uuid, Path), ("after" = Option<u64>, Query, description = "The id of the last event received, to go on from there.")),
    responses((status = 200, description = "text/event-stream of what the terminal shows: `text` (Base64), then `end` with why", content_type = "text/event-stream"),
              (status = 403, body = Problem), (status = 404, body = Problem)))]
pub async fn shown(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Query(from): Query<After>,
    headers: HeaderMap,
) -> ApiResult<impl IntoResponse> {
    // A browser that connects again says where it was.
    let after = headers
        .get("last-event-id")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse().ok())
        .unwrap_or(from.after);
    let owner = ctx.session_id.to_string();
    let mut parts = manager(&state)?.watch_terminal(id, &owner, after).await?;
    let stream = async_stream::stream! {
        let mut look = tokio::time::interval(LOOK_AGAIN);
        look.tick().await;
        loop {
            tokio::select! {
                part = parts.next() => match part {
                    Some(p) => {
                        let event = Event::default().event(p.event).data(p.data);
                        yield Ok::<Event, Infallible>(match p.id {
                            Some(id) => event.id(id),
                            None => event,
                        });
                    }
                    // Lost on the way: the browser connects again.
                    None => break,
                },
                _ = look.tick() => if !still_may(&state, &ctx).await {
                    if let Some(manager) = &state.manager {
                        let _ = manager.close_terminal(id, &owner).await;
                    }
                    yield Ok(Event::default().event("end").data("closed"));
                    break;
                },
            }
        }
    };
    Ok((
        [
            (header::CACHE_CONTROL, "no-store, no-transform"),
            (HeaderName::from_static("x-accel-buffering"), "no"),
        ],
        Sse::new(stream).keep_alive(KeepAlive::new().interval(Duration::from_secs(10))),
    ))
}

#[utoipa::path(post, operation_id = "typeInServerTerminal", path = "/api/v1/admin/terminal/{id}/typed", tag = "health",
    params(("id" = Uuid, Path)), request_body = Typed,
    responses((status = 204), (status = 403, body = Problem), (status = 404, body = Problem), (status = 409, body = Problem),
              (status = 422, body = Problem)))]
pub async fn typed(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<Typed>,
) -> ApiResult<StatusCode> {
    if req.text.len() > MOST_TYPED {
        return Err(Error::field("text", "too_long").into());
    }
    manager(&state)?
        .type_in_terminal(id, &ctx.session_id.to_string(), req.text)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(post, operation_id = "resizeServerTerminal", path = "/api/v1/admin/terminal/{id}/size", tag = "health",
    params(("id" = Uuid, Path)), request_body = Size,
    responses((status = 204), (status = 403, body = Problem), (status = 404, body = Problem)))]
pub async fn resize(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<Size>,
) -> ApiResult<StatusCode> {
    manager(&state)?
        .resize_terminal(id, &ctx.session_id.to_string(), req.cols, req.rows)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Sends a file to the server, as the raw body: to the folder the terminal is in, with the rights of who has its shell.
#[utoipa::path(post, operation_id = "sendToServerTerminal", path = "/api/v1/admin/terminal/{id}/files", tag = "health",
    params(("id" = Uuid, Path), NewFile), request_body(content = Vec<u8>, content_type = "application/octet-stream"),
    responses((status = 201, body = FileDto), (status = 403, body = Problem), (status = 404, body = Problem),
              (status = 409, body = Problem), (status = 413, body = Problem), (status = 503, body = Problem)))]
pub async fn receive(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Query(file): Query<NewFile>,
    body: Body,
) -> ApiResult<(StatusCode, Json<FileDto>)> {
    let manager = manager(&state)?;
    in_person(&state, &ctx).await?;
    let (email, _) = person(&state, &ctx).await?;
    let got = manager
        .send_to_terminal(
            (id, &ctx.session_id.to_string(), &email),
            (&file.name, file.size, file.place),
            body.into_data_stream(),
        )
        .await?;
    let refused = |code, message| Error::conflict("file", code, message);
    let got = got.map_err(|lost| match lost {
        Lost::TooLarge => Error::new(ErrorKind::PayloadTooLarge, "The file is too large."),
        Lost::NoRoom => refused("no_room", "The server has not enough room for this file."),
        Lost::NoFolder => refused("no_folder", "There is no folder of the server to write it in."),
        Lost::Cut => refused("cut", "The file did not come whole. Nothing was kept of it."),
        Lost::Failed => Error::new(ErrorKind::Unavailable, "The file could not be written."),
    })?;
    record(
        &state,
        &ctx,
        "admin.terminal.file",
        "success",
        json!({ "terminal": id, "path": got.path, "bytes": file.size }),
    )
    .await?;
    let sent = FileDto {
        path: got.path,
        landed: got.landed,
    };
    Ok((StatusCode::CREATED, Json(sent)))
}

#[utoipa::path(delete, operation_id = "closeServerTerminal", path = "/api/v1/admin/terminal/{id}", tag = "health",
    params(("id" = Uuid, Path)),
    responses((status = 204), (status = 403, body = Problem), (status = 404, body = Problem)))]
pub async fn close(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    // Even once the feature is off.
    let manager = state.manager.as_ref().ok_or_else(Error::not_found)?;
    manager.close_terminal(id, &ctx.session_id.to_string()).await?;
    record(
        &state,
        &ctx,
        "admin.terminal.close",
        "success",
        json!({ "terminal": id }),
    )
    .await?;
    Ok(StatusCode::NO_CONTENT)
}
