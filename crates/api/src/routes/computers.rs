//! The person's own computers (ADR-0144). Under `/computers`, the person sees them, connects one and reads
//! what was done there; one is disconnected as any other device, by ending its session. Under `/computer`, a
//! computer says what it allows, waits for its orders and answers them: these routes know only the session of
//! a computer, and no other route knows that session.

use std::{convert::Infallible, path::PathBuf, time::Duration};

use axum::{
    Json,
    extract::{Path, Query, State},
    http::{HeaderName, StatusCode, header},
    response::{
        IntoResponse,
        sse::{Event, KeepAlive, Sse},
    },
};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use bragnan_agent::computers::{self, Computer, Line, Taken, Told};
use bragnan_agent::hub::HubMessage;
use bragnan_agent::sights;
use bragnan_computer::{answer::Answer, rights};
use bragnan_core::{Error, ErrorKind};
use bragnan_db::{AuditEntry, Db, Scope, audit, db_err};
use bragnan_identity::{SessionMeta, session};
use serde::{Deserialize, Serialize};
use tokio::sync::broadcast::error::RecvError;
use tokio::time::Instant;
use utoipa::ToSchema;
use uuid::Uuid;

use super::runs::rfc3339;
use crate::{
    auth::{AsComputer, Authed, ClientMeta},
    error::{ApiResult, Problem},
    state::AppState,
};

/// The stream of a computer ends after this long: it opens another one, signed in or not.
const LASTS: Duration = Duration::from_secs(600);

