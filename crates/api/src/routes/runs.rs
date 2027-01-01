//! Runs (ADR-0005): send a message to the agent, follow its work live over SSE, cancel it.

use std::convert::Infallible;
use std::time::Duration;

use axum::{
    Json,
    extract::{Path, Query, State},
    http::{HeaderMap, HeaderName, StatusCode, header},
    response::{
        IntoResponse, Response,
        sse::{Event, KeepAlive, Sse},
    },
};
use bragnan_agent::{
    accept_all, advice, answer_pictures, compare,
    events::{self, RunEvent},
    goals,
    hub::HubMessage,
    link_previews,
    private::{self, Private},
    protocol::{DELTA_EVENT, THOUGHT_EVENT},
    runs::{self, Conversation, Message, Run, StartRun},
    sources, threads, versions,
};
use bragnan_core::Error;
use bragnan_db::{Scope, db_err, sqlx};
use bragnan_identity::avatar::StoredPicture;
use bragnan_notify::text::texts;
use serde::{Deserialize, Serialize};
use tokio::sync::broadcast::error::RecvError;
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use crate::{
    auth::Authed,
    error::{ApiResult, BlockedDto, Problem},
    state::AppState,
};

/// How much a request thinks before it answers.
#[derive(Debug, Clone, Copy, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ThinkingRequest {
    /// At once: no thinking, or as little as the model allows.
    Quick,
    /// More than usual: slower, and it costs more.
    Deep,
}

impl From<ThinkingRequest> for bragnan_providers::Thinking {
    fn from(t: ThinkingRequest) -> Self {
        match t {
            ThinkingRequest::Quick => Self::Quick,
            ThinkingRequest::Deep => Self::Deep,
        }
    }
}

#[derive(Deserialize, ToSchema)]
pub struct CreateRunRequest {
    /// What the user asked, as typed in the composer.
    pub text: String,
    /// Continue this conversation. Without it the request stands alone, and the agent finds the topic it
    /// is about.
    pub conversation_id: Option<Uuid>,
    /// The person asked for a new topic. One that exists is used only when it is the very same subject,
    /// and the `context.routed` event says so.
    #[serde(default)]
    pub new_topic: bool,
    /// Work in this context (topic); without it the agent files the message itself.
    pub context_id: Option<Uuid>,
    /// The topic of the request on screen: the message stays in it unless it is about something else
    /// (ADR-0116).
    pub near_context_id: Option<Uuid>,
    /// Files to attach (upload them to Files first). At most 10.
    #[serde(default)]
    pub attachments: Vec<Uuid>,
    /// This client can show a guide over its screens (the `guide.shown` event). Without it the
    /// agent explains the way in words.
    #[serde(default)]
    pub shows_guides: bool,
    /// A model chosen for this message only. Another one answers only when it fails and this
    /// instance lets another take over. Refused with
    /// `model_choice_off`, `model_not_allowed`, `model_unavailable` or `model_unknown` (field
    /// `model`). Without it, the person's kept choice applies, else their profile.
    pub model: Option<ChosenModelRequest>,
    /// The space the person is working in (the one open in the app), whose setting says whether
    /// a model may be chosen. Defaults to their personal space.
    pub workspace_id: Option<Uuid>,
    /// A deep research (ADR-0098): the larger limits the instance sets for one, and its way of
    /// working. Needs the `deep_research` capability.
    #[serde(default)]
    pub research: bool,
    /// How much it thinks before it answers (ADR-0170). Without it, as its model usually does. Refused when the
    /// instance keeps people from choosing; a model that cannot follow answers all the same, and
    /// `thinking_unheard` names it.
    pub thinking: Option<ThinkingRequest>,
    /// It cannot wait (ADR-0172): the person's other requests stop where they are, between two steps, and go
    /// on by themselves once it is done. Which ones is the preference `urgent` of the person; refused with
    /// `urgent_off` (field `urgent`) when they turned it off.
    #[serde(default)]
    pub urgent: bool,
    /// It checks its answer before it gives it (ADR-0237): what was asked becomes a few points, the answer is judged against them by
    /// a call apart, and what does not hold is corrected, three times at most. It takes longer and costs more; the `run.check` events
    /// say where it is. Refused with `feature_off` (field `check`) when an administrator turned it off.
    #[serde(default)]
    pub check: bool,
    /// The person wants a quick answer (ADR-0286): no deep research, no helper, no check of the answer, a few searches at most. After a
    /// few minutes it answers with what it has, and says what it did not check; it never waits at a limit of the instance. Without effect
    /// with `research` or `goal`. Refused with `feature_off` (field `fast`) when an administrator turned it off.
    #[serde(default)]
    pub fast: bool,
    /// The message is a goal (ADR-0193): this request is its first turn, and others follow by themselves in the conversation until it is
    /// reached, ten at most. A conflict (field `goal`) says why it cannot be: `goal_under_way`, `goals_full`, `goal_private`,
    /// `goal_in_a_space`, `contains_secret`. Refused with `feature_off` when an administrator turned goals off.
    #[serde(default)]
    pub goal: bool,
    /// What the assistant does in this conversation is accepted beforehand (ADR-0283), from this message on: it stops asking, but
    /// for a few things such as paying. `false` takes it back; without it, the conversation stays as it is. Refused with
    /// `feature_off` (field `accept_all`) when an administrator turned it off.
    pub accept_all: Option<bool>,
    /// The most it may cost, its helpers included, in millionths of the instance currency unit
    /// (1 to 10^12). Reached, the request waits for the person (`stop_reason` `request_budget`).
    pub budget_micros: Option<i64>,
    /// How long it may work, in minutes (1 to 10080), time paused or waiting not counted.
    pub time_limit_min: Option<i32>,
    /// A private request (ADR-0118): nothing is learned from it, no list shows it, and its conversation
    /// is deleted some time after its last message. `with_memory`: answered with what is known of the
    /// person; `blank`: the model gets nothing about them. What follows in that conversation is private
    /// too, without saying it again.
    pub private: Option<Private>,
    /// The first conversation, for a person who does not know where to begin: the assistant asks a few short
    /// questions, says what it understood, and saves it once they agree. What follows in the conversation is
    /// part of it. Without effect on a private request or a deep research.
    #[serde(default)]
    pub introduction: bool,
    /// An earlier message of the person, by its request, asked again with this text (ADR-0199). It opens another version
    /// of the conversation: what was said before that message is known, what followed it is not, and the first version
    /// stays. Its conversation, its topic and its limits are kept, and its files unless others are attached. `409`
    /// while that request is not over.
    pub edits: Option<Uuid>,
    /// It is written in this conversation of a shared space (ADR-0271): all the members of the space read it and its answer. It has what
    /// the space shares, and nothing of the person. Only files of the space go with it (field `attachments`, `not_in_space`).
    pub thread_id: Option<Uuid>,
    /// It begins a conversation of the space `workspace_id`, which all its members read, as with `thread_id`.
    #[serde(default)]
    pub shared: bool,
    /// With `edits`: only what is said here goes with the message. Its earlier files, its deep research, its thinking,
    /// its budget and its time are not taken again, for a client that showed them and let the person change them.
    #[serde(default)]
    pub as_sent: bool,
    /// What is not said here is as the person usually gives it to their requests (ADR-0269): the preferences `usual_…`.
    /// Without it, as the instance and the model do. A client that shows those preferences in its message box sends what is
    /// left of them, and not this.
    #[serde(default)]
    pub usual: bool,
}

