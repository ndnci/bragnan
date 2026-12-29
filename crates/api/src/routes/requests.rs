//! Every request of the person (ADR-0119): all their topics in one list, and looking for a request by its words
//! or with the assistant.

use axum::{
    Json,
    extract::{Query, State},
    http::StatusCode,
};
use bragnan_agent::arranging::Screen;
use bragnan_agent::board::CardState;
use bragnan_agent::private::Private;
use bragnan_agent::requests::{self, Finding, Found, Search, Sort, Topic, TopicsQuery};
use bragnan_agent::runs::{self, StartRun};
use bragnan_core::error::Error;
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use super::runs::{CreatedRun, rfc3339};
use crate::{
    auth::Authed,
    error::{ApiResult, Problem},
    state::AppState,
};

/// Characters of a search, at most.
const MAX_SEARCH: usize = 200;

/// A moment given in an address, as the API writes them (RFC 3339).
pub(super) fn moment(field: &'static str, value: Option<&str>) -> Result<Option<OffsetDateTime>, Error> {
    value
        .map(|v| OffsetDateTime::parse(v, &time::format_description::well_known::Rfc3339))
        .transpose()
        .map_err(|_| Error::field(field, "invalid"))
}

fn short(q: &str) -> Result<(), Error> {
    if q.chars().count() > MAX_SEARCH {
        return Err(Error::field("q", "too_long"));
    }
    Ok(())
}

#[derive(Deserialize, IntoParams)]
pub struct ListTopicsQuery {
    /// Only topics whose title or questions contain these words.
    pub q: Option<String>,
    /// Only topics at one of these states (those of a card), separated by commas.
    pub states: Option<String>,
    pub sort: Option<Sort>,
    pub ascending: Option<bool>,
    pub offset: Option<i64>,
    /// 1–200, default 50.
    pub limit: Option<i64>,
}

/// A topic, with the request that matters now: the one that waits for the person, else the one at work,
/// else the last.
#[derive(Serialize, ToSchema)]
#[schema(as = RequestTopic)]
pub struct TopicDto {
    /// The topic, or the conversation of a request that is in none.
    pub id: Uuid,
    pub context_id: Option<Uuid>,
    pub title: String,
    pub run_id: Uuid,
    pub conversation_id: Uuid,
    /// What was asked (at most 300 characters).
    pub question: String,
    /// As the `state` of a card.
    pub state: String,
    /// How many requests the topic holds. The versions of one message count once.
    pub requests: i64,
    /// Tokens the models read and wrote for all of them, helpers included.
    pub tokens: i64,
    /// What that cost, in millionths of the instance currency unit; 0 also when no price is known.
    pub cost_micros: i64,
    #[schema(format = DateTime)]
    pub first_at: String,
    #[schema(format = DateTime)]
    pub asked_at: String,
}

impl From<Topic> for TopicDto {
    fn from(t: Topic) -> Self {
        Self {
            id: t.id,
            context_id: t.context_id,
            title: t.title,
            run_id: t.run_id,
            conversation_id: t.conversation_id,
            question: t.question,
            state: t.state,
            requests: t.requests,
            tokens: t.tokens,
            cost_micros: t.cost_micros,
            first_at: rfc3339(t.first_at),
            asked_at: rfc3339(t.asked_at),
        }
    }
}

#[derive(Serialize, ToSchema)]
pub struct RequestTopics {
    /// How many topics fit, on every page.
    pub total: i64,
    pub topics: Vec<TopicDto>,
}

/// Every topic the person asked about, whatever the cards beside the sphere show.
#[utoipa::path(get, operation_id = "listRequestTopics", path = "/api/v1/runs/topics", tag = "runs", params(ListTopicsQuery),
    responses((status = 200, body = RequestTopics), (status = 422, body = Problem)))]
pub async fn topics(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Query(q): Query<ListTopicsQuery>,
) -> ApiResult<Json<RequestTopics>> {
    short(q.q.as_deref().unwrap_or_default())?;
    let states = q
        .states
        .as_deref()
        .unwrap_or_default()
        .split(',')
        .filter(|s| !s.is_empty())
        .map(|s| CardState::parse(s).ok_or_else(|| Error::field("states", "invalid")))
        .collect::<Result<Vec<_>, _>>()?;
    let query = TopicsQuery {
        search: q.q,
        states,
        sort: q.sort.unwrap_or_default(),
        ascending: q.ascending.unwrap_or(false),
        offset: q.offset.unwrap_or(0),
        limit: q.limit.unwrap_or(50),
    };
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let found = requests::topics(&mut tx, &query).await?;
    Ok(Json(RequestTopics {
        total: found.total,
        topics: found.topics.into_iter().map(Into::into).collect(),
    }))
}

