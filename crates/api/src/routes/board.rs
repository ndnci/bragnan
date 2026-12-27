//! The board (ADR-0094): one card per topic for the requests worth keeping in sight, kept up to
//! date as they go on.

use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    convert::Infallible,
    time::Duration,
};

use axum::{
    Json,
    extract::{Path, Query, State},
    http::{HeaderName, StatusCode, header},
    response::{
        IntoResponse,
        sse::{Event, KeepAlive, Sse},
    },
};
use bragnan_agent::{
    board::{self, Card, Part},
    hub::{Change, HubMessage, Whose},
    runs,
};
use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::Scope;
use bragnan_identity::profile;
use serde::{Deserialize, Serialize};
use tokio::sync::broadcast::error::RecvError;
use tokio::time::Instant;
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use super::requests::moment;
use super::runs::rfc3339;
use crate::{
    auth::Authed,
    error::{ApiResult, Problem},
    state::AppState,
};

/// Changes that follow each other within this time are told at once.
const TOGETHER: Duration = Duration::from_millis(250);
/// Between two `changed` events: a table filled row after row is not read again for each of them.
const APART: Duration = Duration::from_secs(1);
/// Cards also change with time alone (one that ended leaves): read again this often.
const REREAD: Duration = Duration::from_secs(30);
/// The stream ends after this long; the browser asks for another one, signed in or not.
const LASTS: Duration = Duration::from_secs(600);
/// Runs remembered as the person's own or somebody else's, before starting over.
const KNOWN_RUNS: usize = 2_000;

#[derive(Serialize, ToSchema)]
#[schema(as = RequestCardStep)]
pub struct CardStepDto {
    pub id: Uuid,
    /// `tool`, `delegate`…
    pub kind: String,
    pub title: String,
    pub tool: Option<String>,
    pub status: String,
}

/// A topic with a request worth keeping in sight.
#[derive(Serialize, ToSchema)]
#[schema(as = RequestCard)]
pub struct CardDto {
    /// The topic, or the conversation of a request that is in none.
    pub id: Uuid,
    pub context_id: Option<Uuid>,
    pub title: String,
    /// The request the card shows: the one that waits for the person, else the one at work, else
    /// the last of the topic.
    pub run_id: Uuid,
    pub conversation_id: Uuid,
    /// What was asked (at most 300 characters).
    pub question: String,
    /// `queued`, `running`, `waiting` (it needs the person), `paused`, `blocked` (it failed or
    /// stopped before its end), `stopped` (by the person), `unread` (answered, not read yet) or
    /// `done`.
    pub state: String,
    /// The status of the run, as in `GET /runs/{id}`.
    pub status: String,
    /// The agent's plan, as in `GET /runs/{id}`.
    pub plan: Option<serde_json::Value>,
    /// Its actions, the last 40.
    pub steps: Vec<CardStepDto>,
    /// How many requests the topic holds. The versions of one message count once.
    pub requests: i64,
    #[schema(format = DateTime)]
    pub created_at: String,
    #[schema(format = DateTime)]
    pub finished_at: Option<String>,
    /// When the topic was last asked about: the cards are in this order, the last first.
    #[schema(format = DateTime)]
    pub asked_at: String,
    /// Set for a private conversation.
    pub private: Option<PrivateCard>,
}

/// How a conversation is private, and the time it has left.
#[derive(Serialize, ToSchema)]
#[schema(as = PrivateRequestCard)]
pub struct PrivateCard {
    /// `with_memory` or `blank`.
    pub how: String,
    /// When its last message was sent: its time counts from there.
    #[schema(format = DateTime)]
    pub last_at: String,
    /// When it is deleted, unless something is written in it before.
    #[schema(format = DateTime)]
    pub deleted_at: String,
}

impl CardDto {
    fn new(c: Card, private_hours: u32) -> Self {
        CardDto {
            id: c.id,
            context_id: c.context_id,
            title: c.title,
            run_id: c.run_id,
            conversation_id: c.conversation_id,
            question: c.question,
            state: c.state.as_str().into(),
            status: c.status,
            plan: c.plan,
            steps: c
                .steps
                .into_iter()
                .map(|s| CardStepDto {
                    id: s.id,
                    kind: s.kind,
                    title: s.title,
                    tool: s.tool,
                    status: s.status,
                })
                .collect(),
            requests: c.requests,
            created_at: rfc3339(c.created_at),
            finished_at: c.finished_at.map(rfc3339),
            asked_at: rfc3339(c.asked_at),
            private: c.private.map(|(how, last_at)| PrivateCard {
                how: how.as_str().into(),
                last_at: rfc3339(last_at),
                deleted_at: rfc3339(last_at + time::Duration::hours(i64::from(private_hours))),
            }),
        }
    }
}