#[derive(Deserialize, ToSchema)]
pub struct ChosenModelRequest {
    pub provider_id: Uuid,
    pub model: String,
}

#[derive(Serialize, ToSchema)]
pub struct RunDto {
    pub id: Uuid,
    pub conversation_id: Uuid,
    /// `queued`, `running`, `waiting_user`, `paused`, `succeeded`, `failed` or `cancelled`.
    pub status: String,
    pub cancel_requested: bool,
    /// The user asked to pause; the run stops at its next checkpoint.
    pub pause_requested: bool,
    /// Helper runs (delegation) point to the run that started them.
    pub parent_run_id: Option<Uuid>,
    /// The agent's plan for multi-step work: `[{title, status}]`, status `pending`, `in_progress` or `done`.
    pub plan: Option<serde_json::Value>,
    /// Why the run stopped early: `max_steps`, `max_tool_calls`, `budget_exceeded` (tokens),
    /// `time_limit`, `request_budget` (the budget the person gave it), `cost_unknown` (it has a budget, and
    /// the cost of its model is not known), `spending_limit`,
    /// `loop_detected` or `no_progress`. A request the person asked in the app waits for them
    /// (`paused`) at the first six: they give it more (`PATCH /runs/{id}/limits`) or ask for
    /// what it has (`POST /runs/{id}/conclude`).
    pub stop_reason: Option<String>,
    /// The context (topic) the run works in.
    pub context_id: Option<Uuid>,
    pub model: Option<String>,
    /// The person chose the model: `message` (for this message only) or `kept` (their choice
    /// for every message). Null: their profile decided.
    pub model_chosen_by: Option<String>,
    /// Why the run moved to the performance models: `writes_code` (it wrote code), `code_helper`
    /// (a helper started for code) or `stuck` (it went round in circles and started afresh).
    pub performance_reason: Option<String>,
    pub tokens_in: i64,
    pub tokens_out: i64,
    /// Cost in millionths of the instance currency unit.
    pub cost_micros: i64,
    /// What the request cost so far, its helpers included.
    pub spent_micros: i64,
    /// The most it may cost, as the person set it.
    pub budget_micros: Option<i64>,
    /// How long it may work, in minutes, as the person set it.
    pub time_limit_min: Option<i32>,
    /// Minutes it worked so far, pauses and waits not counted.
    pub worked_min: i64,
    /// The same, in seconds.
    pub worked_secs: i64,
    /// Who turned deep research on: `person` or `agent`; `never`: the person turned it off.
    pub research: Option<String>,
    /// Why the assistant turned it on, in the person's language.
    pub research_reason: Option<String>,
    /// How much the person asked it to think: `quick`, `deep`, or null as usual.
    pub thinking: Option<String>,
    /// The model that could not be asked to.
    pub thinking_unheard: Option<String>,
    /// The person's other requests give way to it.
    pub urgent: bool,
    /// It checks its answer before it gives it (ADR-0237).
    pub check: bool,
    /// The person wants a quick answer (ADR-0286).
    pub fast: bool,
    /// The person gave a goal with it (ADR-0193): this request is its first turn.
    pub goal: bool,
    /// What the assistant does in its conversation is accepted beforehand (ADR-0283). `null` where it cannot be: others write there.
    pub accept_all: Option<bool>,
    /// What it proposed the person (ADR-0230): `think`, `compare`, `research`, `automate`, `check` or `goal` under its answer, or `urgent`: their
    /// words say that it cannot wait, and it could go before their other requests.
    pub advice: Option<String>,
    /// It is paused, or about to be, to let an urgent request go first, and goes on by itself after it.
    pub gives_way_to: Option<OtherRequestDto>,
    /// It is paused until this request ends, whose result it needs, and goes on by itself then.
    pub waits_for: Option<OtherRequestDto>,
    /// The request that handed this one over: its words are the assistant's.
    pub handed_by: Option<OtherRequestDto>,
    /// How many times it was given the limits of the instance again.
    pub rounds: i16,
    /// How many of those it went on by itself, as its person lets it (ADR-0223).
    pub went_on: i16,
    /// The person asked for what it found so far: it writes its conclusion.
    pub conclude: bool,
    pub error_code: Option<String>,
    pub error_message: Option<String>,
    /// Sequence number of the latest event (resume cursor).
    pub last_seq: i64,
    #[schema(format = DateTime)]
    pub created_at: String,
    #[schema(format = DateTime)]
    pub started_at: Option<String>,
    #[schema(format = DateTime)]
    pub finished_at: Option<String>,
    /// Its conversation is private: `with_memory` or `blank` (ADR-0118).
    pub private: Option<String>,
    /// The conversation of a shared space it was written in, which all its members read (ADR-0271).
    pub thread_id: Option<Uuid>,
    /// Why it has not started yet, in the answer to `GET /runs/{id}` only (ADR-0142).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub waits: Option<BlockedDto>,
    /// What was asked, in the answer to `GET /runs/{id}` only (opening a request by its address).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub question: Option<String>,
    /// The files sent with it (ids in Files), in the same answer only: what asking again needs.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attachments: Option<Vec<Uuid>>,
    /// What came with what was asked, as it is shown there: files that were deleted since are told as such.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub files: Option<Vec<SentFileDto>>,
}

/// Another request of the person: the urgent one it lets go first, the one it waits for, or the one that
/// handed it over.
#[derive(Serialize, ToSchema)]
pub struct OtherRequestDto {
    pub id: Uuid,
    /// Its title or what it was asked, shortened; nothing when it is private or deleted.
    pub request: Option<String>,
}

/// A file sent with a request.
#[derive(Serialize, ToSchema)]
pub struct SentFileDto {
    pub id: Uuid,
    pub name: String,
    /// Read from its bytes: a picture (`image/…`) has a small copy at `/files/{id}/picture`.
    pub mime: String,
    pub size: i64,
    /// Since when it is in the trash, or was deleted for good.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(format = DateTime)]
    pub deleted_at: Option<String>,
    /// It was deleted for good: nothing of it can be opened any more.
    pub gone: bool,
}

impl From<runs::SentFile> for SentFileDto {
    fn from(f: runs::SentFile) -> Self {
        SentFileDto {
            id: f.id,
            name: f.name,
            mime: f.mime,
            size: f.size,
            deleted_at: f.deleted_at.map(rfc3339),
            gone: f.gone,
        }
    }
}

pub(crate) fn rfc3339(t: time::OffsetDateTime) -> String {
    t.format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_default()
}