/// When a right asks: `here`, a window of the computer each time; `app`, an approval in Bragnan each time;
/// `never`, not each time.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = ComputerAsk)]
pub enum AskDto {
    Here,
    App,
    Never,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
#[schema(as = ComputerFolder)]
pub struct FolderDto {
    /// The whole path.
    pub path: String,
    /// Also change what is in it.
    pub write: bool,
    pub ask: AskDto,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
#[schema(as = ComputerProgram)]
pub struct ProgramDto {
    /// The whole path.
    pub path: String,
    pub ask: AskDto,
}

/// A coding agent that may be given work, in the folders that may be changed (ADR-0213).
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
#[schema(as = ComputerCodingAgent)]
pub struct CodingAgentDto {
    /// `claude`, `codex`…
    pub id: String,
    /// What people call it. Only told by Bragnan: a computer says `id`.
    #[serde(default)]
    pub name: String,
    /// The whole path of its program.
    pub path: String,
    /// It starts commands without a question for each one, while it works.
    pub commands: bool,
    pub ask: AskDto,
}

/// A site that a browser allows (ADR-0169).
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
#[schema(as = BrowserSite)]
pub struct SiteDto {
    /// `example.com`: neither `www.` nor the sites inside it.
    pub name: String,
    /// Also press, write and choose in its pages.
    pub write: bool,
    pub ask: AskDto,
}

/// What was chosen on the computer. Everything else is refused there.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
#[schema(as = ComputerRights)]
pub struct RightsDto {
    pub folders: Vec<FolderDto>,
    pub programs: Vec<ProgramDto>,
    /// Seeing the screen; absent when it is not allowed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub screen: Option<AskDto>,
    /// Using the mouse and the keyboard; absent when it is not allowed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hands: Option<AskDto>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub agents: Vec<CodingAgentDto>,
    /// The sites of a browser, which has nothing else.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sites: Vec<SiteDto>,
}

impl From<rights::Ask> for AskDto {
    fn from(a: rights::Ask) -> Self {
        match a {
            rights::Ask::Here => Self::Here,
            rights::Ask::App => Self::App,
            rights::Ask::Never => Self::Never,
        }
    }
}

impl From<AskDto> for rights::Ask {
    fn from(a: AskDto) -> Self {
        match a {
            AskDto::Here => Self::Here,
            AskDto::App => Self::App,
            AskDto::Never => Self::Never,
        }
    }
}

impl From<rights::Rights> for RightsDto {
    fn from(r: rights::Rights) -> Self {
        let hands = r.asks_for_hands().map(Into::into);
        Self {
            folders: r
                .folders
                .into_iter()
                .map(|f| FolderDto {
                    path: f.path.display().to_string(),
                    write: f.write,
                    ask: f.ask.into(),
                })
                .collect(),
            programs: r
                .programs
                .into_iter()
                .map(|p| ProgramDto {
                    path: p.path.display().to_string(),
                    ask: p.ask.into(),
                })
                .collect(),
            screen: r.screen.map(Into::into),
            hands,
            agents: r
                .agents
                .into_iter()
                .map(|a| CodingAgentDto {
                    name: bragnan_computer::agents::known(&a.id)
                        .map_or_else(|| a.id.clone(), |known| known.name.to_owned()),
                    id: a.id,
                    path: a.path.display().to_string(),
                    commands: a.commands,
                    ask: a.ask.into(),
                })
                .collect(),
            sites: r
                .sites
                .into_iter()
                .map(|s| SiteDto {
                    name: s.name,
                    write: s.write,
                    ask: s.ask.into(),
                })
                .collect(),
        }
    }
}

impl From<RightsDto> for rights::Rights {
    fn from(r: RightsDto) -> Self {
        Self {
            folders: r
                .folders
                .into_iter()
                .map(|f| rights::Folder {
                    path: PathBuf::from(f.path),
                    write: f.write,
                    ask: f.ask.into(),
                })
                .collect(),
            programs: r
                .programs
                .into_iter()
                .map(|p| rights::Program {
                    path: PathBuf::from(p.path),
                    ask: p.ask.into(),
                })
                .collect(),
            screen: r.screen.map(Into::into),
            hands: r.hands.map(Into::into),
            agents: r
                .agents
                .into_iter()
                .map(|a| rights::CodingAgent {
                    id: a.id,
                    path: PathBuf::from(a.path),
                    commands: a.commands,
                    ask: a.ask.into(),
                })
                .collect(),
            sites: r
                .sites
                .into_iter()
                .map(|s| rights::Site {
                    name: s.name,
                    write: s.write,
                    ask: s.ask.into(),
                })
                .collect(),
        }
    }
}

#[derive(Serialize, ToSchema)]
#[schema(as = Computer)]
pub struct ComputerDto {
    /// Also the id of its session: ending it disconnects the computer.
    pub id: Uuid,
    /// The session of the app or of the terminal program it was turned on in. None when it was connected with a code.
    pub device_id: Option<Uuid>,
    pub name: Option<String>,
    /// `linux`, `macos`, `windows`, or `browser` for a browser with the extension.
    pub system: String,
    /// The version of Bragnan's program there.
    pub version: String,
    /// It answers now.
    pub there: bool,
    /// Its person paused Bragnan there: every order is refused until they start it again, there.
    pub paused: bool,
    pub rights: RightsDto,
    #[schema(format = DateTime)]
    pub seen_at: String,
    #[schema(format = DateTime)]
    pub created_at: String,
}

impl From<Computer> for ComputerDto {
    fn from(c: Computer) -> Self {
        Self {
            id: c.id,
            device_id: c.device_id,
            name: c.name,
            system: c.system,
            version: c.version,
            there: c.there,
            paused: c.paused,
            rights: c.rights.into(),
            seen_at: rfc3339(c.seen_at),
            created_at: rfc3339(c.created_at),
        }
    }
}

/// The person's connected computers, those that answer first.
#[utoipa::path(get, operation_id = "listComputers", path = "/api/v1/computers", tag = "computers",
    responses((status = 200, body = [ComputerDto])))]
pub async fn list(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<Json<Vec<ComputerDto>>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let mine = computers::mine(&mut tx).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(mine.into_iter().map(Into::into).collect()))
}

#[derive(Deserialize, ToSchema)]
#[schema(as = ConnectComputer)]
pub struct ConnectRequest {
    /// How the computer calls itself.
    pub name: String,
}

#[derive(Serialize, ToSchema)]
#[schema(as = ConnectedComputer)]
pub struct ConnectedDto {
    /// The computer, as its orders name it.
    pub id: Uuid,
    /// Access token (15 minutes). It opens the routes under `/computer` and no other.
    pub token: String,
    #[schema(value_type = String, format = DateTime)]
    pub expires_at: String,
    /// Single-use refresh token for `/auth/refresh`; keep it in secure storage.
    pub refresh_token: String,
}

/// Connects the computer that this program runs on, for a program that is signed in already (the desktop app,
/// the terminal), or the browser of the extension: it is disconnected with that program. Nothing is allowed there until its person chooses it on
/// that computer. Another program uses a pairing code of the kind `computer`.
#[utoipa::path(post, operation_id = "connectComputer", path = "/api/v1/computers", tag = "computers", request_body = ConnectRequest,
    responses((status = 201, body = ConnectedDto), (status = 403, body = Problem), (status = 422, body = Problem)))]