/// The cards as the person wants them: their private conversations are there unless they or the
/// administrators hide them.
async fn read(state: &AppState, scope: Scope, mut part: Part) -> Result<Vec<CardDto>, Error> {
    let mut tx = state.db.scoped(scope).await?;
    let wants = profile::preferences(&mut tx).await?;
    part.private = state.cfg.private_listed && wants.cards_private;
    let cards = board::cards(&mut tx, wants.cards_hours, part).await?;
    Ok(cards
        .into_iter()
        .map(|c| CardDto::new(c, state.cfg.private_hours))
        .collect())
}

#[derive(Deserialize, IntoParams)]
pub struct CardsQuery {
    /// Only the topics last asked about before this, to go further down the list: the `asked_at` of its last
    /// card that is not at work. Those at work are always in the first ones.
    #[param(format = DateTime)]
    pub before: Option<String>,
    /// 1–400, default 40.
    pub limit: Option<i64>,
}

/// The cards, the topic asked about last first.
#[utoipa::path(get, operation_id = "listRequestCards", path = "/api/v1/runs/board", tag = "runs", params(CardsQuery),
    responses((status = 200, body = Vec<CardDto>), (status = 422, body = Problem)))]
pub async fn cards(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Query(q): Query<CardsQuery>,
) -> ApiResult<Json<Vec<CardDto>>> {
    let part = Part {
        before: moment("before", q.before.as_deref())?,
        limit: q.limit.unwrap_or(board::PAGE),
        ..Part::FIRST
    };
    Ok(Json(read(&state, ctx.scope(), part).await?))
}

/// Whether a run is the person's own (read under their rights).
async fn is_mine(state: &AppState, scope: Scope, run: Uuid) -> Result<bool, Error> {
    let mut tx = state.db.scoped(scope).await?;
    match runs::get(&mut tx, run).await {
        Ok(_) => Ok(true),
        Err(e) if e.kind == ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}

/// What changed for the person since the last time it was told, one name for each thing.
#[derive(Default)]
struct Changes(BTreeMap<String, BTreeSet<Uuid>>);

impl Changes {
    fn add(&mut self, c: Change) {
        self.0.entry(c.kind).or_default().extend(c.id);
    }

    fn all(&mut self) {
        self.0.insert("all".into(), BTreeSet::new());
    }

    /// `{"inbox": [], "tables": ["<id>"]}`: no id when it is about all of its kind.
    fn told(&mut self) -> String {
        serde_json::to_string(&std::mem::take(&mut self.0)).unwrap_or_default()
    }
}

/// The spaces whose changes the person hears of.
async fn spaces(state: &AppState, scope: Scope) -> Result<HashSet<Uuid>, Error> {
    let mut tx = state.db.scoped(scope).await?;
    board::spaces(&mut tx).await
}

/// Server-Sent Events: a `board` event with every card, at first and each time one changes, and a
/// `changed` event that names what else changed for the person, without its content: `inbox`, `automations`,
/// `computers`, `people`, `tables` with the ids of the tables, or `all` when some may have been missed.
/// The stream ends after ten minutes: connect again to go on, and read again what is on screen.
#[utoipa::path(get, operation_id = "streamRequestCards", path = "/api/v1/runs/board/stream", tag = "runs",
    responses((status = 200, description = "text/event-stream of the cards and of what changed", content_type = "text/event-stream")))]