impl From<Run> for RunDto {
    fn from(r: Run) -> Self {
        RunDto {
            id: r.id,
            conversation_id: r.conversation_id,
            status: r.status,
            cancel_requested: r.cancel_requested,
            pause_requested: r.pause_requested,
            parent_run_id: r.parent_run_id,
            plan: r.plan,
            stop_reason: r.stop_reason,
            context_id: r.context_id,
            model: r.model,
            model_chosen_by: r.model_chosen_by,
            performance_reason: r.performance_reason,
            tokens_in: r.tokens_in,
            tokens_out: r.tokens_out,
            cost_micros: r.cost_micros,
            spent_micros: r.spent_micros,
            budget_micros: r.budget_micros,
            time_limit_min: r.time_limit_min,
            worked_min: r.worked_ms / 60_000,
            worked_secs: r.worked_ms / 1_000,
            research: r.research,
            research_reason: r.research_reason,
            thinking: r.thinking,
            thinking_unheard: r.thinking_unheard,
            urgent: r.urgent,
            check: r.self_check,
            fast: r.fast,
            goal: r.goal,
            accept_all: r.space_id.is_none().then_some(r.accept_all),
            advice: r.advice,
            gives_way_to: r.gives_way_to.map(|id| OtherRequestDto {
                id,
                request: r.gives_way_to_request,
            }),
            waits_for: r.waits_for.map(|id| OtherRequestDto {
                id,
                request: r.waits_for_request,
            }),
            handed_by: r.handed_by.map(|id| OtherRequestDto {
                id,
                request: r.handed_by_request,
            }),
            rounds: r.rounds,
            went_on: r.went_on,
            conclude: r.conclude,
            error_code: r.error_code,
            error_message: r.error_message,
            last_seq: r.last_seq,
            created_at: rfc3339(r.created_at),
            started_at: r.started_at.map(rfc3339),
            finished_at: r.finished_at.map(rfc3339),
            private: r.private,
            thread_id: r.thread_id,
            waits: None,
            question: None,
            attachments: None,
            files: None,
        }
    }
}

#[derive(Serialize, ToSchema)]
pub struct MessageDto {
    pub id: Uuid,
    pub conversation_id: Uuid,
    /// `user`, `agent` or `system`.
    pub role: String,
    pub content: String,
    pub run_id: Option<Uuid>,
    /// The context (topic) it belongs to.
    pub context_id: Option<Uuid>,
    /// Written in private mode: deleted after a day, never remembered.
    pub ephemeral: bool,
    /// Attached files (ids in Files), in order.
    pub attachments: Vec<Uuid>,
    #[schema(format = DateTime)]
    pub created_at: String,
}

impl From<Message> for MessageDto {
    fn from(m: Message) -> Self {
        MessageDto {
            id: m.id,
            conversation_id: m.conversation_id,
            role: m.role,
            content: m.content,
            run_id: m.run_id,
            context_id: m.context_id,
            ephemeral: m.ephemeral,
            attachments: m.attachments,
            created_at: rfc3339(m.created_at),
        }
    }
}

#[derive(Serialize, ToSchema)]
pub struct ConversationDto {
    pub id: Uuid,
    pub title: Option<String>,
    /// The agent it was imported from (`openclaw`, `chatgpt`…, and the others an import reads);
    /// an imported conversation is read only.
    pub imported_from: Option<String>,
    #[schema(format = DateTime)]
    pub created_at: String,
    #[schema(format = DateTime)]
    pub updated_at: String,
}

impl From<Conversation> for ConversationDto {
    fn from(c: Conversation) -> Self {
        ConversationDto {
            id: c.id,
            title: c.title,
            imported_from: c.imported_from,
            created_at: rfc3339(c.created_at),
            updated_at: rfc3339(c.updated_at),
        }
    }
}

#[derive(Serialize, ToSchema)]
pub struct RunEventDto {
    pub seq: i64,
    pub step_id: Option<Uuid>,
    /// `run.status`, `step.created`, `step.updated`, `message.created` or `usage`.
    #[serde(rename = "type")]
    pub kind: String,
    pub payload: serde_json::Value,
    #[schema(format = DateTime)]
    pub created_at: String,
}

impl From<RunEvent> for RunEventDto {
    fn from(e: RunEvent) -> Self {
        RunEventDto {
            seq: e.seq,
            step_id: e.step_id,
            kind: e.kind,
            payload: e.payload,
            created_at: rfc3339(e.created_at),
        }
    }
}

#[derive(Serialize, ToSchema)]
pub struct CreatedRun {
    pub run: RunDto,
    pub message: MessageDto,
}

#[utoipa::path(post, operation_id = "startRun", path = "/api/v1/runs", tag = "runs", request_body = CreateRunRequest,
    responses((status = 201, body = CreatedRun), (status = 403, body = Problem), (status = 409, body = Problem),
               (status = 422, body = Problem), (status = 429, body = Problem)))]
pub async fn create(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<CreateRunRequest>,
) -> ApiResult<(StatusCode, Json<CreatedRun>)> {
    if req.edits.is_some() && !state.cfg.features.has(versions::FEATURE) {
        return Err(Error::field("edits", "feature_off").into());
    }
    let thread = match (req.thread_id, req.shared, req.workspace_id) {
        (None, false, _) => None,
        _ if !state.cfg.features.has(threads::FEATURE) => {
            return Err(Error::field("thread_id", "feature_off").into());
        }
        (Some(id), ..) => Some(threads::Written::In(id)),
        (None, true, Some(space)) => Some(threads::Written::New { space }),
        (None, true, None) => return Err(Error::field("workspace_id", "required").into()),
    };
    if req.check && !state.cfg.features.has(bragnan_agent::self_check::FEATURE) {
        return Err(Error::field("check", "feature_off").into());
    }
    if req.fast && !state.cfg.features.has(runs::FAST_FEATURE) {
        return Err(Error::field("fast", "feature_off").into());
    }
    if req.accept_all == Some(true) && !state.cfg.features.has(accept_all::FEATURE) {
        return Err(Error::field("accept_all", "feature_off").into());
    }
    if req.goal && !state.cfg.features.has(goals::FEATURE) {
        return Err(Error::field("goal", "feature_off").into());
    }
    if req.thinking.is_some() && !state.cfg.thinking_choice {
        return Err(Error::field("thinking", "thinking_off").into());
    }
    let mut input = StartRun {
        text: req.text,
        conversation_id: req.conversation_id,
        near_context_id: req.near_context_id,
        new_topic: req.new_topic,
        context_id: req.context_id,
        automation: None,
        task: None,
        goal: req.goal.then_some(goals::Towards::Said),
        attachments: req.attachments,
        shows_guides: req.shows_guides,
        model: req.model.map(|m| (m.provider_id, m.model)),
        workspace_id: req.workspace_id,
        research: req.research,
        thinking: req.thinking.map(Into::into),
        urgent: req.urgent,
        self_check: req.check,
        fast: req.fast,
        accept_all: req.accept_all,
        handed: None,
        budget_micros: req.budget_micros,
        time_limit_min: req.time_limit_min,
        private: req.private,
        finding: None,
        arranging: None,
        notes: None,
        introduction: req.introduction,
        edits: req.edits,
        as_sent: req.as_sent,
        compared: false,
        interprets: None,
        moving: None,
        import: None,
        space: None,
        thread,
        about_automation: None,
    };
    if req.usual {
        input = bragnan_agent::usual::given(&state.db, ctx.scope(), input).await?;
    }
    let (mut run, message) = runs::start(&state.db, ctx.scope(), input).await?;
    // The request is on its way: what could be proposed beside it never fails it.
    match advised(&state, ctx.scope(), &run, &message.content).await {
        Ok(true) => run.advice = Some("urgent".into()),
        Ok(false) => {}
        Err(e) => tracing::warn!(error = %e.message, "what to propose with a request could not be read"),
    }
    Ok((
        StatusCode::CREATED,
        Json(CreatedRun {
            run: run.into(),
            message: message.into(),
        }),
    ))
}