pub async fn connect(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    ClientMeta(meta): ClientMeta,
    Json(req): Json<ConnectRequest>,
) -> ApiResult<(StatusCode, Json<ConnectedDto>)> {
    let name = req.name.trim();
    if name.is_empty() {
        return Err(Error::field("name", "required").into());
    }
    let meta = SessionMeta {
        device_name: Some(name.to_owned()),
        ..meta
    };
    let s = session::for_computer(
        &state.db,
        ctx.scope(),
        ctx.session_id,
        state.cfg.device_ttl,
        &meta,
    )
    .await?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    audit(
        &mut tx,
        AuditEntry {
            tenant_id: Some(ctx.tenant_id),
            actor_type: "user",
            actor_id: Some(ctx.user_id),
            target_type: Some("session"),
            target_id: Some(s.id.to_string()),
            ip: meta.ip.clone(),
            request_id: meta.request_id.clone(),
            ..AuditEntry::new("computer.connected", "success")
        },
    )
    .await?;
    tx.commit().await.map_err(db_err)?;
    let refresh = s
        .refresh_token
        .as_ref()
        .ok_or_else(|| Error::new(ErrorKind::Internal, "missing refresh token"))?;
    Ok((
        StatusCode::CREATED,
        Json(ConnectedDto {
            id: s.id,
            token: s.token.expose().clone(),
            expires_at: rfc3339(s.expires_at),
            refresh_token: refresh.expose().clone(),
        }),
    ))
}

/// Something that was asked of a computer.
#[derive(Serialize, ToSchema)]
#[schema(as = ComputerOrder)]
pub struct LineDto {
    pub id: Uuid,
    /// The request it comes from, while it exists.
    pub run_id: Option<Uuid>,
    /// What was asked: `list`, `find`, `read`, `write`, `replace`, `make_folder`, `move`, `delete`, `run`, `look` or
    /// `act`; of a browser, `tabs`, `open`, `page` or `use`.
    pub kind: String,
    /// On what: paths, words, a program and its arguments; never the content of a file.
    pub about: String,
    /// The person approved it in Bragnan. Otherwise the computer asked them, or they had chosen not to be asked.
    pub approved: bool,
    /// `done`, `failed`, `not_allowed`, `unapproved`, `declined`, `paused`, `stopped`, `no_answer`, `invalid`,
    /// `trouble` or `forgotten`; absent while it is at work.
    pub outcome: Option<String>,
    #[schema(format = DateTime)]
    pub created_at: String,
}

impl From<Line> for LineDto {
    fn from(l: Line) -> Self {
        let (kind, about) = bragnan_computer::order::kind(&l.line);
        Self {
            id: l.id,
            run_id: l.run_id,
            kind: kind.into(),
            about: about.into(),
            approved: l.approved,
            outcome: l.outcome,
            created_at: rfc3339(l.created_at),
        }
    }
}

/// What was asked of a computer in the last 90 days, the last first (at most 200).
#[utoipa::path(get, operation_id = "listComputerOrders", path = "/api/v1/computers/{id}/orders", tag = "computers",
    params(("id" = Uuid, Path)),
    responses((status = 200, body = [LineDto]), (status = 404, body = Problem)))]
pub async fn told(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Vec<LineDto>>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    computers::get(&mut tx, id).await?;
    let lines = computers::told(&mut tx, id, 200).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(lines.into_iter().map(Into::into).collect()))
}

/// The last picture of a screen that a request looked at.
#[derive(Serialize, ToSchema)]
#[schema(as = ComputerSight)]
pub struct SightDto {
    pub id: Uuid,
    /// The name of the computer.
    pub computer: Option<String>,
    /// A JPEG, in Base64.
    pub picture: String,
    pub width: i32,
    pub height: i32,
    #[schema(format = DateTime)]
    pub seen_at: String,
}

#[derive(Deserialize)]
pub struct AfterQuery {
    after: Option<Uuid>,
}

/// What the assistant saw last of the person's screen, while it works on this request. Nothing of it is kept once
/// the request ended.
#[utoipa::path(get, operation_id = "getRunSight", path = "/api/v1/runs/{id}/computer", tag = "runs",
    params(("id" = Uuid, Path), ("after" = Option<Uuid>, Query, description = "The picture the caller has: nothing is sent when it is still the last.")),
    responses((status = 200, body = SightDto), (status = 204, description = "The caller has the last one"),
              (status = 404, body = Problem)))]