pub async fn stream(State(state): State<AppState>, Authed(ctx): Authed) -> ApiResult<impl IntoResponse> {
    let scope = ctx.scope();
    // Subscribe before the first read so nothing committed in between is missed.
    let mut rx = state.hub.subscribe();
    let mut inside = spaces(&state, scope).await?;
    let end = Instant::now() + LASTS;
    let stream = async_stream::stream! {
        let mut told = String::new();
        let mut known: HashMap<Uuid, bool> = HashMap::new();
        let mut changes = Changes::default();
        // When what changed is told, and the soonest it can be.
        let mut tell: Option<Instant> = None;
        let mut quiet = Instant::now();
        let mut reread = Instant::now();
        'outer: while Instant::now() < end {
            if Instant::now() >= reread {
                let cards = match read(&state, scope, Part::FIRST).await {
                    Ok(cards) => cards,
                    Err(e) => {
                        tracing::warn!(error = %e.message, "reading the request cards failed; ending stream");
                        break;
                    }
                };
                let now = serde_json::to_string(&cards).unwrap_or_default();
                if now != told {
                    yield Ok::<Event, Infallible>(Event::default().event("board").data(&now));
                    told = now;
                }
                reread = Instant::now() + REREAD;
            }
            loop {
                let until = tell.map_or(reread, |at| reread.min(at)).min(end);
                match tokio::time::timeout_at(until, rx.recv()).await {
                    Ok(Ok(HubMessage::Event { run_id, .. })) => {
                        let mine = match known.get(&run_id) {
                            Some(mine) => *mine,
                            None => match is_mine(&state, scope, run_id).await {
                                Ok(mine) => {
                                    if known.len() >= KNOWN_RUNS {
                                        known.clear();
                                    }
                                    known.insert(run_id, mine);
                                    mine
                                }
                                Err(_) => break 'outer,
                            },
                        };
                        if mine {
                            reread = reread.min(Instant::now() + TOGETHER);
                        }
                    }
                    Ok(Ok(HubMessage::Changed(change))) => {
                        let mine = match change.whose {
                            Whose::Person(person) => person == scope.user_id,
                            Whose::Space(space) => inside.contains(&space),
                        };
                        if !mine {
                            continue;
                        }
                        if change.kind == "people" {
                            match spaces(&state, scope).await {
                                Ok(now) => inside = now,
                                Err(_) => break 'outer,
                            }
                        }
                        changes.add(change);
                        tell.get_or_insert(quiet.max(Instant::now() + TOGETHER));
                    }
                    // Something may have been missed: all of it is read again.
                    Ok(Ok(HubMessage::Resync)) | Ok(Err(RecvError::Lagged(_))) => {
                        match spaces(&state, scope).await {
                            Ok(now) => inside = now,
                            Err(_) => break 'outer,
                        }
                        changes.all();
                        reread = reread.min(Instant::now() + TOGETHER);
                        tell.get_or_insert(quiet.max(Instant::now() + TOGETHER));
                    }
                    Ok(Err(RecvError::Closed)) => break 'outer,
                    Ok(Ok(HubMessage::Delta { .. } | HubMessage::Computer(_) | HubMessage::Room { .. })) => {}
                    Err(_) => break,
                }
            }
            if tell.is_some_and(|at| Instant::now() >= at) {
                yield Ok::<Event, Infallible>(Event::default().event("changed").data(changes.told()));
                quiet = Instant::now() + APART;
                tell = None;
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

/// Takes a card off the board; its requests stay in the history. Refused (409) while one of them
/// is at work or waits for the person.
#[utoipa::path(delete, operation_id = "putRequestCardAway", path = "/api/v1/runs/board/{card}", tag = "runs",
    params(("card" = Uuid, Path, description = "`id` of the card")),
    responses((status = 204), (status = 404, body = Problem), (status = 409, body = Problem)))]
pub async fn put_away(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(card): Path<Uuid>,
) -> ApiResult<StatusCode> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    board::put_away(&mut tx, card).await?;
    tx.commit().await.map_err(bragnan_db::db_err)?;
    Ok(StatusCode::NO_CONTENT)
}

/// The person read the answer of this request. Nothing changes while it has none.
#[utoipa::path(post, operation_id = "markRunSeen", path = "/api/v1/runs/{id}/seen", tag = "runs",
    params(("id" = Uuid, Path)),
    responses((status = 204), (status = 404, body = Problem)))]
pub async fn seen(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    runs::get(&mut tx, id).await?;
    board::seen(&mut tx, id).await?;
    tx.commit().await.map_err(bragnan_db::db_err)?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Serialize, ToSchema)]
pub struct TopicRequest {
    pub run_id: Uuid,
    pub conversation_id: Uuid,
    /// What was asked (at most 300 characters).
    pub question: String,
    pub status: String,
    #[schema(format = DateTime)]
    pub created_at: String,
    /// When its message was asked in several wordings (ADR-0199), the request of each, this one among them, the first
    /// one first. Empty otherwise. The other requests listed are those of the version the topic is at.
    pub versions: Vec<Uuid>,
}

#[derive(Serialize, ToSchema)]
pub struct TopicRequests {
    /// Null for a request in no topic: its conversation's are listed.
    pub context_id: Option<Uuid>,
    pub title: String,
    /// 200 at most, oldest first: the latest ones, or those before the one that was named.
    pub requests: Vec<TopicRequest>,
    /// There are older ones: ask again, `before` the first of these.
    pub more: bool,
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct TopicQuery {
    /// Only what was asked before this request of the topic.
    pub before: Option<Uuid>,
}

/// The topic of a request and what was asked in it, to go from one request to the next.
#[utoipa::path(get, operation_id = "getRunTopic", path = "/api/v1/runs/{id}/topic", tag = "runs",
    params(("id" = Uuid, Path), TopicQuery),
    responses((status = 200, body = TopicRequests), (status = 404, body = Problem)))]
pub async fn topic(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Query(q): Query<TopicQuery>,
) -> ApiResult<Json<TopicRequests>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let t = board::topic(&mut tx, id, q.before).await?;
    Ok(Json(TopicRequests {
        context_id: t.context_id,
        title: t.title,
        more: t.more,
        requests: t
            .requests
            .into_iter()
            .map(|r| TopicRequest {
                run_id: r.run_id,
                conversation_id: r.conversation_id,
                question: r.question,
                status: r.status,
                created_at: rfc3339(r.created_at),
                versions: r.versions,
            })
            .collect(),
    }))
}