/// Notes that the person took what the answer before proposed; whether this one could go before the others (ADR-0230).
async fn advised(state: &AppState, scope: Scope, run: &runs::Run, text: &str) -> Result<bool, Error> {
    let mut tx = state.db.scoped(scope).await?;
    advice::taken_by(&mut tx, run).await?;
    let first = advice::could_go_first(&mut tx, &state.cfg.features, run, text).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(first)
}

#[derive(Deserialize, IntoParams)]
pub struct ListRunsQuery {
    pub conversation_id: Option<Uuid>,
    /// 1–200, default 50.
    pub limit: Option<i64>,
}

#[utoipa::path(get, operation_id = "listRuns", path = "/api/v1/runs", tag = "runs", params(ListRunsQuery),
    responses((status = 200, body = Vec<RunDto>)))]
pub async fn list(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Query(q): Query<ListRunsQuery>,
) -> ApiResult<Json<Vec<RunDto>>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let rows = runs::list(&mut tx, q.conversation_id, q.limit.unwrap_or(50)).await?;
    Ok(Json(rows.into_iter().map(Into::into).collect()))
}

#[utoipa::path(get, operation_id = "getRun", path = "/api/v1/runs/{id}", tag = "runs", params(("id" = Uuid, Path)),
    responses((status = 200, body = RunDto), (status = 404, body = Problem)))]
pub async fn get(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<RunDto>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let run = runs::get(&mut tx, id).await?;
    let asked = runs::question(&mut tx, &run).await?;
    let files: Vec<SentFileDto> = match &asked {
        Some(m) => {
            let sent = runs::sent_files(&mut tx, m.id).await?;
            sent.into_iter().map(Into::into).collect()
        }
        None => Vec::new(),
    };
    let files = (!files.is_empty()).then_some(files);
    let (question, attachments) = asked.map(|m| (m.content, m.attachments)).unzip();
    tx.commit().await.map_err(bragnan_db::db_err)?;
    let waits = runs::waits(&state.db, ctx.scope(), &run).await?.map(Into::into);
    Ok(Json(RunDto {
        waits,
        question,
        attachments,
        files,
        ..run.into()
    }))
}

/// The answer of a request, to paste somewhere else: its views (charts, tables, cards) are written out in
/// the person's language, and its links open this instance.
#[derive(Serialize, ToSchema)]
#[schema(as = AnswerCopy)]
pub struct AnswerCopyDto {
    pub markdown: String,
    /// The same with its headings, lists and tables, for an email or a document. No picture, no program.
    pub html: String,
}

#[utoipa::path(get, operation_id = "copyAnswer", path = "/api/v1/runs/{id}/answer", tag = "runs", params(("id" = Uuid, Path)),
    responses((status = 200, body = AnswerCopyDto), (status = 404, body = Problem)))]
pub async fn copy_answer(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<AnswerCopyDto>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let run = runs::get(&mut tx, id).await?;
    let (locale, answer): (String, Option<String>) = sqlx::query_as(
        "SELECT u.locale, (SELECT m.content FROM messages m WHERE m.run_id = $1 AND m.role = 'agent'
                           ORDER BY m.created_at DESC LIMIT 1)
         FROM users u WHERE u.id = app_user()",
    )
    .bind(run.id)
    .fetch_one(&mut *tx)
    .await
    .map_err(db_err)?;
    let answer = answer.ok_or_else(Error::not_found)?;
    let whole = bragnan_core::app_links::absolute(&answer, &state.cfg.public_url);
    let copied = bragnan_views::copy(&whole, &texts(&locale).views, &locale);
    Ok(Json(AnswerCopyDto {
        markdown: copied.markdown,
        html: copied.html,
    }))
}

#[utoipa::path(post, operation_id = "cancelRun", path = "/api/v1/runs/{id}/cancel", tag = "runs", params(("id" = Uuid, Path)),
    responses((status = 200, body = RunDto), (status = 404, body = Problem), (status = 409, body = Problem)))]
pub async fn cancel(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<RunDto>> {
    let run = runs::cancel(&state.db, ctx.scope(), id).await?;
    // One that was waiting is over at once, with no worker to close its browser.
    if let Some(client) = &state.sandbox {
        bragnan_agent::browser_sessions::close_ended(&state.db, &state.envelope, ctx.scope(), client).await;
    }
    Ok(Json(run.into()))
}

#[utoipa::path(post, operation_id = "pauseRun", path = "/api/v1/runs/{id}/pause", tag = "runs", params(("id" = Uuid, Path)),
    responses((status = 200, body = RunDto), (status = 404, body = Problem), (status = 409, body = Problem)))]
pub async fn pause(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<RunDto>> {
    Ok(Json(runs::pause(&state.db, ctx.scope(), id).await?.into()))
}

#[utoipa::path(post, operation_id = "resumeRun", path = "/api/v1/runs/{id}/resume", tag = "runs", params(("id" = Uuid, Path)),
    responses((status = 200, body = RunDto), (status = 404, body = Problem), (status = 409, body = Problem)))]
pub async fn resume(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<RunDto>> {
    Ok(Json(runs::resume(&state.db, ctx.scope(), id).await?.into()))
}

#[derive(Deserialize, ToSchema)]
pub struct UrgentRequest {
    pub urgent: bool,
}

/// Marks a request in progress as urgent, or not any more: the person's other requests let it go first, or go
/// on at once.
#[utoipa::path(put, operation_id = "setRunUrgent", path = "/api/v1/runs/{id}/urgent", tag = "runs", params(("id" = Uuid, Path)),
    request_body = UrgentRequest,
    responses((status = 200, body = RunDto), (status = 404, body = Problem), (status = 409, body = Problem),
              (status = 422, body = Problem)))]
pub async fn set_urgent(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<UrgentRequest>,
) -> ApiResult<Json<RunDto>> {
    let run = bragnan_agent::urgent::set(&state.db, ctx.scope(), id, req.urgent).await?;
    if req.urgent {
        let mut tx = state.db.scoped(ctx.scope()).await?;
        advice::taken(&mut tx, id, "urgent").await?;
        tx.commit().await.map_err(bragnan_db::db_err)?;
    }
    Ok(Json(run.into()))
}

#[derive(Deserialize, ToSchema)]
pub struct AcceptAllRequest {
    pub accept_all: bool,
}

/// Accepts beforehand what the assistant does in the conversation of this request (ADR-0283), or not any more. What
/// already waits for the person there goes on, but for the few things that always wait, such as paying.
#[utoipa::path(put, operation_id = "setAcceptAll", path = "/api/v1/runs/{id}/accept-all", tag = "runs", params(("id" = Uuid, Path)),
    request_body = AcceptAllRequest,
    responses((status = 200, body = RunDto), (status = 404, body = Problem), (status = 409, body = Problem),
              (status = 422, body = Problem)))]