pub async fn sight(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Query(q): Query<AfterQuery>,
) -> ApiResult<axum::response::Response> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    // Authorize first (RLS): unknown and foreign requests are both 404.
    bragnan_agent::runs::get(&mut tx, id).await?;
    let seen = sights::last(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    let seen = seen.ok_or_else(Error::not_found)?;
    if q.after == Some(seen.id) {
        return Ok(StatusCode::NO_CONTENT.into_response());
    }
    let answer = Json(SightDto {
        id: seen.id,
        computer: seen.computer,
        picture: STANDARD.encode(seen.picture),
        width: seen.width,
        height: seen.height,
        seen_at: rfc3339(seen.seen_at),
    });
    Ok(([(header::CACHE_CONTROL, "no-store")], answer).into_response())
}

// ── The computer itself ─────────────────────────────────────────────────────

#[derive(Deserialize, ToSchema)]
#[schema(as = ComputerTold)]
pub struct TellRequest {
    /// `linux`, `macos`, `windows`, or `browser` for a browser with the extension.
    pub system: String,
    pub version: String,
    pub rights: RightsDto,
    pub paused: bool,
    /// Its program has just started: it will never answer the orders that were taken before.
    #[serde(default)]
    pub starts: bool,
}

/// A browser is refused while an administrator keeps that feature off.
fn browsers_on(state: &AppState, system: &str) -> Result<(), Error> {
    if system != computers::BROWSER || state.cfg.features.has(computers::BROWSER_FEATURE) {
        return Ok(());
    }
    Err(Error::new(
        ErrorKind::Forbidden,
        "Acting in people's own browsers is off on this Bragnan.",
    ))
}

/// The computer says what its person allows there: first, then at each change.
#[utoipa::path(put, operation_id = "tellComputer", path = "/api/v1/computer", tag = "computers", request_body = TellRequest,
    responses((status = 204), (status = 401, body = Problem), (status = 422, body = Problem)))]
pub async fn tell(
    State(state): State<AppState>,
    AsComputer(ctx): AsComputer,
    Json(req): Json<TellRequest>,
) -> ApiResult<StatusCode> {
    browsers_on(&state, &req.system)?;
    let told = Told {
        system: req.system,
        version: req.version,
        rights: req.rights.into(),
        paused: req.paused,
    };
    let mut tx = state.db.scoped(ctx.scope()).await?;
    computers::tell(&mut tx, ctx.scope(), ctx.session_id, &told).await?;
    if req.starts {
        computers::starts_again(&mut tx, ctx.session_id).await?;
    }
    tx.commit().await.map_err(db_err)?;
    Ok(StatusCode::NO_CONTENT)
}

/// The computer disconnects itself.
#[utoipa::path(delete, operation_id = "leaveComputer", path = "/api/v1/computer", tag = "computers",
    responses((status = 204), (status = 401, body = Problem)))]
pub async fn leave(State(state): State<AppState>, AsComputer(ctx): AsComputer) -> ApiResult<StatusCode> {
    session::revoke(&state.db, ctx.scope(), ctx.session_id).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// The computer answers an order.
#[utoipa::path(post, operation_id = "answerComputerOrder", path = "/api/v1/computer/answers", tag = "computers",
    request_body(content = serde_json::Value, description = "The answer, as `crates/computer` writes it"),
    responses((status = 204), (status = 401, body = Problem), (status = 422, body = Problem)))]
pub async fn answer(
    State(state): State<AppState>,
    AsComputer(ctx): AsComputer,
    Json(answer): Json<serde_json::Value>,
) -> ApiResult<StatusCode> {
    let answer: Answer = serde_json::from_value(answer).map_err(|_| Error::field("outcome", "invalid"))?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    // One that nobody waits for any more is left aside: there is nothing for the computer to do about it.
    computers::answer(&mut tx, ctx.scope(), ctx.session_id, answer).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(StatusCode::NO_CONTENT)
}

/// Says that the computer left when its connection breaks, whichever way it does.
struct Connection {
    db: Db,
    scope: Scope,
    computer: Uuid,
    id: Uuid,
    /// It ended by itself: the computer opens another one now.
    renewed: bool,
}