#[derive(Deserialize, IntoParams)]
pub struct SearchRequestsQuery {
    /// Words that are all in the question, the answer or the title of the topic.
    pub q: String,
    /// Only requests asked before this: the `created_at` of the last one of the page before.
    #[param(format = DateTime)]
    pub before: Option<String>,
    /// 1–100, default 20.
    pub limit: Option<i64>,
}

#[derive(Serialize, ToSchema)]
pub struct FoundRequest {
    pub run_id: Uuid,
    pub conversation_id: Uuid,
    pub context_id: Option<Uuid>,
    /// The title of its topic.
    pub title: Option<String>,
    /// What was asked (at most 300 characters).
    pub question: String,
    /// As the `state` of a card.
    pub state: String,
    /// The part of the answer, or of the question, around the first word found.
    pub excerpt: String,
    #[schema(format = DateTime)]
    pub created_at: String,
}

impl From<Found> for FoundRequest {
    fn from(f: Found) -> Self {
        Self {
            run_id: f.run_id,
            conversation_id: f.conversation_id,
            context_id: f.context_id,
            title: f.title,
            question: f.question,
            state: f.state,
            excerpt: f.excerpt,
            created_at: rfc3339(f.created_at),
        }
    }
}

/// The requests that hold every word, in what was asked, the answer or the title of the topic; the last asked
/// first.
#[utoipa::path(get, operation_id = "searchRequests", path = "/api/v1/runs/search", tag = "runs", params(SearchRequestsQuery),
    responses((status = 200, body = Vec<FoundRequest>), (status = 422, body = Problem)))]
pub async fn search(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Query(q): Query<SearchRequestsQuery>,
) -> ApiResult<Json<Vec<FoundRequest>>> {
    short(&q.q)?;
    let search = Search {
        before: moment("before", q.before.as_deref())?,
        words: q.q,
        since: None,
        limit: q.limit.unwrap_or(20),
    };
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let found = requests::search(&mut tx, &search).await?;
    Ok(Json(found.into_iter().map(Into::into).collect()))
}

#[derive(Deserialize, ToSchema)]
pub struct FindRequestsRequest {
    /// What the person looks for, in their own words.
    #[schema(max_length = 2000)]
    pub question: String,
    /// Look in all of Bragnan, not only among the past requests: its screens and settings, tasks, files, tables,
    /// automations, memory.
    #[serde(default)]
    pub everywhere: bool,
}

/// Looks for past requests with the assistant: a request of its own, private, that can only search and whose
/// answer is a list, one line per request: `- [title](/requests/ID): why it fits`. With `everywhere`, each line gives
/// the address of a screen of the app, or of something the person has in it. Follow it, stop it and
/// pay for it as for any other; it is in no list, and deleted like private requests are.
#[utoipa::path(post, operation_id = "findRequests", path = "/api/v1/runs/find", tag = "runs", request_body = FindRequestsRequest,
    responses((status = 201, body = CreatedRun), (status = 403, body = Problem), (status = 422, body = Problem),
               (status = 429, body = Problem)))]
pub async fn find(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<FindRequestsRequest>,
) -> ApiResult<(StatusCode, Json<CreatedRun>)> {
    if req.question.chars().count() > 2000 {
        return Err(Error::field("question", "too_long").into());
    }
    let (run, message) = runs::start(
        &state.db,
        ctx.scope(),
        StartRun {
            text: req.question,
            private: Some(Private::WithMemory),
            finding: Some(if req.everywhere {
                Finding::Everywhere
            } else {
                Finding::Requests
            }),
            ..Default::default()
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

#[derive(Deserialize, ToSchema)]
pub struct SuggestLayoutsRequest {
    /// How the person would like their home screen, in their own words.
    #[schema(max_length = 2000)]
    pub question: String,
    /// The screen it is for.
    #[serde(default)]
    pub screen: Screen,
}

/// Asks the assistant which arrangements of the home screen suit what the person describes: a request of its
/// own, private, without a tool, that knows nothing of the person and changes nothing. Its answer is a list, one
/// line per arrangement: `- identifier: why it suits`, of `contracts/layouts.json`. Follow it, stop it and pay
/// for it as for any other; it is in no list, and deleted like private requests are.
#[utoipa::path(post, operation_id = "suggestLayouts", path = "/api/v1/me/layouts/suggest", tag = "profile", request_body = SuggestLayoutsRequest,
    responses((status = 201, body = CreatedRun), (status = 403, body = Problem), (status = 422, body = Problem),
               (status = 429, body = Problem)))]
pub async fn suggest_layouts(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<SuggestLayoutsRequest>,
) -> ApiResult<(StatusCode, Json<CreatedRun>)> {
    if req.question.chars().count() > 2000 {
        return Err(Error::field("question", "too_long").into());
    }
    let (run, message) = runs::start(
        &state.db,
        ctx.scope(),
        StartRun {
            text: req.question,
            private: Some(Private::Blank),
            arranging: Some(req.screen),
            ..Default::default()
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