pub async fn set_accept_all(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<AcceptAllRequest>,
) -> ApiResult<Json<RunDto>> {
    if req.accept_all && !state.cfg.features.has(accept_all::FEATURE) {
        return Err(Error::field("accept_all", "feature_off").into());
    }
    let run = accept_all::set(&state.db, ctx.scope(), id, req.accept_all).await?;
    Ok(Json(run.into()))
}

/// How a request is launched again.
#[derive(Deserialize, ToSchema, Default)]
pub struct RetryRequest {
    /// From the beginning, for one that is over however it ended: the same message, with its files and its limits, gets
    /// another answer, a version beside the first one (ADR-0199). The request in the response is then a new one. Refused with
    /// `feature_off` (field `anew`) when an administrator turned versions off.
    #[serde(default)]
    pub anew: bool,
    /// The model for this try; without it, the person's kept choice or the settings.
    pub model: Option<ChosenModelRequest>,
    /// The space the person is working in, whose setting says whether a model may be chosen.
    pub workspace_id: Option<Uuid>,
}

/// Launches a request again. One that failed or was stopped goes on with what it had already found: the same request.
/// With `anew`, its message gets another answer from the beginning. Either way the message is in its conversation once.
#[utoipa::path(post, operation_id = "retryRun", path = "/api/v1/runs/{id}/retry", tag = "runs", params(("id" = Uuid, Path)),
    request_body = RetryRequest,
    responses((status = 200, body = RunDto), (status = 404, body = Problem), (status = 409, body = Problem),
              (status = 422, body = Problem), (status = 429, body = Problem)))]
pub async fn retry(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<RetryRequest>,
) -> ApiResult<Json<RunDto>> {
    let model = req.model.map(|m| (m.provider_id, m.model));
    if req.anew && !state.cfg.features.has(versions::FEATURE) {
        return Err(Error::field("anew", "feature_off").into());
    }
    let run = if req.anew {
        let goals = state.cfg.features.has(goals::FEATURE);
        runs::ask_anew(&state.db, ctx.scope(), id, model, req.workspace_id, goals).await?
    } else {
        runs::retry(&state.db, ctx.scope(), id, model, req.workspace_id).await?
    };
    Ok(Json(run.into()))
}

/// Deletes a request that is over, for good, with its answer and its steps. What it made, what was remembered from
/// it and what it cost stay.
#[utoipa::path(delete, operation_id = "deleteRun", path = "/api/v1/runs/{id}", tag = "runs", params(("id" = Uuid, Path)),
    responses((status = 204), (status = 404, body = Problem), (status = 409, body = Problem)))]
pub async fn delete(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    bragnan_agent::erase::erase(&state.db, ctx.scope(), &[id]).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// What changes in what a request may use; what is left out stays.
#[derive(Deserialize, ToSchema)]
pub struct LimitsRequest {
    /// The most it may cost, in millionths of the instance currency unit; `null`: no budget of
    /// its own.
    #[serde(default, deserialize_with = "present")]
    #[schema(value_type = Option<i64>)]
    pub budget_micros: Option<Option<i64>>,
    /// How long it may work, in minutes; `null`: as long as the instance allows.
    #[serde(default, deserialize_with = "present")]
    #[schema(value_type = Option<i32>)]
    pub time_limit_min: Option<Option<i32>>,
    /// Deep research on, or off (the assistant then does not turn it on again).
    pub research: Option<bool>,
    /// A quick answer from now on (ADR-0286), or not any more. Turned on, a deep research ends, a request that waits at a limit of the
    /// instance goes on, and one that worked long enough answers at once with what it has. Refused with `feature_off` (field `fast`)
    /// when an administrator turned it off.
    pub fast: Option<bool>,
    /// The limits of the instance once more (steps, actions, tokens, helpers, time).
    #[serde(default)]
    pub more: bool,
}

/// A field sent as `null` is `Some(None)`; one left out is `None`.
fn present<'de, D, T>(d: D) -> Result<Option<Option<T>>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(d).map(Some)
}

/// Changes what a request may use. One that waits at a limit goes on when the change is about
/// that limit.
#[utoipa::path(patch, operation_id = "setRunLimits", path = "/api/v1/runs/{id}/limits", tag = "runs",
    params(("id" = Uuid, Path)), request_body = LimitsRequest,
    responses((status = 200, body = RunDto), (status = 403, body = Problem), (status = 404, body = Problem),
              (status = 409, body = Problem), (status = 422, body = Problem)))]
pub async fn set_limits(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<LimitsRequest>,
) -> ApiResult<Json<RunDto>> {
    if req.fast == Some(true) && !state.cfg.features.has(runs::FAST_FEATURE) {
        return Err(Error::field("fast", "feature_off").into());
    }
    let change = runs::LimitsChange {
        budget_micros: req.budget_micros,
        time_limit_min: req.time_limit_min,
        research: req.research,
        fast: req.fast,
        more: req.more,
    };
    Ok(Json(
        runs::set_limits(&state.db, ctx.scope(), id, change).await?.into(),
    ))
}

/// Asks the request for what it found so far: it stops working and writes its conclusion.
#[utoipa::path(post, operation_id = "concludeRun", path = "/api/v1/runs/{id}/conclude", tag = "runs",
    params(("id" = Uuid, Path)),
    responses((status = 200, body = RunDto), (status = 404, body = Problem), (status = 409, body = Problem)))]
pub async fn conclude(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<RunDto>> {
    Ok(Json(runs::conclude(&state.db, ctx.scope(), id).await?.into()))
}

#[derive(Deserialize, ToSchema)]
pub struct SteerRequest {
    /// Extra instruction for the running agent, read at its next step.
    pub text: String,
}

#[utoipa::path(post, operation_id = "steerRun", path = "/api/v1/runs/{id}/steer", tag = "runs", params(("id" = Uuid, Path)),
    request_body = SteerRequest,
    responses((status = 201, body = MessageDto), (status = 404, body = Problem), (status = 409, body = Problem), (status = 422, body = Problem)))]
pub async fn steer(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<SteerRequest>,
) -> ApiResult<(StatusCode, Json<MessageDto>)> {
    let m = runs::steer(&state.db, ctx.scope(), id, &req.text).await?;
    Ok((StatusCode::CREATED, Json(m.into())))
}

#[derive(Deserialize, IntoParams)]
pub struct EventsQuery {
    /// Return events with a sequence number greater than this (resume cursor). Default 0.
    pub after: Option<i64>,
    /// 1–1000, default 200.
    pub limit: Option<i64>,
}

#[utoipa::path(get, operation_id = "listRunEvents", path = "/api/v1/runs/{id}/events", tag = "runs", params(("id" = Uuid, Path), EventsQuery),
    responses((status = 200, body = Vec<RunEventDto>), (status = 404, body = Problem)))]
pub async fn events_page(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Query(q): Query<EventsQuery>,
) -> ApiResult<Json<Vec<RunEventDto>>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    runs::get(&mut tx, id).await?;
    let rows = events::list_after(&mut tx, id, q.after.unwrap_or(0), q.limit.unwrap_or(200)).await?;
    Ok(Json(rows.into_iter().map(Into::into).collect()))
}

/// Fallback poll interval when no notification arrives (covers missed NOTIFYs and reconnects).
const POLL: Duration = Duration::from_secs(15);