impl Drop for Connection {
    fn drop(&mut self) {
        if self.renewed {
            return;
        }
        let (db, scope, computer, id) = (self.db.clone(), self.scope, self.computer, self.id);
        tokio::spawn(async move {
            let left = async {
                let mut tx = db.scoped(scope).await?;
                computers::leave(&mut tx, computer, id).await?;
                tx.commit().await.map_err(db_err)
            };
            // It counts as away after a moment without a sign anyway.
            if let Err(e) = left.await {
                tracing::debug!(error = %e.message, "a computer left without a word");
            }
        });
    }
}

/// What a connection does next.
enum Then {
    Ends,
    Waits,
    LetsGo(u64),
    /// With the number of the order before it, when that one is let go.
    Gives(Taken, Option<u64>),
}

impl Connection {
    fn ends_to_open_again(&mut self) {
        self.renewed = true;
    }

    async fn look(&self, state: &AppState, current: &mut Option<(Uuid, u64)>) -> Result<Then, Error> {
        let mut tx = self.db.scoped(self.scope).await?;
        if !computers::beat(&mut tx, self.computer, self.id).await? {
            return Ok(Then::Ends);
        }
        if let Some((order, number)) = *current {
            let let_go = computers::was_let_go(&mut tx, order).await?;
            tx.commit().await.map_err(db_err)?;
            if let_go {
                *current = None;
                return Ok(Then::LetsGo(number));
            }
        } else {
            tx.commit().await.map_err(db_err)?;
        }
        Ok(
            match computers::take(
                &self.db,
                &state.envelope,
                self.scope,
                self.computer,
                current.map(|(order, _)| order),
            )
            .await?
            {
                Some(taken) => {
                    let before = current.replace((taken.id, taken.number));
                    let let_go = before.filter(|_| taken.lets_go).map(|(_, number)| number);
                    Then::Gives(taken, let_go)
                }
                None => Then::Waits,
            },
        )
    }
}

fn let_go(number: u64) -> Event {
    let data = serde_json::json!({ "number": number }).to_string();
    Event::default().event("let_go").data(data)
}

/// Server-Sent Events for a computer. `order`: `document`, the exact text of an order, its `signature` by
/// the key of this instance, and its `number`, to give back in the answer. `let_go`: the `number` of an order that nobody waits for any more. The stream
/// ends after ten minutes, or when the computer opens another one: connect again to go on.
#[utoipa::path(get, operation_id = "streamComputerOrders", path = "/api/v1/computer/orders", tag = "computers",
    responses((status = 200, description = "text/event-stream of the orders", content_type = "text/event-stream"),
              (status = 401, body = Problem), (status = 409, body = Problem)))]
pub async fn orders(
    State(state): State<AppState>,
    AsComputer(ctx): AsComputer,
) -> ApiResult<impl IntoResponse> {
    let mine = ctx.session_id;
    // Subscribe before the first look so nothing committed in between is missed.
    let mut rx = state.hub.subscribe();
    let mut connection = Connection {
        db: state.db.clone(),
        scope: ctx.scope(),
        computer: mine,
        id: Uuid::new_v4(),
        renewed: false,
    };
    let mut tx = state.db.scoped(ctx.scope()).await?;
    computers::connect(&mut tx, mine, connection.id).await?;
    let mut current = computers::at_work(&mut tx, mine).await?;
    tx.commit().await.map_err(db_err)?;
    let end = Instant::now() + LASTS;
    let stream = async_stream::stream! {
        'all: loop {
            if Instant::now() >= end {
                connection.ends_to_open_again();
                break;
            }
            match connection.look(&state, &mut current).await {
                Ok(Then::Ends) => break,
                Ok(Then::LetsGo(number)) => {
                    yield Ok::<Event, Infallible>(let_go(number));
                    continue;
                }
                Ok(Then::Gives(taken, before)) => {
                    if let Some(number) = before {
                        yield Ok(let_go(number));
                    }
                    let data = serde_json::to_string(&taken.signed).unwrap_or_default();
                    yield Ok(Event::default().event("order").data(data));
                    continue;
                }
                Ok(Then::Waits) => {}
                Err(e) => {
                    tracing::warn!(error = %e.message, "looking for the orders of a computer failed; ending stream");
                    break;
                }
            }
            let until = (Instant::now() + computers::BEATS).min(end);
            loop {
                match tokio::time::timeout_at(until, rx.recv()).await {
                    Ok(Ok(HubMessage::Computer(id))) if id == mine => break,
                    Ok(Ok(HubMessage::Resync) | Err(RecvError::Lagged(_))) | Err(_) => break,
                    Ok(Ok(_)) => {}
                    Ok(Err(RecvError::Closed)) => break 'all,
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