fn is_terminal(e: &RunEvent) -> bool {
    e.kind == "run.status"
        && matches!(
            e.payload.get("status").and_then(|s| s.as_str()),
            Some("succeeded" | "failed" | "cancelled")
        )
}

/// How many events are read at once.
const BATCH: usize = 500;

async fn read_after(state: &AppState, scope: Scope, id: Uuid, after: i64) -> Result<Vec<RunEvent>, Error> {
    let mut tx = state.db.scoped(scope).await?;
    events::list_after(&mut tx, id, after, BATCH as i64).await
}

async fn read_written(state: &AppState, scope: Scope, id: Uuid) -> Result<String, Error> {
    let mut tx = state.db.scoped(scope).await?;
    events::written(&mut tx, id).await
}

/// Where what happened before a reader came begins, and where it ends.
fn past_event(read: bool) -> Option<Event> {
    Event::default()
        .event("past")
        .json_data(serde_json::json!({ "read": read }))
        .ok()
}

/// As PostgreSQL counts them.
fn characters(text: &str) -> i64 {
    i64::try_from(text.chars().count()).unwrap_or(i64::MAX)
}

/// Server-Sent Events: persisted events (`id` = seq, resumable with `Last-Event-ID` or `?after=`)
/// interleaved with `message.delta` events, the answer being written: a piece of it (`text`) to add,
/// or all of it so far when `whole` is true, for a reader who comes in the middle of it. A `run.aloud` event of
/// kind `said` takes what was written out of the answer: it was said before some actions. `thought.delta` events
/// are pieces of what the model thinks, which `run.aloud` of kind `thought` then says whole. `past` says that what
/// happened before follows (`read` is false), then that all of it was given (`read` is true): what comes next happens
/// now. The stream ends after the terminal status.
#[utoipa::path(get, operation_id = "streamRunEvents", path = "/api/v1/runs/{id}/events/stream", tag = "runs", params(("id" = Uuid, Path), EventsQuery),
    responses((status = 200, description = "text/event-stream of run events", content_type = "text/event-stream"),
              (status = 404, body = Problem)))]
pub async fn stream(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Query(q): Query<EventsQuery>,
    headers: HeaderMap,
) -> ApiResult<impl IntoResponse> {
    let scope = ctx.scope();
    // Authorize first (RLS): unknown and foreign runs are both 404.
    {
        let mut tx = state.db.scoped(scope).await?;
        runs::get(&mut tx, id).await?;
    }
    let mut cursor = headers
        .get("last-event-id")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<i64>().ok())
        .or(q.after)
        .unwrap_or(0)
        .max(0);
    // Subscribe before the first read so nothing committed in between is missed.
    let mut rx = state.hub.subscribe();

    let stream = async_stream::stream! {
        // How many characters of the answer being written this reader has; none until it was given what
        // was written before it came.
        let mut has: Option<i64> = None;
        // The last event that took what was written out of the answer: a piece from before it is no part of it.
        let mut emptied = 0;
        let mut past = true;
        if let Some(ev) = past_event(false) {
            yield Ok::<Event, Infallible>(ev);
        }
        'outer: loop {
            match read_after(&state, scope, id, cursor).await {
                Ok(batch) => {
                    let more = batch.len() == BATCH;
                    for e in batch {
                        cursor = e.seq;
                        let done = is_terminal(&e);
                        if e.kind == "message.created" && e.payload["role"] == "agent" {
                            has = Some(0);
                        }
                        if e.kind == "run.aloud" && e.payload["kind"] == "said" {
                            (has, emptied) = (None, e.seq);
                        }
                        let kind = e.kind.clone();
                        let dto = RunEventDto::from(e);
                        if let Ok(ev) = Event::default().id(cursor.to_string()).event(kind).json_data(&dto) {
                            yield Ok::<Event, Infallible>(ev);
                        }
                        if done {
                            break 'outer;
                        }
                    }
                    // The rest is there already: nobody will say that it comes.
                    if more {
                        continue;
                    }
                }
                Err(e) => {
                    tracing::warn!(error = %e.message, run_id = %id, "run event read failed; ending stream");
                    break 'outer;
                }
            }
            if has.is_none() {
                match read_written(&state, scope, id).await {
                    Ok(text) => {
                        has = Some(characters(&text));
                        if !text.is_empty()
                            && let Ok(ev) = Event::default()
                                .event(DELTA_EVENT)
                                .json_data(serde_json::json!({ "text": text, "whole": true }))
                        {
                            yield Ok::<Event, Infallible>(ev);
                        }
                    }
                    Err(e) => tracing::warn!(error = %e.message, run_id = %id, "answer being written not read"),
                }
            }
            if std::mem::take(&mut past)
                && let Some(ev) = past_event(true)
            {
                yield Ok::<Event, Infallible>(ev);
            }
            // Wait for something relevant to this run (or the poll interval).
            let deadline = tokio::time::Instant::now() + POLL;
            loop {
                match tokio::time::timeout_at(deadline, rx.recv()).await {
                    Ok(Ok(HubMessage::Delta { run_id, data })) if run_id == id => {
                        if let Some(thought) = data["thought"].as_str() {
                            if let Ok(ev) = Event::default()
                                .event(THOUGHT_EVENT)
                                .json_data(serde_json::json!({ "text": thought }))
                            {
                                yield Ok::<Event, Infallible>(ev);
                            }
                            continue;
                        }
                        if data["after"].as_i64().is_some_and(|after| after < emptied) {
                            continue;
                        }
                        let at = data["at"].as_i64().unwrap_or_default();
                        let upto = at + characters(data["text"].as_str().unwrap_or_default());
                        match has {
                            // Already in what it was given.
                            Some(n) if upto <= n => {}
                            Some(n) if at == n => {
                                has = Some(upto);
                                if let Ok(ev) = Event::default().event(DELTA_EVENT).json_data(&data) {
                                    yield Ok::<Event, Infallible>(ev);
                                }
                            }
                            // A piece is missing: all of it again.
                            _ => {
                                has = None;
                                break;
                            }
                        }
                    }
                    Ok(Ok(HubMessage::Event { run_id, seq })) if run_id == id && seq > cursor => break,
                    Ok(Ok(HubMessage::Resync)) | Ok(Err(RecvError::Lagged(_))) => {
                        has = None;
                        break;
                    }
                    Ok(Ok(_)) => {}
                    Ok(Err(RecvError::Closed)) => break 'outer,
                    Err(_) => break, // poll
                }
            }
        }
    };
    // `no-transform` stops compressing proxies (including the Next.js dev/standalone server) from
    // buffering the stream; `X-Accel-Buffering` does the same for nginx.
    Ok((
        [
            (header::CACHE_CONTROL, "no-store, no-transform"),
            (HeaderName::from_static("x-accel-buffering"), "no"),
        ],
        Sse::new(stream).keep_alive(KeepAlive::new().interval(Duration::from_secs(15))),
    ))
}

#[derive(Deserialize, IntoParams)]
pub struct RecentQuery {
    /// Only requests whose words contain this.
    pub q: Option<String>,
    /// 1–100, default 20.
    pub limit: Option<i64>,
}

/// A request the person made, for the composer's history.
#[derive(Serialize, ToSchema)]
#[schema(as = RecentRequest)]
pub struct RecentDto {
    pub run_id: Uuid,
    pub conversation_id: Uuid,
    /// What the person asked (at most 300 characters).
    pub question: String,
    pub status: String,
    /// The topic it was filed under.
    pub context_id: Option<Uuid>,
    pub context_title: Option<String>,
    #[schema(format = DateTime)]
    pub created_at: String,
}

#[utoipa::path(get, operation_id = "listRecentRequests", path = "/api/v1/runs/recent", tag = "runs", params(RecentQuery),
    responses((status = 200, body = Vec<RecentDto>)))]
pub async fn recent(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Query(q): Query<RecentQuery>,
) -> ApiResult<Json<Vec<RecentDto>>> {
    if q.q.as_deref().is_some_and(|q| q.chars().count() > 200) {
        return Err(Error::field("q", "too_long").into());
    }
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let rows = runs::recent(&mut tx, q.q.as_deref(), q.limit.unwrap_or(20)).await?;
    Ok(Json(
        rows.into_iter()
            .map(|r| RecentDto {
                run_id: r.run_id,
                conversation_id: r.conversation_id,
                question: r.question,
                status: r.status,
                context_id: r.context_id,
                context_title: r.context_title,
                created_at: rfc3339(r.created_at),
            })
            .collect(),
    ))
}

/// The conversation goes on from this version of a message that was asked in several wordings (ADR-0199). `404` when it
/// has only one.
#[utoipa::path(post, operation_id = "chooseRunVersion", path = "/api/v1/runs/{id}/version", tag = "runs", params(("id" = Uuid, Path)),
    responses((status = 204), (status = 404, body = Problem)))]
pub async fn choose_version(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    versions::choose(&mut tx, id).await?;
    tx.commit().await.map_err(bragnan_db::db_err)?;
    Ok(StatusCode::NO_CONTENT)
}

/// Models to ask the same message to, at most three at once.
#[derive(Deserialize, ToSchema)]
pub struct CompareRequest {
    pub models: Vec<ChosenModelRequest>,
    /// The space the person works in, whose setting says which models may be chosen.
    pub workspace_id: Option<Uuid>,
}

/// One answer to a message, among those of several models.
#[derive(Serialize, ToSchema)]
pub struct ComparedAnswer {
    pub run_id: Uuid,
    /// The model that answered, or that was asked.
    pub model: Option<String>,
    /// Where it was asked; none when the profile of the person chose.
    pub provider_kind: Option<String>,
    pub provider_label: Option<String>,
    pub status: String,
    pub tokens_in: i64,
    pub tokens_out: i64,
    /// In millionths of the instance currency unit.
    pub spent_micros: i64,
    pub worked_ms: i64,
    /// Asked only to be compared, and not kept so far: the conversation does not go on from it.
    pub waits: bool,
}

/// The answers of several models to the message of this request, in the same words, the first one first (ADR-0200).
/// `POST /runs/{id}/version` keeps one.
#[utoipa::path(get, operation_id = "listComparedAnswers", path = "/api/v1/runs/{id}/compare", tag = "runs", params(("id" = Uuid, Path)),
    responses((status = 200, body = [ComparedAnswer]), (status = 404, body = Problem)))]
pub async fn compared(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Vec<ComparedAnswer>>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let answers = compare::answers(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Json(
        answers
            .into_iter()
            .map(|a| ComparedAnswer {
                run_id: a.run_id,
                model: a.model,
                provider_kind: a.provider_kind,
                provider_label: a.provider_label,
                status: a.status,
                tokens_in: a.tokens_in,
                tokens_out: a.tokens_out,
                spent_micros: a.spent_micros,
                worked_ms: a.worked_ms,
                waits: a.waits,
            })
            .collect(),
    ))
}

/// Asks the message of this request to other models (ADR-0200). Their answers only read and search. `409` while the
/// request is not over, or while others answer already.
#[utoipa::path(post, operation_id = "compareModels", path = "/api/v1/runs/{id}/compare", tag = "runs", params(("id" = Uuid, Path)),
    request_body = CompareRequest,
    responses((status = 201, body = [RunDto]), (status = 404, body = Problem), (status = 409, body = Problem), (status = 422, body = Problem)))]
pub async fn compare_models(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<CompareRequest>,
) -> ApiResult<(StatusCode, Json<Vec<RunDto>>)> {
    if !state.cfg.features.has(compare::FEATURE) {
        return Err(Error::field("models", "feature_off").into());
    }
    let models = req.models.into_iter().map(|m| (m.provider_id, m.model)).collect();
    let started = compare::ask(&state.db, ctx.scope(), id, models, req.workspace_id).await?;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    advice::taken(&mut tx, id, "compare").await?;
    tx.commit().await.map_err(db_err)?;
    Ok((
        StatusCode::CREATED,
        Json(started.into_iter().map(Into::into).collect()),
    ))
}

/// Where to move an exchange: one of the person's topics, or a new one.
#[derive(Deserialize, ToSchema)]
pub struct RefileRequest {
    pub context_id: Option<Uuid>,
    /// The title of a new topic (instead of `context_id`).
    pub title: Option<String>,
}

#[derive(Serialize, ToSchema)]
#[schema(as = RunTopic)]
pub struct RefiledDto {
    pub context_id: Uuid,
    pub title: String,
    /// A new topic was created for it.
    pub created: bool,
}

#[utoipa::path(post, operation_id = "moveRunToTopic", path = "/api/v1/runs/{id}/topic", tag = "runs", params(("id" = Uuid, Path)),
    request_body = RefileRequest,
    responses((status = 200, body = RefiledDto), (status = 404, body = Problem), (status = 409, body = Problem), (status = 422, body = Problem)))]
pub async fn refile(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Json(req): Json<RefileRequest>,
) -> ApiResult<Json<RefiledDto>> {
    use bragnan_agent::memory::{self as agent_memory, Refile};
    let to = match (req.context_id, req.title) {
        (Some(c), None) => Refile::Existing(c),
        (None, Some(t)) => Refile::New(t),
        _ => return Err(Error::field("context_id", "invalid").into()),
    };
    let scope = ctx.scope();
    let mut tx = state.db.scoped(scope).await?;
    let r = agent_memory::refile(&mut tx, scope, id, to).await?;
    agent_memory::request_embedding(&mut tx, scope).await?;
    tx.commit().await.map_err(bragnan_db::db_err)?;
    Ok(Json(RefiledDto {
        context_id: r.context_id,
        title: r.title,
        created: r.created,
    }))
}

#[derive(Deserialize, IntoParams)]
pub struct LimitQuery {
    pub limit: Option<i64>,
}

#[utoipa::path(get, operation_id = "listConversations", path = "/api/v1/conversations", tag = "runs", params(LimitQuery),
    responses((status = 200, body = Vec<ConversationDto>)))]
pub async fn conversations(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Query(q): Query<LimitQuery>,
) -> ApiResult<Json<Vec<ConversationDto>>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let rows = runs::conversations(&mut tx, q.limit.unwrap_or(50)).await?;
    Ok(Json(rows.into_iter().map(Into::into).collect()))
}

/// Private conversations (ADR-0118) that are still there.
#[derive(Serialize, ToSchema)]
pub struct PrivateRequests {
    /// How long they stay after their last message.
    pub hours: u32,
    /// Whether they may have a card among the others: administrators can hide them.
    pub listed: bool,
    pub conversations: Vec<PrivateConversation>,
}

#[derive(Serialize, ToSchema)]
pub struct PrivateConversation {
    pub conversation_id: Uuid,
    /// `with_memory` or `blank`.
    pub private: String,
    /// Its last request, to open it again.
    pub run_id: Option<Uuid>,
    #[schema(format = DateTime)]
    pub last_at: String,
    /// When it is deleted, unless something is written in it before.
    #[schema(format = DateTime)]
    pub deleted_at: String,
}

#[utoipa::path(get, operation_id = "listPrivateRequests", path = "/api/v1/private-requests", tag = "runs",
    responses((status = 200, body = PrivateRequests)))]
pub async fn private_requests(
    State(state): State<AppState>,
    Authed(ctx): Authed,
) -> ApiResult<Json<PrivateRequests>> {
    let hours = state.cfg.private_hours;
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let kept = private::kept(&mut tx).await?;
    Ok(Json(PrivateRequests {
        hours,
        listed: state.cfg.private_listed,
        conversations: kept
            .into_iter()
            .map(|k| PrivateConversation {
                conversation_id: k.conversation_id,
                private: k.private,
                run_id: k.run_id,
                last_at: rfc3339(k.last_at),
                deleted_at: rfc3339(k.last_at + time::Duration::hours(i64::from(hours))),
            })
            .collect(),
    }))
}

#[utoipa::path(delete, operation_id = "deletePrivateRequests", path = "/api/v1/private-requests", tag = "runs",
    responses((status = 204)))]
pub async fn delete_private_requests(
    State(state): State<AppState>,
    Authed(ctx): Authed,
) -> ApiResult<StatusCode> {
    private::forget(&state.db, ctx.scope(), None).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Deletes one now. What still works in it is stopped first, and it goes right after.
#[utoipa::path(delete, operation_id = "deletePrivateRequest", path = "/api/v1/private-requests/{conversation_id}", tag = "runs",
    params(("conversation_id" = Uuid, Path)), responses((status = 204), (status = 404, body = Problem)))]
pub async fn delete_private_request(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    private::forget(&state.db, ctx.scope(), Some(id)).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(get, operation_id = "listConversationMessages", path = "/api/v1/conversations/{id}/messages", tag = "runs", params(("id" = Uuid, Path), LimitQuery),
    responses((status = 200, body = Vec<MessageDto>)))]
pub async fn messages(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Query(q): Query<LimitQuery>,
) -> ApiResult<Json<Vec<MessageDto>>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let rows = runs::messages(&mut tx, id, q.limit.unwrap_or(100)).await?;
    Ok(Json(rows.into_iter().map(Into::into).collect()))
}

#[derive(Deserialize, IntoParams)]
pub struct AnswerPictureQuery {
    /// The address of the picture, exactly as the answer has it.
    pub url: String,
}

/// By what the server goes out to read what an answer shows of a page.
fn way(state: &AppState) -> answer_pictures::Way<'_> {
    answer_pictures::Way {
        envelope: &state.envelope,
        tunnels: state.tunnels.as_ref(),
    }
}

#[derive(Deserialize, IntoParams)]
pub struct LinkPreviewQuery {
    /// The address of the link, as the answer has it.
    pub url: String,
}

/// What a link leads to. Everything in it was written by the site, or by the search that found it.
#[derive(Serialize, ToSchema)]
pub struct LinkPreviewDto {
    /// Missing: only its site is known, and the address of the page was not asked for.
    pub title: Option<String>,
    pub about: Option<String>,
    /// The name the site gives itself, or its host.
    pub site: String,
    /// Addresses to give to `getAnswerPicture`.
    pub picture: Option<String>,
    pub icon: Option<String>,
}

impl From<link_previews::Preview> for LinkPreviewDto {
    fn from(p: link_previews::Preview) -> Self {
        Self {
            title: p.title,
            about: p.about,
            site: p.site,
            picture: p.picture,
            icon: p.icon,
        }
    }
}

/// What a link in the answer of a request leads to. The server reads the page once and keeps what it says of itself: the
/// caller's device never calls the site. The page is read only when a search, a page or the person gave its address in
/// the same conversation; for any other, only the home page of its site is.
#[utoipa::path(get, operation_id = "getLinkPreview", path = "/api/v1/runs/{id}/link", tag = "runs",
    params(("id" = Uuid, Path), LinkPreviewQuery),
    responses((status = 200, body = LinkPreviewDto), (status = 404, description = "Nothing to show, or previews are off", body = Problem)))]
pub async fn link_preview(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Query(q): Query<LinkPreviewQuery>,
) -> ApiResult<Json<LinkPreviewDto>> {
    if !state.cfg.features.has(link_previews::FEATURE) {
        return Err(Error::not_found().into());
    }
    let preview = link_previews::get(&state.db, ctx.scope(), &way(&state), id, &q.url).await?;
    Ok(Json(preview.into()))
}

/// A page that a request found or opened.
#[derive(Serialize, ToSchema)]
pub struct SourceDto {
    pub url: String,
    pub title: Option<String>,
    /// The few words the search gave of it.
    pub about: Option<String>,
    /// It was opened, not only found by a search.
    pub read: bool,
}

/// Where a request looked: the pages it opened, then the other results of its searches, those of its helpers included.
#[utoipa::path(get, operation_id = "listRunSources", path = "/api/v1/runs/{id}/sources", tag = "runs", params(("id" = Uuid, Path)),
    responses((status = 200, body = Vec<SourceDto>), (status = 404, body = Problem)))]
pub async fn run_sources(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Vec<SourceDto>>> {
    let mut tx = state.db.scoped(ctx.scope()).await?;
    let found = sources::of_run(&mut tx, id).await?;
    tx.commit().await.map_err(bragnan_db::db_err)?;
    Ok(Json(
        found
            .into_iter()
            .map(|s| SourceDto {
                url: s.url,
                title: s.title,
                about: s.about,
                read: s.read,
            })
            .collect(),
    ))
}

/// A picture of a web page shown in the answer of a request: the server fetches it once and keeps it,
/// the caller's device never calls the site. Only an address a page or a search gave in the same
/// conversation is fetched; any other is not found.
#[utoipa::path(get, operation_id = "getAnswerPicture", path = "/api/v1/runs/{id}/picture", tag = "runs",
    params(("id" = Uuid, Path), AnswerPictureQuery),
    responses((status = 200, content_type = "image/jpeg", body = Vec<u8>), (status = 404, body = Problem)))]
pub async fn answer_picture(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Path(id): Path<Uuid>,
    Query(q): Query<AnswerPictureQuery>,
) -> ApiResult<Response> {
    let p = answer_pictures::get(&state.db, ctx.scope(), &way(&state), id, &q.url).await?;
    // Like the whole API, never kept by the browser: nothing of a private request outlives it there.
    Ok(super::avatars::serve(StoredPicture {
        content_type: p.content_type.to_owned(),
        bytes: p.bytes,
    })?)
}
