//! Run lifecycle. API-side: `start` (user message → queued run + job, one transaction) and `cancel`.
//! Worker-side: `begin`, `finish` and `cancel_requested`, always inside the run owner's scope (RLS).

use std::collections::HashMap;

use bragnan_core::access::Capability;
use bragnan_core::blocks::{Blocked, Kind};
use bragnan_core::config::{RequestLimits, RunLimits};
use bragnan_core::error::{Error, ErrorKind};
use bragnan_core::ids::new_id;
use bragnan_db::{Db, Scope, Tx, db_err, sqlx};
use bragnan_providers::Thinking;
use bragnan_queue::{NewJob, Queue};
use serde::Serialize;
use serde_json::json;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::events;
use crate::group_space::InSpace;
use crate::long_past::Said;
use crate::model_choice::{self, ChosenBy, Refusal};
use crate::private::Private;
use crate::protocol::{EventType, RunStatus};
use crate::{RUN_JOB_KIND, RUN_PLACES, RUN_PLACES_PER_PERSON, RUN_QUEUE};
use crate::{threads, versions};

pub const MAX_INPUT_CHARS: usize = 32_000;
/// Queued + running runs a user may have at once, unless their role says otherwise.
pub const MAX_ACTIVE_RUNS: i64 = 5;

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct Run {
    pub id: Uuid,
    pub workspace_id: Uuid,
    pub agent_id: Uuid,
    pub conversation_id: Uuid,
    pub input_message_id: Option<Uuid>,
    pub status: String,
    pub cancel_requested: bool,
    pub model: Option<String>,
    pub tokens_in: i64,
    pub tokens_out: i64,
    pub cost_micros: i64,
    pub error_code: Option<String>,
    pub error_message: Option<String>,
    pub last_seq: i64,
    pub parent_run_id: Option<Uuid>,
    pub depth: i16,
    pub pause_requested: bool,
    /// The agent's current plan (`update_plan` tool), shown in Activity.
    pub plan: Option<serde_json::Value>,
    /// Why the loop stopped early (loop detected, step limit, budget...), when it did.
    pub stop_reason: Option<String>,
    /// The context (topic) the run works in.
    pub context_id: Option<Uuid>,
    /// The model the person chose for it (ADR-0076), and its provider.
    pub chosen_provider_id: Option<Uuid>,
    pub chosen_model: Option<String>,
    /// `message` (for this message only) or `kept` (the person's choice for every message).
    pub model_chosen_by: Option<String>,
    /// The space whose setting allowed the choice.
    pub choice_workspace_id: Option<Uuid>,
    /// Why it moved to the performance models: `writes_code` or `code_helper`.
    pub performance_reason: Option<String>,
    /// `user`, `automation`, `channel`, `request` (handed over by another one), `system` (helpers), `mcp`,
    /// `import`, `learning` or `task`.
    pub trigger: String,
    /// The most the request may cost, its helpers included, as the person set it (ADR-0098).
    pub budget_micros: Option<i64>,
    /// What it cost so far, its helpers included.
    pub spent_micros: i64,
    /// How long it may work, in minutes, as the person set it.
    pub time_limit_min: Option<i32>,
    /// Who turned deep research on (`person` or `agent`); `never`: the person turned it off.
    pub research: Option<String>,
    /// Why the assistant turned it on.
    pub research_reason: Option<String>,
    /// How much the person asked it to think: `quick` or `deep` (ADR-0170).
    pub thinking: Option<String>,
    /// The model that could not follow it.
    pub thinking_unheard: Option<String>,
    /// How many times it was given the limits of the instance again.
    pub rounds: i16,
    /// How many of those it went on by itself, as its person lets it (ADR-0223).
    pub went_on: i16,
    /// Time spent working, in milliseconds: neither paused nor waiting.
    pub worked_ms: i64,
    /// The person asked for what it has: it only writes its conclusion.
    pub conclude: bool,
    /// The step of the main agent a helper works for.
    pub parent_step_id: Option<Uuid>,
    /// How its conversation is private (`with_memory`, `blank`), if it is.
    pub private: Option<String>,
    /// The shared space its conversation is about, in a group of a chat app (ADR-0221).
    pub space_id: Option<Uuid>,
    /// The conversation of that space it is part of, read by all its members (ADR-0271).
    pub thread_id: Option<Uuid>,
    /// The shared space that was open when it was asked (ADR-0257).
    pub asked_in: Option<Uuid>,
    /// The version of the conversation it was asked in (ADR-0199); none for the first one.
    pub branch_id: Option<Uuid>,
    /// Its answer is compared with those of other models to the same message (ADR-0200).
    pub compared: bool,
    /// The two languages of what is interpreted, as `fr-en` (ADR-0201).
    pub interprets: Option<String>,
    /// `find`: it looks for past requests of the person (ADR-0119). `introduction`: the first conversation.
    /// `moving`: it takes care of their old server (ADR-0181).
    pub purpose: Option<String>,
    /// The person's other requests give way to it (ADR-0172).
    pub urgent: bool,
    /// It checks its answer before it gives it (ADR-0237).
    pub self_check: bool,
    /// The person wants a quick answer (ADR-0286).
    pub fast: bool,
    /// The person gave a goal with it (ADR-0193): it is its first turn.
    pub goal: bool,
    /// The person accepts beforehand what is done in its conversation (ADR-0283).
    pub accept_all: bool,
    /// What it proposed the person (ADR-0230): `think`, `compare`, `research`, or `urgent` for the request itself.
    pub advice: Option<String>,
    /// The urgent request it lets go first; it goes on by itself after it.
    pub gives_way_to: Option<Uuid>,
    /// What that one was asked, shortened.
    pub gives_way_to_request: Option<String>,
    /// The request that handed this one over (ADR-0173), and its title.
    pub handed_by: Option<Uuid>,
    pub handed_by_request: Option<String>,
    /// The request whose result it waits for, paused, and its title.
    pub waits_for: Option<Uuid>,
    pub waits_for_request: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339::option")]
    pub started_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub finished_at: Option<OffsetDateTime>,
}

impl Run {
    pub fn status(&self) -> RunStatus {
        RunStatus::parse(&self.status).unwrap_or(RunStatus::Failed)
    }

    /// How much the person asked it to think.
    pub fn thinking(&self) -> Option<Thinking> {
        self.thinking.as_deref().and_then(Thinking::parse)
    }

    /// Deep research is on.
    pub fn researching(&self) -> bool {
        matches!(self.research.as_deref(), Some("person" | "agent"))
    }

    /// It waits for the person because it reached one of its limits.
    pub fn at_a_limit(&self) -> bool {
        self.status() == RunStatus::Paused && self.stop_reason.as_deref().is_some_and(is_limit)
    }
}

/// Quick answers (ADR-0286), as the switches of the instance name them.
pub const FAST_FEATURE: &str = "fast";

/// Why a request that reached a limit stopped: its steps, its actions, its tokens, its time, the
/// budget the person gave it, or that budget while nobody knows what the model costs.
pub const LIMIT_REASONS: [&str; 6] = [
    "max_steps",
    "max_tool_calls",
    "budget_exceeded",
    "time_limit",
    "request_budget",
    "cost_unknown",
];

pub fn is_limit(reason: &str) -> bool {
    LIMIT_REASONS.contains(&reason)
}

/// The most a person can give one request: a million units of the instance currency, and a week.
pub const MAX_BUDGET_MICROS: i64 = bragnan_identity::preferences::MOST_BUDGET_MICROS;
pub const MAX_MINUTES: i32 = bragnan_identity::preferences::MOST_MINUTES;

const RUN_COLUMNS: &str = "id, workspace_id, agent_id, conversation_id, input_message_id, status::text AS status, cancel_requested, model,
     tokens_in, tokens_out, cost_micros, error_code, error_message, last_seq, parent_run_id, depth, pause_requested,
     plan, stop_reason, context_id, chosen_provider_id, chosen_model, model_chosen_by, choice_workspace_id,
     performance_reason, trigger, budget_micros,
     (SELECT coalesce(sum(x.cost_micros), 0)::bigint FROM runs x WHERE x.id = runs.id OR x.parent_run_id = runs.id)
         AS spent_micros,
     time_limit_min, research, research_reason, thinking, thinking_unheard, rounds, went_on, worked_ms, conclude, parent_step_id,
     (SELECT v.private FROM conversations v WHERE v.id = runs.conversation_id) AS private,
     (SELECT v.space_id FROM conversations v WHERE v.id = runs.conversation_id) AS space_id,
     (SELECT v.thread_id FROM conversations v WHERE v.id = runs.conversation_id) AS thread_id, asked_in,
     coalesce((SELECT v.accept_all FROM conversations v WHERE v.id = runs.conversation_id), false) AS accept_all,
     purpose, branch_id, compared, interprets, urgent, self_check, fast,
     EXISTS (SELECT 1 FROM goal_turns t WHERE t.run_id = runs.id AND t.turn = 1) AS goal, advice, gives_way_to,
     (SELECT left(m.content, 120) FROM runs u JOIN messages m ON m.id = u.input_message_id
      WHERE u.id = runs.gives_way_to AND NOT m.ephemeral) AS gives_way_to_request,
     handed_by,
     (SELECT coalesce(c.title, v.title) FROM runs u JOIN conversations v ON v.id = u.conversation_id
        LEFT JOIN contexts c ON c.id = u.context_id
      WHERE u.id = runs.handed_by AND v.private IS NULL) AS handed_by_request,
     waits_for,
     (SELECT coalesce(c.title, v.title) FROM runs u JOIN conversations v ON v.id = u.conversation_id
        LEFT JOIN contexts c ON c.id = u.context_id
      WHERE u.id = runs.waits_for AND v.private IS NULL) AS waits_for_request,
     created_at, started_at, finished_at";

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct Message {
    pub id: Uuid,
    pub conversation_id: Uuid,
    pub role: String,
    pub content: String,
    pub run_id: Option<Uuid>,
    /// The context (topic) it was routed to.
    pub context_id: Option<Uuid>,
    /// Written in private mode: not remembered, deleted after a day.
    pub ephemeral: bool,
    /// Attached files, in the order they were sent: one that was deleted keeps its place, which is its number.
    pub attachments: Vec<Uuid>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

const MESSAGE_COLUMNS: &str =
    "id, conversation_id, role::text AS role, content, run_id, context_id, ephemeral,
    ARRAY(SELECT x.file_id FROM (
              SELECT a.file_id, a.position FROM message_attachments a WHERE a.message_id = messages.id
              UNION
              SELECT g.file_id, g.position FROM runs r JOIN run_files_gone g ON g.run_id = r.id
              WHERE r.input_message_id = messages.id AND g.position IS NOT NULL) x
          ORDER BY x.position) AS attachments,
    created_at";

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct Conversation {
    pub id: Uuid,
    pub title: Option<String>,
    /// The agent it was imported from (`openclaw`, `hermes`, `claude_code`, `chatgpt`): read only
    /// (ADR-0055).
    pub imported_from: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    pub updated_at: OffsetDateTime,
}

impl StartRun {
    /// Whether the person sends it themselves, and not something that works for them.
    fn is_theirs(&self) -> bool {
        self.automation.is_none()
            && self.task.is_none()
            && !matches!(self.goal, Some(crate::goals::Towards::Turn(_)))
    }
}

#[derive(Debug, Clone, Default)]
pub struct StartRun {
    pub text: String,
    /// Continue this conversation. When absent, the request stands alone: the router finds what it
    /// is about.
    pub conversation_id: Option<Uuid>,
    /// The composer's "new topic": a topic of its own, unless there is one about the very same thing.
    pub new_topic: bool,
    /// Work in this context (the user picked a topic); otherwise the router decides.
    pub context_id: Option<Uuid>,
    /// The topic of the request on screen: it stays there unless it is about something else.
    pub near_context_id: Option<Uuid>,
    /// Started by an automation: (automation, automation run). At most one agent run per
    /// automation run: a second start returns `Conflict`.
    pub automation: Option<(Uuid, Uuid)>,
    /// A task left to the assistant, which it does by itself (ADR-0163).
    pub task: Option<Uuid>,
    /// A goal the assistant keeps at (ADR-0193): a turn of one, or one that the person gives with this message.
    pub goal: Option<crate::goals::Towards>,
    /// Files (from Files) attached to the message, in order. At most [`MAX_ATTACHMENTS`].
    pub attachments: Vec<Uuid>,
    /// The screen it was written on can show a guide (`show_in_app`).
    pub shows_guides: bool,
    /// The model the person chose for this message only: (provider, model) (ADR-0076).
    pub model: Option<(Uuid, String)>,
    /// The space the person is working in (the one open in the app), whose instructions are followed (ADR-0257) and whose
    /// setting says whether a model may be chosen. Without it: the run's own space.
    pub workspace_id: Option<Uuid>,
    /// A deep research, asked by the person (ADR-0098).
    pub research: bool,
    /// How much it thinks before it answers; `None`: as the model usually does (ADR-0170).
    pub thinking: Option<Thinking>,
    /// It cannot wait: the person's other requests give way to it (ADR-0172).
    pub urgent: bool,
    /// It checks its answer against what was asked, and corrects it, before it gives it (ADR-0237).
    pub self_check: bool,
    /// The person wants a quick answer (ADR-0286): no deep research, no helper, no check, and an answer with what it has after
    /// a few minutes. A deep research or a goal asked with it goes first.
    pub fast: bool,
    /// What is done in its conversation is accepted beforehand, or not any more; `None`: as the conversation says
    /// already (ADR-0283).
    pub accept_all: Option<bool>,
    /// The most it may cost, in millionths of the instance currency unit.
    pub budget_micros: Option<i64>,
    /// How long it may work, in minutes.
    pub time_limit_min: Option<i32>,
    /// A private request (ADR-0118). What follows in its conversation is private too.
    pub private: Option<Private>,
    /// Written in a group tied to a shared space (ADR-0221): private without memory, with the files and tasks of that
    /// space. What follows in its conversation is about it too.
    pub space: Option<InSpace>,
    /// Written in a conversation of a shared space (ADR-0271): every member reads it, and it has what the space shares only.
    pub thread: Option<threads::Written>,
    /// An earlier message asked again in other words: it opens another version of the conversation (ADR-0199).
    pub edits: Option<Uuid>,
    /// With `edits`: this request is whole. No file, deep research, thinking, budget or time of that message is added.
    pub as_sent: bool,
    /// Of `edits`, the same words asked to another model, to compare its answer: it only reads (ADR-0200).
    pub compared: bool,
    /// What one of two people said, to be said in the language of the other (ADR-0201).
    pub interprets: Option<crate::interpreting::Languages>,
    /// It only looks for something, with the tools of [`crate::requests::Finding`] (ADR-0119, ADR-0238).
    pub finding: Option<crate::requests::Finding>,
    /// It only says which arrangements of the home screen suit what is described, for this screen (ADR-0156).
    pub arranging: Option<crate::arranging::Screen>,
    /// It only translates or sums up its text, the notes of a version ([`crate::release_notes`]).
    pub notes: Option<crate::release_notes::Wanted>,
    /// The first conversation: the person lets the assistant get to know them (`crate::introduction`). What
    /// follows in its conversation is part of it.
    pub introduction: bool,
    /// Another request of the person hands it this work (ADR-0173): the words are the assistant's.
    pub handed: Option<crate::together::Handed>,
    /// It takes care of this server, whose key was checked (`crate::moving`), in a conversation of its own. What
    /// follows there does too, until the key is deleted.
    pub moving: Option<Uuid>,
    /// It looks at this import before it starts, or finishes its work once it is done (`crate::moving`).
    pub import: Option<Uuid>,
    /// Asked from the screen of this automation (`crate::about_automation`), in a conversation of its own: what follows
    /// there is about it too.
    pub about_automation: Option<Uuid>,
}

/// Checks the budget and the time a person gives a request.
fn check_limits(budget_micros: Option<i64>, minutes: Option<i32>) -> Result<(), Error> {
    if budget_micros.is_some_and(|b| !(1..=MAX_BUDGET_MICROS).contains(&b)) {
        return Err(Error::field("budget_micros", "out_of_range"));
    }
    if minutes.is_some_and(|m| !(1..=MAX_MINUTES).contains(&m)) {
        return Err(Error::field("time_limit_min", "out_of_range"));
    }
    Ok(())
}

/// Files one message can carry.
pub const MAX_ATTACHMENTS: usize = 10;

/// Payload of the `agent.run` job.
#[derive(Debug, Clone, Serialize, serde::Deserialize)]
pub struct RunJob {
    pub run_id: Uuid,
    pub tenant_id: Uuid,
    pub user_id: Uuid,
}

fn title_from(text: &str) -> String {
    let line = text.lines().find(|l| !l.trim().is_empty()).unwrap_or("").trim();
    let mut t: String = line.chars().take(80).collect();
    if line.chars().count() > 80 {
        t.push('…');
    }
    t
}

/// How many requests of the person are in progress besides `but`, and how many may be. One that gives
/// way to an urgent one is not.
pub(crate) async fn in_progress(tx: &mut Tx, scope: Scope, but: Uuid) -> Result<(i64, i64), Error> {
    let at_once: Option<i16> = sqlx::query_scalar("SELECT runs_at_once FROM roles WHERE id = app_role()")
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)?;

    let (active,): (i64,) =
        // Helpers work for a request: they are not requests of their own.
        sqlx::query_as(
            "SELECT count(*) FROM runs WHERE user_id = $1 AND id <> $2 AND parent_run_id IS NULL
               AND gives_way_to IS NULL AND status IN ('queued', 'running')",
        )
            .bind(scope.user_id)
            .bind(but)
            .fetch_one(&mut **tx)
            .await
            .map_err(db_err)?;
    Ok((active, at_once.map_or(MAX_ACTIVE_RUNS, i64::from)))
}

/// Refuses `id` while the person has as many other requests in progress as they may.
async fn room_for(tx: &mut Tx, scope: Scope, id: Uuid) -> Result<(), Error> {
    let (active, limit) = in_progress(tx, scope, id).await?;
    if active >= limit {
        let mut e = Error::new(
            ErrorKind::RateLimited,
            "Too many requests are in progress. Wait for one to finish or stop it.",
        );
        e.fields = vec![bragnan_core::error::FieldError {
            field: "runs".into(),
            code: "at_once".into(),
        }];
        let count = |n: i64| u32::try_from(n).unwrap_or(u32::MAX);
        return Err(e.blocked(Blocked::new(Kind::RequestsAtOnce).at(count(active), count(limit))));
    }
    Ok(())
}

/// Records the user's message and queues a run for it. Everything commits atomically, including
/// the job, so a run is never created without being scheduled (and vice versa).
pub async fn start(db: &Db, scope: Scope, input: StartRun) -> Result<(Run, Message), Error> {
    let input = match input.edits {
        Some(edits) => versions::asked_again(db, scope, edits, input).await?,
        None => input,
    };
    let text = input.text.trim();
    if text.is_empty() && input.attachments.is_empty() {
        return Err(Error::field("text", "required"));
    }
    let mut attachments: Vec<Uuid> = Vec::new();
    for id in &input.attachments {
        if !attachments.contains(id) {
            attachments.push(*id);
        }
    }
    if attachments.len() > MAX_ATTACHMENTS {
        return Err(Error::field("attachments", "too_many"));
    }
    if text.chars().count() > MAX_INPUT_CHARS {
        return Err(Error::field("text", "too_long"));
    }
    check_limits(input.budget_micros, input.time_limit_min)?;
    let mut tx = db.scoped(scope).await?;
    bragnan_backups::not_going_back(&mut tx, scope).await?;

    let role = bragnan_db::capabilities(&mut tx).await?;
    role.require(Capability::Ask)?;
    if input.automation.is_some() || input.task.is_some() {
        role.require(Capability::Automations)?;
    }
    if input.research {
        role.require(Capability::DeepResearch)?;
    }
    let run_id = new_id();
    if input.urgent {
        crate::urgent::allowed(&mut tx).await?;
    } else {
        room_for(&mut tx, scope, run_id).await?;
    }

    let (agent_id, workspace_id): (Uuid, Uuid) =
        sqlx::query_as("SELECT id, workspace_id FROM agents WHERE owner_user_id = $1")
            .bind(scope.user_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(db_err)?
            .ok_or_else(|| Error::new(ErrorKind::Conflict, "Your agent has not been set up yet."))?;

    let chosen = match choose(&mut tx, &input, workspace_id).await? {
        Chosen::Model(c) => c,
        Chosen::KeptCleared(refusal) => {
            // Said once, here; the next message follows the settings.
            tx.commit().await.map_err(db_err)?;
            return Err(kept_cleared(refusal));
        }
    };

    let existing = match (input.conversation_id, input.new_topic) {
        _ if let Some(written) = input.thread => {
            // What everybody reads is not taken back by asking it in other words, nor compared beside it.
            if input.edits.is_some()
                || input.compared
                || input.private.is_some()
                || (input.automation.is_some() && !matches!(written, threads::Written::Automation(_)))
            {
                return Err(Error::field("thread_id", "invalid"));
            }
            // Its turns are work done for one person, in a conversation of their own.
            if input.goal.is_some() {
                return Err(Error::conflict(
                    "goal",
                    "goal_in_a_space",
                    "A goal is kept by one person, not by a space.",
                ));
            }
            let first = title_from(if text.is_empty() { "…" } else { text });
            let id = threads::conversation(&mut tx, scope, written, &first, (agent_id, workspace_id)).await?;
            Some((id, Some(Private::Blank)))
        }
        (_, true) => None,
        (Some(id), false) => {
            let (id, imported, private, space, thread): (
                Uuid,
                bool,
                Option<String>,
                Option<Uuid>,
                Option<Uuid>,
            ) = sqlx::query_as(
                "SELECT id, imported_from IS NOT NULL, private, space_id, thread_id FROM conversations
                 WHERE id = $1 AND archived_at IS NULL AND forget_at IS NULL",
            )
            .bind(id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(db_err)?
            .ok_or_else(Error::not_found)?;
            // Another assistant's words are never replayed as the person's context (ADR-0055).
            if imported {
                return Err(Error::new(
                    ErrorKind::Conflict,
                    "An imported conversation is read only: start a new one.",
                ));
            }
            // It is read by the members of a space: written there on purpose, never by going on with it from elsewhere.
            if thread.is_some() {
                return Err(Error::field("conversation_id", "in_a_space"));
            }
            let private = private.as_deref().and_then(Private::parse);
            // Private in another way than the conversation on screen: one of its own.
            let same = input.private.is_none() || input.private == private;
            // A group tied to a space since, or to another one: what was said before stays apart.
            let same_space = input.space.is_none_or(|s| space == Some(s.space));
            (same && same_space).then_some((id, private))
        }
        (None, false) => None,
    };
    let private = existing.map_or(
        input.space.map_or(input.private, |_| Some(Private::Blank)),
        |(_, p)| p,
    );
    let moving = match existing {
        _ if input.moving.is_some() || input.import.is_some() => true,
        Some((id, None)) => crate::moving::goes_on(&mut tx, id).await?,
        _ => false,
    };
    let purpose = if let Some(finding) = input.finding {
        Some(finding.purpose())
    } else if let Some(screen) = input.arranging {
        Some(screen.purpose())
    } else if let Some(wanted) = input.notes {
        Some(wanted.purpose())
    } else if moving {
        Some(crate::moving::MOVING)
    } else if private.is_some()
        || input.automation.is_some()
        || input.task.is_some()
        || input.research
        || input.handed.is_some()
    {
        // Nothing is kept of a private request, and the others have a work of their own
        None
    } else {
        let goes_on = match existing {
            Some((id, _)) if !input.introduction => crate::introduction::goes_on(&mut tx, id).await?,
            _ => input.introduction,
        };
        goes_on.then_some(crate::introduction::INTRODUCTION)
    };
    let conversation_id = match existing {
        Some((id, _)) => {
            sqlx::query("UPDATE conversations SET updated_at = now() WHERE id = $1")
                .bind(id)
                .execute(&mut *tx)
                .await
                .map_err(db_err)?;
            id
        }
        None => {
            let id = new_id();
            sqlx::query(
                "INSERT INTO conversations (id, tenant_id, workspace_id, user_id, agent_id, title, private, automation_id,
                                            space_id, place_id, accept_all)
                 VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10,
                         -- What a request hands over is still what the person asked there.
                         coalesce((SELECT v.accept_all FROM runs r JOIN conversations v ON v.id = r.conversation_id
                                    WHERE r.id = $11), false))",
            )
            .bind(id)
            .bind(scope.tenant_id)
            .bind(workspace_id)
            .bind(scope.user_id)
            .bind(agent_id)
            .bind(input.handed.as_ref().map_or_else(|| title_from(text), |h| title_from(&h.title)))
            .bind(private.map(Private::as_str))
            .bind(input.about_automation)
            .bind(input.space.map(|s| s.space))
            .bind(input.space.map(|s| s.place))
            .bind(input.handed.as_ref().map(|h| h.by))
            .execute(&mut *tx)
            .await
            .map_err(db_err)?;
            id
        }
    };

    if let Some(on) = input.accept_all.filter(|_| input.space.is_none()) {
        let changed = sqlx::query(
            "UPDATE conversations SET accept_all = $2 WHERE id = $1 AND accept_all <> $2 AND space_id IS NULL",
        )
        .bind(conversation_id)
        .bind(on)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?
        .rows_affected();
        if changed > 0 {
            crate::accept_all::note(&mut tx, scope, conversation_id, on).await?;
        }
    }
    if let Some(server) = input.moving {
        crate::imports::remote::give(&mut tx, server, conversation_id).await?;
    }
    if let Some(import) = input.import {
        crate::imports::give(&mut tx, import, conversation_id).await?;
    }

    let message_id = new_id();
    // A private request belongs to no topic.
    let (topic, near) = match private {
        Some(_) => (None, None),
        None => (input.context_id, input.near_context_id),
    };
    for (field, c) in [("context_id", topic), ("near_context_id", near)] {
        let Some(c) = c else { continue };
        let ok: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM contexts WHERE id = $1 AND user_id = $2 AND merged_into IS NULL)",
        )
        .bind(c)
        .bind(scope.user_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(db_err)?;
        if !ok {
            return Err(Error::field(field, "invalid"));
        }
    }
    // A private request, or one of a person in private mode: never remembered, and deleted.
    sqlx::query(
        "INSERT INTO messages (id, tenant_id, conversation_id, user_id, role, content, ephemeral)
         VALUES ($1, $2, $3, $4, 'user', $5, $6 OR (SELECT private_mode FROM users WHERE id = $4))",
    )
    .bind(message_id)
    .bind(scope.tenant_id)
    .bind(conversation_id)
    .bind(scope.user_id)
    .bind(text)
    .bind(private.is_some())
    .execute(&mut *tx)
    .await
    .map_err(db_err)?;
    let run = sqlx::query_as::<_, Run>(sqlx::AssertSqlSafe(format!(
        "INSERT INTO runs (id, tenant_id, workspace_id, user_id, agent_id, conversation_id, input_message_id, context_id,
                           trigger, automation_id, automation_run_id, shows_guides,
                           chosen_provider_id, chosen_model, model_chosen_by, choice_workspace_id,
                           research, budget_micros, time_limit_min, near_context_id, new_topic, purpose, compared,
                           interprets, thinking, urgent, handed_by, self_check, fast, asked_in)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, $18, $19, $20, $21, $22, $23,
                 $24, $25, $26, $27, $28, $30,
                 (SELECT w.id FROM workspaces w WHERE w.id = $29 AND w.kind <> 'personal' AND w.id = ANY (app_workspaces())))
         RETURNING {RUN_COLUMNS}"
    )))
    .bind(run_id)
    .bind(scope.tenant_id)
    .bind(workspace_id)
    .bind(scope.user_id)
    .bind(agent_id)
    .bind(conversation_id)
    .bind(message_id)
    .bind(topic)
    .bind(match (&input.handed, input.automation, &input.task, &input.goal) {
        (Some(_), ..) => crate::together::TRIGGER,
        (None, Some(_), ..) => BY_AUTOMATION,
        (None, None, Some(_), _) => crate::alone::TRIGGER,
        (None, None, None, Some(crate::goals::Towards::Turn(_))) => crate::goals::TRIGGER,
        (None, None, None, _) => "user",
    })
    .bind(input.automation.map(|a| a.0))
    .bind(input.automation.map(|a| a.1))
    .bind(input.shows_guides)
    .bind(chosen.as_ref().map(|c| c.provider_id))
    .bind(chosen.as_ref().map(|c| c.model.clone()))
    .bind(chosen.as_ref().map(|c| c.by.as_str()))
    .bind(chosen.as_ref().map(|c| c.workspace_id))
    .bind(input.research.then_some("person"))
    .bind(input.budget_micros)
    .bind(input.time_limit_min)
    .bind(near)
    .bind(input.new_topic)
    .bind(purpose)
    .bind(input.compared)
    .bind(input.interprets.map(crate::interpreting::Languages::kept))
    .bind(input.thinking.map(Thinking::as_str))
    .bind(input.urgent)
    .bind(input.handed.as_ref().map(|h| h.by))
    .bind(input.self_check)
    .bind(input.workspace_id)
    .bind(input.fast && !input.research && input.goal.is_none())
    .fetch_one(&mut *tx)
    .await
    .map_err(db_err)?;
    if let Some(h) = &input.handed {
        crate::together::handed(&mut tx, scope, run_id, h).await?;
    }
    if input.urgent {
        // Its place is the one the others leave.
        crate::urgent::others_give_way(&mut tx, scope, run_id).await?;
        room_for(&mut tx, scope, run_id).await?;
    }
    if !attachments.is_empty() {
        threads::files_of_space(&mut tx, conversation_id, &attachments).await?;
        // Only files the sender can read now, outside the trash and not quarantined.
        let usable: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM files WHERE id = ANY ($1) AND deleted_at IS NULL AND scan_status <> 'infected'",
        )
        .bind(&attachments)
        .fetch_one(&mut *tx)
        .await
        .map_err(db_err)?;
        if usable != attachments.len() as i64 {
            return Err(Error::field("attachments", "invalid"));
        }
        sqlx::query(
            "INSERT INTO message_attachments (message_id, file_id, tenant_id, position)
             SELECT $1, f, $2, (o - 1)::smallint FROM unnest($3::uuid[]) WITH ORDINALITY AS t(f, o)",
        )
        .bind(message_id)
        .bind(scope.tenant_id)
        .bind(&attachments)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    }
    match input.edits {
        Some(edits) => versions::open(&mut tx, scope, edits, run_id).await?,
        None => versions::place(&mut tx, run_id).await?,
    }
    if let Some(task) = input.task {
        crate::alone::begun(&mut tx, scope, task, run_id).await?;
    }
    match input.goal {
        Some(crate::goals::Towards::Turn(goal)) => crate::goals::begun(&mut tx, scope, goal, run_id).await?,
        Some(crate::goals::Towards::Said) => {
            crate::goals::given(&mut tx, scope, text, conversation_id, run_id).await?;
        }
        None => {}
    }
    // Their own words may start an automation (ADR-0194).
    let theirs = input.is_theirs();
    if theirs && private.is_none() {
        crate::automation_care::said(&mut tx, scope, run_id, text).await?;
    }
    let message = sqlx::query_as::<_, Message>(sqlx::AssertSqlSafe(format!(
        "UPDATE messages SET run_id = $2 WHERE id = $1 RETURNING {MESSAGE_COLUMNS}"
    )))
    .bind(message_id)
    .bind(run_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(db_err)?;
    events::append(
        &mut tx,
        scope.tenant_id,
        run_id,
        None,
        EventType::RunStatus,
        match run.handed_by {
            Some(by) => {
                json!({ "status": "queued", "handed_by": { "id": by, "request": run.handed_by_request } })
            }
            None => json!({ "status": "queued" }),
        },
    )
    .await?;
    // What the person gave the request, for the screens that follow it.
    let mut last_seq = 1;
    if run.fast || run.research.is_some() || run.budget_micros.is_some() || run.time_limit_min.is_some() {
        events::append(
            &mut tx,
            scope.tenant_id,
            run_id,
            None,
            EventType::RunLimits,
            limits_payload(&run, "person"),
        )
        .await?;
        last_seq = 2;
    }
    enqueue(&mut tx, scope, run_id, &format!("run:{run_id}")).await?;
    tx.commit().await.map_err(db_err)?;
    // It became one just now.
    let goal = matches!(input.goal, Some(crate::goals::Towards::Said));
    Ok((
        Run {
            last_seq,
            goal,
            ..run
        },
        message,
    ))
}

/// A model chosen for a run, and the space whose setting allowed it.
#[derive(Debug, Clone)]
struct ChosenModel {
    provider_id: Uuid,
    model: String,
    by: ChosenBy,
    workspace_id: Uuid,
}

enum Chosen {
    Model(Option<ChosenModel>),
    /// The kept choice can no longer be used anywhere: it was cleared.
    KeptCleared(Refusal),
}

/// The model the person chose for this run, checked (ADR-0076): the one sent with the message,
/// else their kept choice (not for automations). A choice sent now that the settings refuse is
/// refused; a kept choice refused by the space only does not apply there; a kept choice that can
/// no longer be used at all is cleared, and the message is refused saying so.
async fn choose(tx: &mut Tx, input: &StartRun, own_workspace: Uuid) -> Result<Chosen, Error> {
    let kept = if input.model.is_none() && input.is_theirs() {
        model_choice::kept(tx).await?
    } else {
        None
    };
    let Some(((provider_id, model), by)) = model_choice::pick(input.model.clone(), kept) else {
        return Ok(Chosen::Model(None));
    };
    let place = input.workspace_id.unwrap_or(own_workspace);
    let gate = match model_choice::gate(tx, place).await {
        Err(e) if e.kind == ErrorKind::NotFound => return Err(Error::field("workspace_id", "invalid")),
        other => other?,
    };
    match model_choice::check(tx, &gate, provider_id, model.trim()).await? {
        Ok(_) => Ok(Chosen::Model(Some(ChosenModel {
            provider_id,
            model: model.trim().to_string(),
            by,
            workspace_id: place,
        }))),
        Err(r) if by == ChosenBy::Message => Err(r.error("model")),
        Err(r) if r.by_workspace() => Ok(Chosen::Model(None)),
        Err(r) => {
            model_choice::clear_kept(tx, Some((provider_id, &model))).await?;
            Ok(Chosen::KeptCleared(r))
        }
    }
}

/// The message is refused because the kept choice was cleared.
pub fn kept_cleared(r: Refusal) -> Error {
    Error {
        fields: vec![bragnan_core::error::FieldError {
            field: "kept_model".into(),
            code: r.code().into(),
        }],
        ..Error::new(
            ErrorKind::Conflict,
            format!(
                "The model you chose for every message can no longer be used ({}), so that choice was \
                 removed. Send your message again: your settings apply.",
                r.message().trim_end_matches('.')
            ),
        )
    }
}

/// Worker: records why the run moved to the performance models.
pub async fn set_performance_reason(db: &Db, scope: Scope, run_id: Uuid, reason: &str) -> Result<(), Error> {
    let mut tx = db.scoped(scope).await?;
    sqlx::query("UPDATE runs SET performance_reason = $2 WHERE id = $1")
        .bind(run_id)
        .bind(reason)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    tx.commit().await.map_err(db_err)
}

pub async fn get(tx: &mut Tx, id: Uuid) -> Result<Run, Error> {
    sqlx::query_as::<_, Run>(sqlx::AssertSqlSafe(format!(
        "SELECT {RUN_COLUMNS} FROM runs WHERE id = $1"
    )))
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?
    .ok_or_else(Error::not_found)
}

pub async fn list(tx: &mut Tx, conversation_id: Option<Uuid>, limit: i64) -> Result<Vec<Run>, Error> {
    sqlx::query_as::<_, Run>(sqlx::AssertSqlSafe(format!(
        "SELECT {RUN_COLUMNS} FROM runs
         WHERE CASE WHEN $1::uuid IS NULL
                    THEN NOT EXISTS (SELECT 1 FROM conversations v
                                      WHERE v.id = runs.conversation_id AND v.private IS NOT NULL)
                    ELSE conversation_id = $1 END
         ORDER BY created_at DESC LIMIT $2"
    )))
    .bind(conversation_id)
    .bind(limit.clamp(1, 200))
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

/// A request the person made, for the composer's history.
#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct Recent {
    pub run_id: Uuid,
    pub conversation_id: Uuid,
    /// What the person asked.
    pub question: String,
    pub status: String,
    pub context_id: Option<Uuid>,
    pub context_title: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

/// The person's latest requests (not helper runs, automations or calls from other apps), newest
/// first, optionally only those whose words contain `search`.
pub async fn recent(tx: &mut Tx, search: Option<&str>, limit: i64) -> Result<Vec<Recent>, Error> {
    let pattern = search
        .map(str::trim)
        .filter(|q| !q.is_empty())
        .map(crate::tools::builtin::like_pattern);
    sqlx::query_as::<_, Recent>(
        "SELECT r.id AS run_id, r.conversation_id, left(m.content, 300) AS question, r.status::text AS status,
                r.context_id, c.title AS context_title, r.created_at
         FROM runs r
         JOIN messages m ON m.id = r.input_message_id
         JOIN conversations cv ON cv.id = r.conversation_id AND cv.archived_at IS NULL AND cv.private IS NULL
         LEFT JOIN contexts c ON c.id = r.context_id
         WHERE r.parent_run_id IS NULL AND r.trigger IN ('user', 'channel')
           AND ($1::text IS NULL OR m.content ILIKE $1 ESCAPE '\\')
         ORDER BY r.created_at DESC LIMIT $2",
    )
    .bind(pattern)
    .bind(limit.clamp(1, 100))
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

/// A file that came with a message, as it is shown there.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct SentFile {
    pub id: Uuid,
    pub name: String,
    pub mime: String,
    pub size: i64,
    /// Since when it is in the trash, or was deleted for good.
    pub deleted_at: Option<OffsetDateTime>,
    /// It was deleted for good: only its name is left (ADR-0228).
    pub gone: bool,
}

/// The files that came with a message, in its order: those the person can open, and what is remembered of those that
/// are no more.
pub async fn sent_files(tx: &mut Tx, message: Uuid) -> Result<Vec<SentFile>, Error> {
    sqlx::query_as(
        "SELECT id, name, mime, size, deleted_at, gone FROM (
             SELECT f.id, f.name, v.mime, v.size, f.deleted_at, false AS gone, a.position
             FROM message_attachments a
             JOIN files f ON f.id = a.file_id AND f.scan_status <> 'infected'
             JOIN file_versions v ON v.file_id = f.id AND v.version = f.current_version
             WHERE a.message_id = $1
             UNION ALL
             SELECT g.file_id, g.name, g.mime, 0, g.deleted_at, true, g.position
             FROM run_files_gone g JOIN runs r ON r.id = g.run_id
             WHERE r.input_message_id = $1 AND g.position IS NOT NULL AND NOT EXISTS (SELECT 1 FROM files f WHERE f.id = g.file_id)
         ) x ORDER BY position",
    )
    .bind(message)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

/// Whether files came with a message of the conversation.
pub async fn has_attachments(tx: &mut Tx, conversation_id: Uuid) -> Result<bool, Error> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM message_attachments a JOIN messages m ON m.id = a.message_id
                         WHERE m.conversation_id = $1)",
    )
    .bind(conversation_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)
}

/// How many earlier requests of the conversation of this run the assistant answered.
pub async fn answers_before(tx: &mut Tx, run: &Run) -> Result<i64, Error> {
    sqlx::query_scalar(
        "SELECT count(DISTINCT run_id) FROM messages
         WHERE conversation_id = $1 AND role = 'agent' AND run_id <> $2",
    )
    .bind(run.conversation_id)
    .bind(run.id)
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)
}

/// What was asked to start a run: the person's message, whole, with its files.
pub async fn question(tx: &mut Tx, run: &Run) -> Result<Option<Message>, Error> {
    let Some(message) = run.input_message_id else {
        return Ok(None);
    };
    sqlx::query_as::<_, Message>(sqlx::AssertSqlSafe(format!(
        "SELECT {MESSAGE_COLUMNS} FROM messages WHERE id = $1"
    )))
    .bind(message)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)
}

pub async fn conversations(tx: &mut Tx, limit: i64) -> Result<Vec<Conversation>, Error> {
    sqlx::query_as::<_, Conversation>(
        "SELECT id, title, imported_from, created_at, updated_at FROM conversations
         WHERE archived_at IS NULL AND private IS NULL ORDER BY updated_at DESC LIMIT $1",
    )
    .bind(limit.clamp(1, 200))
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

/// Messages of a conversation, oldest first, in the version it is at (ADR-0199).
pub async fn messages(tx: &mut Tx, conversation_id: Uuid, limit: i64) -> Result<Vec<Message>, Error> {
    let at = versions::at(tx, versions::Among::Conversation(conversation_id), None).await?;
    let path = versions::path(tx, at.flatten()).await?;
    let mut rows = sqlx::query_as::<_, Message>(sqlx::AssertSqlSafe(format!(
        "SELECT {MESSAGE_COLUMNS} FROM messages WHERE conversation_id = $1
           AND (run_id IS NULL OR EXISTS (
                  SELECT 1 FROM runs x JOIN unnest($3::uuid[], $4::timestamptz[]) AS p(branch, until)
                    ON p.branch = coalesce(x.branch_id, '00000000-0000-0000-0000-000000000000')
                   AND (p.until IS NULL OR x.created_at < p.until)
                  WHERE x.id = messages.run_id))
         ORDER BY created_at DESC LIMIT $2"
    )))
    .bind(conversation_id)
    .bind(limit.clamp(1, 500))
    .bind(path.branches)
    .bind(path.until)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    rows.reverse();
    Ok(rows.into_iter().map(readable).collect())
}

/// An answer kept before its views were put right when it is written.
fn readable(mut message: Message) -> Message {
    if message.role == "agent" {
        message.content = bragnan_views::repaired(&message.content);
    }
    message
}

/// Which messages a request goes on from: those of its versions, and of what is filed beside them (ADR-0199).
struct Seen {
    filed: Vec<bool>,
    path: versions::Path,
}

async fn seen(tx: &mut Tx, run: &Run, topic: Option<Uuid>) -> Result<Seen, Error> {
    let own = versions::branch_of(tx, run.id).await?;
    let mut path = versions::path(tx, own).await?;
    let mut filed = vec![true; path.branches.len()];
    // What was said about something else in the same conversation is in the version that one is at.
    let others = versions::Among::Conversation(run.conversation_id);
    let aside = match topic {
        Some(_) => versions::at(tx, others, Some(run.id)).await?.flatten(),
        None => own,
    };
    let aside = versions::path(tx, aside).await?;
    filed.resize(path.branches.len() + aside.branches.len(), false);
    path.branches.extend(aside.branches);
    path.until.extend(aside.until);
    Ok(Seen { filed, path })
}

/// The messages of [`Seen`]: $1 the conversation, $2 the run, $3 its own request, $4 the topic, $5 to $7 the versions.
const PAST: &str = "FROM messages
     WHERE (conversation_id = $1 OR (context_id = $4 AND NOT EXISTS (
              SELECT 1 FROM conversations v WHERE v.id = messages.conversation_id AND v.imported_from IS NOT NULL)))
       AND (run_id IS DISTINCT FROM $2 OR id = $3)
       AND created_at <= coalesce((SELECT i.created_at FROM messages i WHERE i.id = $3), 'infinity')
       AND (run_id IS NULL OR id = $3 OR EXISTS (
              SELECT 1 FROM runs x JOIN unnest($5::boolean[], $6::uuid[], $7::timestamptz[]) AS p(filed, branch, until)
                ON p.branch = coalesce(x.branch_id, '00000000-0000-0000-0000-000000000000')
               AND (p.until IS NULL OR x.created_at < p.until)
              WHERE x.id = messages.run_id
                AND p.filed = (messages.context_id IS NOT DISTINCT FROM $4::uuid)))
       AND NOT (role = 'user' AND EXISTS (
              SELECT 1 FROM runs f JOIN messages n ON n.conversation_id = f.conversation_id
              WHERE f.id = messages.run_id AND f.status = 'failed' AND f.input_message_id = messages.id
                AND n.role = 'user' AND n.id <> messages.id AND n.content = messages.content
                AND n.created_at > messages.created_at
                AND n.created_at <= coalesce((SELECT i.created_at FROM messages i WHERE i.id = $3), 'infinity')))";

/// What was said in a run's conversation up to its own request, oldest first. Later messages are other
/// requests', even when this run starts or goes on after them; instructions given while it works reach
/// the model through its transcript. A request that failed and was then sent again word for word is
/// there once. Of a message asked again in other words, only the version this run goes on from (ADR-0199).
/// `after`: only what follows this message, whose notes stand for the rest (ADR-0232).
pub async fn history(
    tx: &mut Tx,
    run: &Run,
    topic: Option<Uuid>,
    after: Option<Uuid>,
    limit: i64,
) -> Result<Vec<Message>, Error> {
    let Seen { filed, path } = seen(tx, run, topic).await?;
    let mut rows = sqlx::query_as::<_, Message>(sqlx::AssertSqlSafe(format!(
        "SELECT {MESSAGE_COLUMNS} {PAST}
           AND ($8::uuid IS NULL OR (created_at, id) > (SELECT a.created_at, a.id FROM messages a WHERE a.id = $8))
         ORDER BY created_at DESC, id DESC LIMIT $9"
    )))
    .bind(run.conversation_id)
    .bind(run.id)
    .bind(run.input_message_id)
    .bind(topic)
    .bind(filed)
    .bind(path.branches)
    .bind(path.until)
    .bind(after)
    .bind(limit)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    rows.reverse();
    Ok(rows)
}

/// The same messages, all of them, without their words.
pub(crate) async fn past(tx: &mut Tx, run: &Run, topic: Option<Uuid>) -> Result<Vec<Said>, Error> {
    let Seen { filed, path } = seen(tx, run, topic).await?;
    sqlx::query_as::<_, Said>(sqlx::AssertSqlSafe(format!(
        "SELECT id, context_id {PAST} ORDER BY created_at, id"
    )))
    .bind(run.conversation_id)
    .bind(run.id)
    .bind(run.input_message_id)
    .bind(topic)
    .bind(filed)
    .bind(path.branches)
    .bind(path.until)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

/// These messages, oldest first.
pub(crate) async fn by_ids(tx: &mut Tx, ids: &[Uuid]) -> Result<Vec<Message>, Error> {
    sqlx::query_as::<_, Message>(sqlx::AssertSqlSafe(format!(
        "SELECT {MESSAGE_COLUMNS} FROM messages WHERE id = ANY ($1) ORDER BY created_at, id"
    )))
    .bind(ids)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

/// Why another request of the conversation has no answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unanswered {
    /// It is queued, working or waiting.
    Working,
    /// The person stopped it.
    Stopped,
    /// It waits at a limit, or where the person paused it: nothing goes on until they say so.
    Paused,
    /// It lets an urgent request go first, and goes on by itself.
    GivesWay,
}

/// The other requests of a run's conversation that have no answer: neither is this one's to do.
pub async fn unanswered(
    tx: &mut Tx,
    run: &Run,
    topic: Option<Uuid>,
) -> Result<HashMap<Uuid, Unanswered>, Error> {
    let rows: Vec<(Uuid, String, bool, bool)> = sqlx::query_as(
        "SELECT id, status::text, gives_way_to IS NOT NULL, waits_for IS NOT NULL FROM runs
         WHERE (conversation_id = $1 OR context_id = $3) AND id <> $2 AND status NOT IN ('succeeded', 'failed')",
    )
    .bind(run.conversation_id)
    .bind(run.id)
    .bind(topic)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(rows
        .into_iter()
        .map(|(id, status, gives_way, waits)| {
            let why = match status.as_str() {
                "cancelled" => Unanswered::Stopped,
                "paused" if gives_way => Unanswered::GivesWay,
                "paused" if !waits => Unanswered::Paused,
                _ => Unanswered::Working,
            };
            (id, why)
        })
        .collect())
}

/// Schedules (or reschedules) the execution of a run. `key` makes the enqueue idempotent. A job of the
/// same run that has not begun is replaced: two of them would work on it side by side.
pub async fn enqueue(tx: &mut Tx, scope: Scope, run_id: Uuid, key: &str) -> Result<(), Error> {
    sqlx::query("SELECT forget_waiting_run_jobs($1)")
        .bind(run_id)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    let job = NewJob::new(
        RUN_QUEUE,
        RUN_JOB_KIND,
        serde_json::to_value(RunJob {
            run_id,
            tenant_id: scope.tenant_id,
            user_id: scope.user_id,
        })
        .map_err(Error::internal)?,
    )
    .tenant(scope.tenant_id)
    .max_attempts(3)
    .idempotency_key(key.to_string());
    Queue::enqueue_in(tx, job).await?;
    Ok(())
}

pub(crate) async fn status_for_update(tx: &mut Tx, id: Uuid) -> Result<RunStatus, Error> {
    let (status,): (String,) = sqlx::query_as("SELECT status::text FROM runs WHERE id = $1 FOR UPDATE")
        .bind(id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db_err)?
        .ok_or_else(Error::not_found)?;
    Ok(RunStatus::parse(&status).unwrap_or(RunStatus::Failed))
}

pub(crate) async fn set_status(
    tx: &mut Tx,
    scope: Scope,
    id: Uuid,
    status: RunStatus,
    extra: serde_json::Value,
) -> Result<(), Error> {
    let urgent: bool =
        sqlx::query_scalar("UPDATE runs SET status = $2::run_status WHERE id = $1 RETURNING urgent")
            .bind(id)
            .bind(status.as_str())
            .fetch_one(&mut **tx)
            .await
            .map_err(db_err)?;
    let mut payload = json!({ "status": status.as_str() });
    if let (Some(p), Some(e)) = (payload.as_object_mut(), extra.as_object()) {
        p.extend(e.clone());
    }
    events::append(tx, scope.tenant_id, id, None, EventType::RunStatus, payload).await?;
    if urgent {
        crate::urgent::moved(tx, scope, id, status).await?;
    }
    Ok(())
}

/// Asks a run to pause at its next checkpoint (a queued run pauses at once). One that gives way to an
/// urgent request, or that waits for another one, is then the person's to continue.
pub async fn pause(db: &Db, scope: Scope, id: Uuid) -> Result<Run, Error> {
    let mut tx = db.scoped(scope).await?;
    let status = status_for_update(&mut tx, id).await?;
    let by_itself: bool = sqlx::query_scalar(
        "UPDATE runs r SET gives_way_to = NULL, waits_for = NULL FROM runs before
         WHERE r.id = $1 AND before.id = r.id
         RETURNING before.gives_way_to IS NOT NULL OR before.waits_for IS NOT NULL",
    )
    .bind(id)
    .fetch_one(&mut *tx)
    .await
    .map_err(db_err)?;
    match status {
        RunStatus::Paused if by_itself => {
            set_status(&mut tx, scope, id, RunStatus::Paused, json!({})).await?;
        }
        RunStatus::Queued => {
            sqlx::query("UPDATE runs SET pause_requested = true WHERE id = $1")
                .bind(id)
                .execute(&mut *tx)
                .await
                .map_err(db_err)?;
            set_status(&mut tx, scope, id, RunStatus::Paused, json!({})).await?;
        }
        RunStatus::Running => {
            sqlx::query("UPDATE runs SET pause_requested = true WHERE id = $1")
                .bind(id)
                .execute(&mut *tx)
                .await
                .map_err(db_err)?;
            events::append(
                &mut tx,
                scope.tenant_id,
                id,
                None,
                EventType::RunStatus,
                json!({ "status": "running", "pause_requested": true }),
            )
            .await?;
        }
        _ => {
            return Err(Error::new(
                ErrorKind::Conflict,
                "Only a request in progress can be paused.",
            ));
        }
    }
    let run = get(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(run)
}

/// Resumes a paused run. One that reached a limit of the instance goes on with those limits once
/// more; one that reached the budget or the time the person gave it waits for them to change it
/// ([`set_limits`]). One that gave way to an urgent request does not any more.
pub async fn resume(db: &Db, scope: Scope, id: Uuid) -> Result<Run, Error> {
    let mut tx = db.scoped(scope).await?;
    let status = status_for_update(&mut tx, id).await?;
    if status != RunStatus::Paused {
        return Err(Error::new(ErrorKind::Conflict, "This request is not paused."));
    }
    let run = get(&mut tx, id).await?;
    if run.at_a_limit() {
        let own = match run.stop_reason.as_deref() {
            Some("request_budget" | "cost_unknown") => true,
            Some("time_limit") => run.time_limit_min.is_some(),
            _ => false,
        };
        if own {
            return Err(Error::new(
                ErrorKind::Conflict,
                "This request reached the budget or the time you gave it: change them to let it go on.",
            ));
        }
        sqlx::query("UPDATE runs SET rounds = least(rounds + 1, 1000) WHERE id = $1")
            .bind(id)
            .execute(&mut *tx)
            .await
            .map_err(db_err)?;
    }
    if run.gives_way_to.is_some() {
        sqlx::query("UPDATE runs SET keeps_going = true WHERE id = $1")
            .bind(id)
            .execute(&mut *tx)
            .await
            .map_err(db_err)?;
    }
    go_on(&mut tx, scope, id).await?;
    let run = get(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(run)
}

/// Takes a request that failed, or that the person stopped, up again: the same one, with what it had already
/// found, and nothing said twice in its conversation. `model` is the one the person chose for this try; without
/// it, their kept choice or the settings apply, as they are now.
pub async fn retry(
    db: &Db,
    scope: Scope,
    id: Uuid,
    model: Option<(Uuid, String)>,
    workspace_id: Option<Uuid>,
) -> Result<Run, Error> {
    let mut tx = db.scoped(scope).await?;
    bragnan_backups::not_going_back(&mut tx, scope).await?;
    bragnan_db::capabilities(&mut tx)
        .await?
        .require(Capability::Ask)?;
    let status = status_for_update(&mut tx, id).await?;
    let run = get(&mut tx, id).await?;
    if !matches!(status, RunStatus::Failed | RunStatus::Cancelled)
        || run.parent_run_id.is_some()
        || !RUN_BY_JOB.contains(&run.trigger.as_str())
    {
        return Err(Error::new(
            ErrorKind::Conflict,
            "Only a request that failed or was stopped can go on.",
        ));
    }
    let going: bool = sqlx::query_scalar("SELECT forget_at IS NOT NULL FROM conversations WHERE id = $1")
        .bind(run.conversation_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(db_err)?
        .unwrap_or(true);
    if going {
        return Err(Error::not_found());
    }
    room_for(&mut tx, scope, id).await?;
    let input = StartRun {
        model,
        workspace_id: workspace_id.or(run.choice_workspace_id),
        // One of an automation follows the settings, not the choice the person keeps for their messages.
        automation: (run.trigger == BY_AUTOMATION).then_some((id, id)),
        ..StartRun::default()
    };
    let chosen = match choose(&mut tx, &input, run.workspace_id).await? {
        Chosen::Model(c) => c,
        Chosen::KeptCleared(refusal) => {
            tx.commit().await.map_err(db_err)?;
            return Err(kept_cleared(refusal));
        }
    };
    sqlx::query(
        "UPDATE runs SET error_code = NULL, error_message = NULL, finished_at = NULL, cancel_requested = false,
                         conclude = false, chosen_provider_id = $2, chosen_model = $3, model_chosen_by = $4, choice_workspace_id = $5
         WHERE id = $1",
    )
    .bind(id)
    .bind(chosen.as_ref().map(|c| c.provider_id))
    .bind(chosen.as_ref().map(|c| c.model.clone()))
    .bind(chosen.as_ref().map(|c| c.by.as_str()))
    .bind(chosen.as_ref().map(|c| c.workspace_id))
    .execute(&mut *tx)
    .await
    .map_err(db_err)?;
    // The beginning of an answer it was writing when it was stopped: it writes the whole of it now.
    sqlx::query("DELETE FROM messages WHERE run_id = $1 AND role = 'agent' AND id IS DISTINCT FROM $2")
        .bind(id)
        .bind(run.input_message_id)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    sqlx::query("UPDATE conversations SET updated_at = now() WHERE id = $1")
        .bind(run.conversation_id)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    go_on(&mut tx, scope, id).await?;
    let run = get(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(run)
}

/// Asks a message again from the beginning, as it was: with its files and what the person gave it, a goal or its urgency
/// included. The new answer is another version of the first one, which stays (ADR-0199); the message is there once.
/// `goals`: the instance has them.
pub async fn ask_anew(
    db: &Db,
    scope: Scope,
    id: Uuid,
    model: Option<(Uuid, String)>,
    workspace_id: Option<Uuid>,
    goals: bool,
) -> Result<Run, Error> {
    let mut tx = db.scoped(scope).await?;
    let run = versions::editable(&mut tx, id).await?;
    let asked = question(&mut tx, &run).await?.ok_or_else(Error::not_found)?;
    let shows_guides = sqlx::query_scalar("SELECT shows_guides FROM runs WHERE id = $1")
        .bind(id)
        .fetch_one(&mut *tx)
        .await
        .map_err(db_err)?;
    // An administrator may have turned it off since.
    let urgent = run.urgent && crate::urgent::allowed(&mut tx).await.is_ok();
    tx.commit().await.map_err(db_err)?;
    let input = StartRun {
        text: asked.content,
        shows_guides,
        urgent,
        goal: (goals && run.goal).then_some(crate::goals::Towards::Said),
        model,
        workspace_id: workspace_id.or(run.choice_workspace_id),
        edits: Some(id),
        ..StartRun::default()
    };
    start(db, scope, input).await.map(|(run, _)| run)
}

/// Queues a paused run again, its reason to stop forgotten.
pub(crate) async fn go_on(tx: &mut Tx, scope: Scope, id: Uuid) -> Result<(), Error> {
    sqlx::query(
        "UPDATE runs SET pause_requested = false, stop_reason = NULL, gives_way_to = NULL, waits_for = NULL
         WHERE id = $1",
    )
    .bind(id)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    bragnan_notify::follow::settled(tx, &format!("run.limit:{id}")).await?;
    set_status(
        tx,
        scope,
        id,
        RunStatus::Queued,
        json!({ "cancel_requested": false }),
    )
    .await?;
    let seq: i64 = sqlx::query_scalar("SELECT last_seq FROM runs WHERE id = $1")
        .bind(id)
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)?;
    enqueue(tx, scope, id, &format!("run:{id}:resume:{seq}")).await
}

/// What the person changes in what a request may use (`None`: unchanged).
#[derive(Debug, Clone, Default)]
pub struct LimitsChange {
    /// The most it may cost; `Some(None)`: no budget of its own.
    pub budget_micros: Option<Option<i64>>,
    /// How long it may work; `Some(None)`: as long as the instance allows.
    pub time_limit_min: Option<Option<i32>>,
    /// Deep research on or off. Off, the assistant does not turn it on again.
    pub research: Option<bool>,
    /// A quick answer, or not any more. Turning it on ends a deep research, and the other way round.
    pub fast: Option<bool>,
    /// The limits of the instance once more.
    pub more: bool,
}

/// Changes what a request in progress may use. One that waits at a limit goes on when the change
/// is about that limit; if it is still not enough, it stops again.
pub async fn set_limits(db: &Db, scope: Scope, id: Uuid, change: LimitsChange) -> Result<Run, Error> {
    check_limits(change.budget_micros.flatten(), change.time_limit_min.flatten())?;
    let mut tx = db.scoped(scope).await?;
    let status = status_for_update(&mut tx, id).await?;
    let run = get(&mut tx, id).await?;
    if run.parent_run_id.is_some() {
        return Err(Error::new(
            ErrorKind::Conflict,
            "A helper follows the limits of the request it works for.",
        ));
    }
    if status.is_terminal() {
        return Err(Error::new(
            ErrorKind::Conflict,
            "This request has already finished.",
        ));
    }
    if change.research == Some(true) && !run.researching() {
        bragnan_db::capabilities(&mut tx)
            .await?
            .require(Capability::DeepResearch)?;
    }
    let research = match change.research {
        Some(true) if run.researching() => run.research.clone(),
        Some(true) => Some("person".to_owned()),
        Some(false) => Some("never".to_owned()),
        // The assistant may turn it on again once the person wants more than a quick answer.
        None if change.fast == Some(true) && run.researching() => None,
        None => run.research.clone(),
    };
    let fast = change.fast.unwrap_or(run.fast && change.research != Some(true));
    sqlx::query(
        "UPDATE runs SET budget_micros = CASE WHEN $2 THEN $3 ELSE budget_micros END,
                         time_limit_min = CASE WHEN $4 THEN $5 ELSE time_limit_min END,
                         research = $6,
                         research_reason = CASE WHEN $6 IS DISTINCT FROM research THEN NULL ELSE research_reason END,
                         rounds = CASE WHEN $7 THEN least(rounds + 1, 1000) ELSE rounds END,
                         fast = $8
         WHERE id = $1",
    )
    .bind(id)
    .bind(change.budget_micros.is_some())
    .bind(change.budget_micros.flatten())
    .bind(change.time_limit_min.is_some())
    .bind(change.time_limit_min.flatten())
    .bind(&research)
    .bind(change.more)
    .bind(fast)
    .execute(&mut *tx)
    .await
    .map_err(db_err)?;
    let now = get(&mut tx, id).await?;
    events::append(
        &mut tx,
        scope.tenant_id,
        id,
        None,
        EventType::RunLimits,
        limits_payload(&now, "person"),
    )
    .await?;
    if run.at_a_limit() {
        // A quick answer goes past the limits of the instance: it ends with what it has.
        let ends = change.fast == Some(true);
        let lifted = match run.stop_reason.as_deref() {
            Some("request_budget") => change.budget_micros.is_some(),
            // Another amount would not be followed either: only no budget lets it go on.
            Some("cost_unknown") => change.budget_micros == Some(None),
            Some("time_limit") => {
                ends || change.time_limit_min.is_some() || change.more || change.research == Some(true)
            }
            _ => ends || change.more || change.research == Some(true),
        };
        if lifted {
            go_on(&mut tx, scope, id).await?;
        }
    }
    let run = get(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(run)
}

/// What a `run.limits` event says. `by`: who changed them.
pub fn limits_payload(run: &Run, by: &str) -> serde_json::Value {
    json!({ "by": by, "budget_micros": run.budget_micros, "time_limit_min": run.time_limit_min,
            "research": run.research, "research_reason": run.research_reason, "rounds": run.rounds,
            "went_on": run.went_on, "fast": run.fast })
}

/// The person asks for what the request found so far: it stops working and writes its conclusion.
pub async fn conclude(db: &Db, scope: Scope, id: Uuid) -> Result<Run, Error> {
    let mut tx = db.scoped(scope).await?;
    let status = status_for_update(&mut tx, id).await?;
    let run = get(&mut tx, id).await?;
    if run.parent_run_id.is_some() {
        return Err(Error::not_found());
    }
    match status {
        RunStatus::Queued | RunStatus::Running | RunStatus::Paused => {}
        RunStatus::WaitingUser => {
            return Err(Error::new(
                ErrorKind::Conflict,
                "This request waits for your answer: answer it, or stop the request.",
            ));
        }
        _ => {
            return Err(Error::new(
                ErrorKind::Conflict,
                "This request has already finished.",
            ));
        }
    }
    sqlx::query("UPDATE runs SET conclude = true WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    if status == RunStatus::Paused {
        go_on(&mut tx, scope, id).await?;
    } else {
        events::append(
            &mut tx,
            scope.tenant_id,
            id,
            None,
            EventType::RunStatus,
            json!({ "status": status.as_str(), "conclude": true }),
        )
        .await?;
    }
    let run = get(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(run)
}

/// What starts an instruction the person sent while the run worked, in its transcript.
pub const STEER_PREFIX: &str = "[New instruction from the user while you were working]";

/// Adds an instruction from the user to a run in progress ("replan"). The agent reads it before
/// its next model call; the message is also kept in the conversation. What waited for the user's answer is
/// settled by it, and never allowed (ADR-0241).
pub async fn steer(db: &Db, scope: Scope, id: Uuid, text: &str) -> Result<Message, Error> {
    let text = text.trim();
    if text.is_empty() {
        return Err(Error::field("text", "required"));
    }
    if text.chars().count() > MAX_INPUT_CHARS {
        return Err(Error::field("text", "too_long"));
    }
    let mut tx = db.scoped(scope).await?;
    crate::approvals::hold(&mut tx, id).await?;
    let status = status_for_update(&mut tx, id).await?;
    if status.is_terminal() {
        return Err(Error::new(
            ErrorKind::Conflict,
            "This request has already finished.",
        ));
    }
    let run = get(&mut tx, id).await?;
    let message = sqlx::query_as::<_, Message>(sqlx::AssertSqlSafe(format!(
        "INSERT INTO messages (id, tenant_id, conversation_id, user_id, role, content, run_id)
         VALUES ($1, $2, $3, $4, 'user', $5, $6) RETURNING {MESSAGE_COLUMNS}"
    )))
    .bind(new_id())
    .bind(scope.tenant_id)
    .bind(run.conversation_id)
    .bind(scope.user_id)
    .bind(text)
    .bind(id)
    .fetch_one(&mut *tx)
    .await
    .map_err(db_err)?;
    crate::turns::append(
        &mut tx,
        scope,
        id,
        &bragnan_providers::ChatMessage::text(
            bragnan_providers::Role::User,
            format!("{STEER_PREFIX} {text}"),
        ),
    )
    .await?;
    events::append(
        &mut tx,
        scope.tenant_id,
        id,
        None,
        EventType::MessageCreated,
        json!({ "message_id": message.id, "role": "user", "content": text }),
    )
    .await?;
    crate::approvals::settle_by_words(&mut tx, scope, id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(message)
}

/// A run for one tool call made by another program through Bragnan's MCP endpoint (ADR-0023):
/// already running, with no message. These runs share one archived conversation, so the person's
/// chat is untouched; Activity lists them like any other run.
pub async fn start_mcp(db: &Db, scope: Scope) -> Result<Run, Error> {
    start_apart(db, scope, "mcp", "Other apps (MCP)", None).await
}

/// The same for what the program of an automation uses in one of its runs (ADR-0290). What it costs, if something it reads does, counts
/// in the budget of the automation.
pub async fn start_program(db: &Db, scope: Scope, automation: Uuid) -> Result<Uuid, Error> {
    let title = "Programs of automations";
    start_apart(db, scope, crate::program_uses::TRIGGER, title, Some(automation))
        .await
        .map(|run| run.id)
}

async fn start_apart(
    db: &Db,
    scope: Scope,
    trigger: &str,
    title: &str,
    automation: Option<Uuid>,
) -> Result<Run, Error> {
    let mut tx = db.scoped(scope).await?;
    let (agent_id, workspace_id): (Uuid, Uuid) =
        sqlx::query_as("SELECT id, workspace_id FROM agents WHERE owner_user_id = $1")
            .bind(scope.user_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(db_err)?
            .ok_or_else(|| Error::new(ErrorKind::Conflict, "Your agent has not been set up yet."))?;
    let existing: Option<Uuid> = sqlx::query_scalar(
        "SELECT conversation_id FROM runs WHERE user_id = $1 AND trigger = $2 ORDER BY created_at DESC LIMIT 1",
    )
    .bind(scope.user_id)
    .bind(trigger)
    .fetch_optional(&mut *tx)
    .await
    .map_err(db_err)?;
    let conversation_id = match existing {
        Some(id) => id,
        None => {
            let id = new_id();
            sqlx::query(
                "INSERT INTO conversations (id, tenant_id, workspace_id, user_id, agent_id, title, archived_at)
                 VALUES ($1, $2, $3, $4, $5, $6, now())",
            )
            .bind(id)
            .bind(scope.tenant_id)
            .bind(workspace_id)
            .bind(scope.user_id)
            .bind(agent_id)
            .bind(title)
            .execute(&mut *tx)
            .await
            .map_err(db_err)?;
            id
        }
    };
    let id = new_id();
    let run = sqlx::query_as::<_, Run>(sqlx::AssertSqlSafe(format!(
        "INSERT INTO runs (id, tenant_id, workspace_id, user_id, agent_id, conversation_id, trigger, status, started_at, automation_id)
         VALUES ($1, $2, $3, $4, $5, $6, $7, 'running', now(), $8) RETURNING {RUN_COLUMNS}"
    )))
    .bind(id)
    .bind(scope.tenant_id)
    .bind(workspace_id)
    .bind(scope.user_id)
    .bind(agent_id)
    .bind(conversation_id)
    .bind(trigger)
    .bind(automation)
    .fetch_one(&mut *tx)
    .await
    .map_err(db_err)?;
    events::append(
        &mut tx,
        scope.tenant_id,
        id,
        None,
        EventType::RunStatus,
        json!({ "status": "running", "trigger": trigger }),
    )
    .await?;
    tx.commit().await.map_err(db_err)?;
    Ok(run)
}

/// Worker: a run that reads something by itself, already running, in an archived conversation:
/// `import`, one piece of an import (ADR-0056), `learning`, a finished request (ADR-0095), or
/// `system`, an app draft before it is published (ADR-0115). Activity lists it like any run.
pub async fn start_reading(
    db: &Db,
    scope: Scope,
    conversation_id: Uuid,
    context_id: Option<Uuid>,
    trigger: &str,
) -> Result<Run, Error> {
    let mut tx = db.scoped(scope).await?;
    let id = new_id();
    let run = sqlx::query_as::<_, Run>(sqlx::AssertSqlSafe(format!(
        "INSERT INTO runs (id, tenant_id, workspace_id, user_id, agent_id, conversation_id, trigger, status,
                           context_id, started_at)
         SELECT $1, $2, c.workspace_id, $3, c.agent_id, c.id, $6, 'running', $5, now()
         FROM conversations c WHERE c.id = $4 RETURNING {RUN_COLUMNS}"
    )))
    .bind(id)
    .bind(scope.tenant_id)
    .bind(scope.user_id)
    .bind(conversation_id)
    .bind(context_id)
    .bind(trigger)
    .fetch_optional(&mut *tx)
    .await
    .map_err(db_err)?
    .ok_or_else(Error::not_found)?;
    events::append(
        &mut tx,
        scope.tenant_id,
        id,
        None,
        EventType::RunStatus,
        json!({ "status": "running", "trigger": trigger }),
    )
    .await?;
    tx.commit().await.map_err(db_err)?;
    Ok(run)
}

/// Worker: creates the run of a helper agent (`delegate`), already running, one level deeper, for
/// the step `step` of its parent. `goal` is what it is asked, in a few words, for the person.
/// `asked` is when: helpers started together are in the order of their calls.
pub async fn create_child(
    db: &Db,
    scope: Scope,
    parent: &Run,
    step: Uuid,
    goal: Option<&str>,
    asked: OffsetDateTime,
) -> Result<Run, Error> {
    let mut tx = db.scoped(scope).await?;
    let id = new_id();
    let run = sqlx::query_as::<_, Run>(sqlx::AssertSqlSafe(format!(
        "INSERT INTO runs (id, tenant_id, workspace_id, user_id, agent_id, conversation_id, trigger, status,
                           parent_run_id, depth, started_at, parent_step_id,
                           chosen_provider_id, chosen_model, model_chosen_by, choice_workspace_id, goal, created_at,
                           branch_id)
         SELECT $1, tenant_id, workspace_id, user_id, agent_id, conversation_id, 'system', 'running', id, depth + 1, now(),
                $3, chosen_provider_id, chosen_model, model_chosen_by, choice_workspace_id, $4, $5,
                branch_id
         FROM runs WHERE id = $2 RETURNING {RUN_COLUMNS}"
    )))
    .bind(id)
    .bind(parent.id)
    .bind(step)
    .bind(goal)
    .bind(asked)
    .fetch_one(&mut *tx)
    .await
    .map_err(db_err)?;
    events::append(
        &mut tx,
        scope.tenant_id,
        id,
        None,
        EventType::RunStatus,
        json!({ "status": "running", "parent_run_id": parent.id }),
    )
    .await?;
    tx.commit().await.map_err(db_err)?;
    Ok(run)
}

/// Worker: the helper started for `step`, when there is one: a delegation interrupted by a pause
/// or a restart goes on with it. One still at work is running again.
pub async fn child_of_step(db: &Db, scope: Scope, step: Uuid) -> Result<Option<Run>, Error> {
    let mut tx = db.scoped(scope).await?;
    let found = sqlx::query_as::<_, Run>(sqlx::AssertSqlSafe(format!(
        "SELECT {RUN_COLUMNS} FROM runs WHERE parent_step_id = $1 ORDER BY created_at DESC LIMIT 1"
    )))
    .bind(step)
    .fetch_optional(&mut *tx)
    .await
    .map_err(db_err)?;
    let Some(child) = found else {
        return Ok(None);
    };
    if !child.status().is_terminal() && child.status() != RunStatus::Running {
        set_status(&mut tx, scope, child.id, RunStatus::Running, json!({})).await?;
    }
    let child = get(&mut tx, child.id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Some(child))
}

/// Worker: what the person asked since the run started and what it may use, read between steps
/// from the request (helpers obey the request they work for).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Controls {
    pub cancel: bool,
    pub pause: bool,
    /// The person asked for what it has: it writes its conclusion.
    pub conclude: bool,
    pub research: bool,
    /// The person wants a quick answer (ADR-0286).
    pub fast: bool,
    /// It moves the person in from another assistant: as long as a deep research.
    pub moving: bool,
    /// How many times the person gave it the limits of the instance again.
    pub rounds: u32,
    /// The time the person gave it, in minutes.
    pub minutes: Option<u32>,
    /// Time spent working, in milliseconds, as last saved.
    pub worked_ms: i64,
}

impl Controls {
    /// What the request may use: the limits of the instance (those of a deep research when it is
    /// one), once more for each time the person gave them again; the time the person gave it
    /// replaces the instance's.
    pub fn limits(&self, of: &RequestLimits) -> RunLimits {
        let base = of.of(self.research || self.moving);
        let times = self.rounds.saturating_add(1);
        let given = RunLimits {
            turns: base.turns.saturating_mul(times),
            actions: base.actions.saturating_mul(times),
            tokens: base.tokens.saturating_mul(u64::from(times)),
            helpers: base.helpers.saturating_mul(times),
            helpers_at_once: base.helpers_at_once,
            minutes: self.minutes.or(base.minutes.map(|m| m.saturating_mul(times))),
        };
        if self.fast { given.fast() } else { given }
    }
}

type ControlRow = (
    bool,
    bool,
    bool,
    Option<String>,
    i16,
    Option<i32>,
    i64,
    Option<String>,
    bool,
);

pub async fn controls(db: &Db, scope: Scope, id: Uuid) -> Result<Controls, Error> {
    let mut tx = db.scoped(scope).await?;
    let (cancel, pause, conclude, research, rounds, minutes, worked_ms, purpose, fast): ControlRow =
        sqlx::query_as(
            "SELECT cancel_requested, pause_requested, conclude, research, rounds, time_limit_min, worked_ms,
                purpose, fast
         FROM runs WHERE id = $1",
        )
        .bind(id)
        .fetch_one(&mut *tx)
        .await
        .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    Ok(Controls {
        cancel,
        pause,
        conclude,
        research: matches!(research.as_deref(), Some("person" | "agent")),
        fast,
        moving: purpose.as_deref() == Some(crate::moving::MOVING),
        rounds: u32::try_from(rounds).unwrap_or(0),
        minutes: minutes.and_then(|m| u32::try_from(m).ok()),
        worked_ms,
    })
}

/// Worker: the model that answers cannot be asked to think as the person chose. The first one is kept.
pub async fn thinking_unheard(db: &Db, scope: Scope, id: Uuid, model: &str) -> Result<(), Error> {
    let mut tx = db.scoped(scope).await?;
    sqlx::query("UPDATE runs SET thinking_unheard = coalesce(thinking_unheard, $2) WHERE id = $1")
        .bind(id)
        .bind(model)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    tx.commit().await.map_err(db_err)
}

/// Worker: whether someone is there to raise a limit the request reaches: one the person asked in
/// the app. Automations, other apps and chats end with what they have instead.
pub async fn waits_for_person(db: &Db, scope: Scope, id: Uuid) -> Result<bool, Error> {
    let mut tx = db.scoped(scope).await?;
    let waits: bool = sqlx::query_scalar(
        "SELECT r.trigger IN ('user', 'request') AND r.parent_run_id IS NULL AND r.input_message_id IS NOT NULL
                AND NOT EXISTS (SELECT 1 FROM chat_runs c WHERE c.run_id = r.id)
         FROM runs r WHERE r.id = $1",
    )
    .bind(id)
    .fetch_one(&mut *tx)
    .await
    .map_err(db_err)?;
    tx.commit().await.map_err(db_err).map(|()| waits)
}

/// Worker: the time the request worked, in milliseconds (never less than what was saved).
pub async fn set_worked(db: &Db, scope: Scope, id: Uuid, worked_ms: i64) -> Result<(), Error> {
    let mut tx = db.scoped(scope).await?;
    sqlx::query("UPDATE runs SET worked_ms = greatest(worked_ms, $2) WHERE id = $1")
        .bind(id)
        .bind(worked_ms.max(0))
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    tx.commit().await.map_err(db_err)
}

/// Whether the request answered, or waits for the person, without a limit that stopped it.
pub async fn went_well(db: &Db, scope: Scope, id: Uuid) -> Result<bool, Error> {
    let mut tx = db.scoped(scope).await?;
    sqlx::query_scalar(
        "SELECT status IN ('succeeded', 'waiting_user') AND stop_reason IS NULL FROM runs WHERE id = $1",
    )
    .bind(id)
    .fetch_one(&mut *tx)
    .await
    .map_err(db_err)
}

/// How many times this request may go on by itself at a limit of the instance: what its person chose, as far
/// as the instance lets them (ADR-0223). One an automation started goes on as often as the instance allows,
/// unless its person turned that off for it: nobody is there to give it more.
pub async fn goes_on_alone(db: &Db, scope: Scope, id: Uuid, most: u16) -> Result<i16, Error> {
    if most == 0 {
        return Ok(0);
    }
    let mut tx = db.scoped(scope).await?;
    let config: Option<serde_json::Value> = sqlx::query_scalar(
        "SELECT a.action_config FROM runs r JOIN automations a ON a.id = r.automation_id WHERE r.id = $1",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(db_err)?;
    let wanted = match config {
        Some(c) if bragnan_automations::care::past_limits(&c) => i32::from(most),
        Some(_) => 0,
        None => bragnan_identity::profile::preferences(&mut tx).await?.go_on_alone,
    };
    tx.commit().await.map_err(db_err)?;
    Ok(i16::try_from(wanted.clamp(0, i32::from(most))).unwrap_or(0))
}

/// Worker: the request reached a limit of the instance, and its person lets it go on by itself `most` times:
/// it is queued again with those limits once more, its helpers taken up with it. `false`: it went on often
/// enough, or the person asked it to stop, or gave it this time themselves.
pub async fn go_on_alone(db: &Db, scope: Scope, id: Uuid, reason: &str, most: i16) -> Result<bool, Error> {
    let mut tx = db.scoped(scope).await?;
    let went = sqlx::query(
        "UPDATE runs SET rounds = least(rounds + 1, 1000), went_on = went_on + 1
         WHERE id = $1 AND went_on < $2 AND NOT pause_requested AND NOT cancel_requested AND NOT conclude
           AND ($3 <> 'time_limit' OR time_limit_min IS NULL)",
    )
    .bind(id)
    .bind(most)
    .bind(reason)
    .execute(&mut *tx)
    .await
    .map_err(db_err)?
    .rows_affected();
    if went == 0 {
        return Ok(false);
    }
    pause_helpers(&mut tx, scope, id).await?;
    let run = get(&mut tx, id).await?;
    let mut said = limits_payload(&run, "itself");
    if let Some(said) = said.as_object_mut() {
        said.insert("reason".into(), json!(reason));
        said.insert("went_on_most".into(), json!(most));
    }
    events::append(&mut tx, scope.tenant_id, id, None, EventType::RunLimits, said).await?;
    go_on(&mut tx, scope, id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(true)
}

/// Worker: the request reached a limit and waits for the person, with all it did: paused, its
/// reason said, its helpers paused with it. The person is told.
pub async fn park_at_limit(db: &Db, scope: Scope, id: Uuid, reason: &str) -> Result<(), Error> {
    let mut tx = db.scoped(scope).await?;
    stopped(&mut tx, id, reason).await?;
    pause_helpers(&mut tx, scope, id).await?;
    events::append(
        &mut tx,
        scope.tenant_id,
        id,
        None,
        EventType::RunChoices,
        json!({ "reason": reason, "choices": [], "limit": true }),
    )
    .await?;
    set_status(&mut tx, scope, id, RunStatus::Paused, json!({ "limit": reason })).await?;
    let (locale, question): (String, Option<String>) = sqlx::query_as(
        "SELECT u.locale, m.content FROM runs r JOIN users u ON u.id = r.user_id
         LEFT JOIN messages m ON m.id = r.input_message_id WHERE r.id = $1",
    )
    .bind(id)
    .fetch_one(&mut *tx)
    .await
    .map_err(db_err)?;
    let t = bragnan_notify::text::texts(&locale);
    let asked: String = question.unwrap_or_default().chars().take(120).collect();
    bragnan_notify::notify(
        &mut tx,
        bragnan_notify::New {
            user_id: scope.user_id,
            kind: "run.limit",
            title: t.limit_title.into(),
            body: Some(bragnan_notify::text::fill(t.limit_body, &[("request", &asked)])),
            subject: json!({ "kind": "run", "id": id }),
            priority: bragnan_notify::Priority::High,
            group_key: Some("run.limit".into()),
            dedup_key: Some(format!("run.limit:{id}:{}", new_id())),
        },
    )
    .await?;
    tx.commit().await.map_err(db_err)
}

/// Worker: parks the run (paused, or waiting for the user's approval). The job ends; resuming or
/// answering the approval schedules it again.
pub async fn park(
    db: &Db,
    scope: Scope,
    id: Uuid,
    status: RunStatus,
    extra: serde_json::Value,
) -> Result<(), Error> {
    let mut tx = db.scoped(scope).await?;
    if status == RunStatus::Paused {
        pause_helpers(&mut tx, scope, id).await?;
    }
    set_status(&mut tx, scope, id, status, extra).await?;
    tx.commit().await.map_err(db_err)
}

/// Worker: the run stops where it is, since a pause was asked. One that gave way to an urgent request
/// that ended in the meantime goes on instead.
pub async fn park_paused(db: &Db, scope: Scope, id: Uuid) -> Result<(), Error> {
    let mut tx = db.scoped(scope).await?;
    status_for_update(&mut tx, id).await?;
    let run = get(&mut tx, id).await?;
    if run.pause_requested {
        pause_helpers(&mut tx, scope, id).await?;
        let extra = run.gives_way_to.map_or_else(
            || json!({}),
            |to| json!({ "gives_way_to": { "id": to, "request": run.gives_way_to_request } }),
        );
        set_status(&mut tx, scope, id, RunStatus::Paused, extra).await?;
    } else {
        go_on(&mut tx, scope, id).await?;
    }
    tx.commit().await.map_err(db_err)
}

/// The helpers at work of a request that pauses pause with it.
async fn pause_helpers(tx: &mut Tx, scope: Scope, id: Uuid) -> Result<(), Error> {
    let helpers: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM runs WHERE parent_run_id = $1 AND status IN ('queued', 'running') ORDER BY created_at",
    )
    .bind(id)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    for helper in helpers {
        set_status(tx, scope, helper, RunStatus::Paused, json!({})).await?;
    }
    Ok(())
}

/// Worker: records why the loop stopped early.
pub async fn set_stop_reason(db: &Db, scope: Scope, id: Uuid, reason: &str) -> Result<(), Error> {
    let mut tx = db.scoped(scope).await?;
    stopped(&mut tx, id, reason).await?;
    tx.commit().await.map_err(db_err)
}

/// Why it stops, and which limits stopped it so far ([`crate::limits`]).
async fn stopped(tx: &mut Tx, id: Uuid, reason: &str) -> Result<(), Error> {
    sqlx::query(
        "UPDATE runs SET stop_reason = $2,
                         limits_met = CASE WHEN $3 AND NOT $2 = ANY(limits_met) THEN array_append(limits_met, $2)
                                           ELSE limits_met END
         WHERE id = $1",
    )
    .bind(id)
    .bind(reason)
    .bind(is_limit(reason))
    .execute(&mut **tx)
    .await
    .map(|_| ())
    .map_err(db_err)
}

/// Requests cancellation. A run that is not executing (queued, paused, waiting for the user) is
/// cancelled immediately; a running one is flagged and the executor stops at its next checkpoint
/// (never in the middle of an external side effect).
pub async fn cancel(db: &Db, scope: Scope, id: Uuid) -> Result<Run, Error> {
    let mut tx = db.scoped(scope).await?;
    let status = status_for_update(&mut tx, id).await?;
    if status.is_terminal() {
        return Err(Error::new(
            ErrorKind::Conflict,
            "This request has already finished.",
        ));
    }
    if matches!(
        status,
        RunStatus::Queued | RunStatus::Paused | RunStatus::WaitingUser
    ) {
        sqlx::query("UPDATE runs SET status = 'cancelled', cancel_requested = true, finished_at = now() WHERE id = $1")
            .bind(id)
            .execute(&mut *tx)
            .await
            .map_err(db_err)?;
        sqlx::query("UPDATE approvals SET status = 'cancelled', decided_at = now() WHERE run_id = $1 AND status = 'pending'")
            .bind(id)
            .execute(&mut *tx)
            .await
            .map_err(db_err)?;
        // Nothing of it waits for an answer any more, not even a question asked before.
        bragnan_notify::follow::settled(&mut tx, &format!("run.limit:{id}")).await?;
        bragnan_notify::follow::settled_run(&mut tx, id).await?;
        stop_helpers(&mut tx, scope, id).await?;
        events::append(
            &mut tx,
            scope.tenant_id,
            id,
            None,
            EventType::RunStatus,
            json!({ "status": "cancelled" }),
        )
        .await?;
        crate::urgent::others_go_on(&mut tx, scope, id).await?;
        crate::together::ended(&mut tx, scope, id).await?;
    } else {
        sqlx::query("UPDATE runs SET cancel_requested = true WHERE id = $1")
            .bind(id)
            .execute(&mut *tx)
            .await
            .map_err(db_err)?;
        events::append(
            &mut tx,
            scope.tenant_id,
            id,
            None,
            EventType::RunStatus,
            json!({ "status": status.as_str(), "cancel_requested": true }),
        )
        .await?;
    }
    let run = get(&mut tx, id).await?;
    if run.status().is_terminal() {
        bragnan_vault::broker::revoke_run(&mut tx, id).await?;
    }
    tx.commit().await.map_err(db_err)?;
    // No worker is there to notice (it stopped, or lost the request): it ends here.
    if run.status() == RunStatus::Running
        && RUN_BY_JOB.contains(&run.trigger.as_str())
        && !worked_on(db, id).await?
    {
        stop_now(db, scope, id).await?;
        let mut tx = db.scoped(scope).await?;
        return get(&mut tx, id).await;
    }
    Ok(run)
}

/// What started a request that an automation asks.
pub const BY_AUTOMATION: &str = "automation";

/// The requests that `agent.run` jobs work on; the others end with the job or the call that made them.
pub(crate) const RUN_BY_JOB: [&str; 6] = [
    "user",
    "channel",
    BY_AUTOMATION,
    crate::alone::TRIGGER,
    crate::goals::TRIGGER,
    crate::together::TRIGGER,
];

/// Whether a worker is working on the run at this moment.
async fn worked_on(db: &Db, id: Uuid) -> Result<bool, Error> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM jobs WHERE status = 'running' AND lease_expires_at > now()
                          AND kind = $1 AND payload->>'run_id' = $2::text)",
    )
    .bind(RUN_JOB_KIND)
    .bind(id.to_string())
    .fetch_one(db.system())
    .await
    .map_err(db_err)
}

/// Ends a run the person stopped, with whatever it left open.
pub async fn stop_now(db: &Db, scope: Scope, id: Uuid) -> Result<(), Error> {
    let mut tx = db.scoped(scope).await?;
    crate::steps::close_stopped(&mut tx, scope, id).await?;
    tx.commit().await.map_err(db_err)?;
    finish(db, scope, id, Outcome::Cancelled).await
}

/// Worker: a run that did not begin because the person stopped it, while nobody worked on it.
pub async fn end_if_stopped(db: &Db, scope: Scope, id: Uuid) -> Result<(), Error> {
    let mut tx = db.scoped(scope).await?;
    let run = get(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    if run.cancel_requested && !run.status().is_terminal() {
        stop_now(db, scope, id).await?;
    }
    Ok(())
}

/// How often the requests that no job works on any more are looked for.
const SETTLE_EVERY: std::time::Duration = std::time::Duration::from_secs(30);

/// Ends the requests shown as in progress that no job will work on again: their worker stopped too
/// many times, or they were stopped while it was away. Those that let an urgent one go first that is
/// not there any more go on, and those that waited for another one long enough. Returns how many were ended.
pub async fn settle_lost(db: &Db) -> Result<usize, Error> {
    crate::urgent::settle(db).await?;
    crate::together::settle(db).await?;
    let lost: Vec<(Uuid, Uuid, Uuid, bool)> = sqlx::query_as(
        "SELECT r.id, r.tenant_id, r.user_id, r.cancel_requested FROM runs r
         WHERE r.status IN ('queued', 'running') AND r.parent_run_id IS NULL AND r.trigger = ANY($2)
           AND NOT EXISTS (SELECT 1 FROM jobs j WHERE j.status IN ('queued', 'running') AND j.kind = $1
                             AND j.payload->>'run_id' = r.id::text)
         ORDER BY r.created_at LIMIT 200",
    )
    .bind(RUN_JOB_KIND)
    .bind(RUN_BY_JOB.map(str::to_owned).to_vec())
    .fetch_all(db.system())
    .await
    .map_err(db_err)?;
    for &(id, tenant_id, user_id, stopped) in &lost {
        let scope = Scope { tenant_id, user_id };
        tracing::warn!(run_id = %id, stopped, "a request nothing works on any more is ended");
        if stopped {
            stop_now(db, scope, id).await?;
        } else {
            let mut tx = db.scoped(scope).await?;
            crate::steps::close_stopped(&mut tx, scope, id).await?;
            tx.commit().await.map_err(db_err)?;
            let outcome = Outcome::Failed {
                code: "worker_lost".into(),
                message: "The server stopped several times while it worked on this request.".into(),
            };
            finish(db, scope, id, outcome).await?;
        }
    }
    Ok(lost.len())
}

/// Worker: [`settle_lost`], at the start and then regularly.
pub async fn settle_lost_often(db: Db, shutdown: tokio_util::sync::CancellationToken) {
    loop {
        if let Err(e) = settle_lost(&db).await {
            tracing::error!(error = %e, "lost requests could not be ended");
        }
        tokio::select! {
            () = shutdown.cancelled() => return,
            () = tokio::time::sleep(SETTLE_EVERY) => {}
        }
    }
}

/// A request that starts at once waits for nothing.
const AT_ONCE: time::Duration = time::Duration::seconds(3);
/// Waiting this long because the server had no place is told to who runs it.
const LONG_WAIT: time::Duration = time::Duration::minutes(1);

/// Why a request has not started yet (ADR-0142); none when it is about to.
pub async fn waits(db: &Db, scope: Scope, run: &Run) -> Result<Option<Blocked>, Error> {
    if run.status != "queued" || OffsetDateTime::now_utc() - run.created_at < AT_ONCE {
        return Ok(None);
    }
    let (mine, all, strained, worker): (i64, i64, bool, bool) = sqlx::query_as(
        "SELECT count(*) FILTER (WHERE payload->>'user_id' = $2), count(*),
                EXISTS (SELECT 1 FROM host_strain WHERE seen_at > now() - interval '3 minutes'),
                EXISTS (SELECT 1 FROM worker_heartbeats WHERE last_seen_at > now() - interval '2 minutes')
         FROM jobs WHERE status = 'running' AND queue = $1",
    )
    .bind(RUN_QUEUE)
    .bind(scope.user_id.to_string())
    .fetch_one(db.system())
    .await
    .map_err(db_err)?;
    let count = |n: i64| u32::try_from(n).unwrap_or(u32::MAX);
    let places = i64::try_from(RUN_PLACES).unwrap_or(i64::MAX);
    Ok(if !worker {
        Some(Blocked::new(Kind::ServiceUnreachable))
    } else if mine >= RUN_PLACES_PER_PERSON {
        Some(Blocked::new(Kind::RequestsAtOnce).at(count(mine), count(RUN_PLACES_PER_PERSON)))
    } else if all >= places {
        Some(Blocked::new(Kind::WorkerFull).at(count(all), count(places)))
    } else if strained {
        Some(Blocked::new(Kind::ServerStrained))
    } else {
        None
    })
}

/// Worker: moves a queued run to running. Returns `None` when the run must not execute (already
/// cancelled or finished, e.g. a redelivered job after completion).
pub async fn begin(db: &Db, scope: Scope, id: Uuid) -> Result<Option<Run>, Error> {
    let mut tx = db.scoped(scope).await?;
    let run = sqlx::query_as::<_, Run>(sqlx::AssertSqlSafe(format!(
        "UPDATE runs SET status = 'running', started_at = coalesce(started_at, now())
         WHERE id = $1 AND status IN ('queued', 'running') AND NOT cancel_requested RETURNING {RUN_COLUMNS}"
    )))
    .bind(id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(db_err)?;
    if let Some(run) = &run {
        events::append(
            &mut tx,
            scope.tenant_id,
            run.id,
            None,
            EventType::RunStatus,
            json!({ "status": "running" }),
        )
        .await?;
    }
    tx.commit().await.map_err(db_err)?;
    if let Some(run) = &run {
        waited(db, run).await;
    }
    Ok(run)
}

/// Counts a request that waited long for its first start while every place was taken.
async fn waited(db: &Db, run: &Run) {
    let Some(started) = run.started_at else { return };
    let first = OffsetDateTime::now_utc() - started < time::Duration::seconds(10);
    if !first || started - run.created_at < LONG_WAIT {
        return;
    }
    let all: Result<i64, _> =
        sqlx::query_scalar("SELECT count(*) FROM jobs WHERE status = 'running' AND queue = $1")
            .bind(RUN_QUEUE)
            .fetch_one(db.system())
            .await;
    // Its own job has just taken the last place.
    if all.is_ok_and(|n| usize::try_from(n).unwrap_or(0) >= RUN_PLACES) {
        let places = u32::try_from(RUN_PLACES).unwrap_or(u32::MAX);
        bragnan_notify::blocks::met(db, &Blocked::new(Kind::WorkerFull).at(places, places)).await;
    }
}

pub async fn cancel_requested(db: &Db, scope: Scope, id: Uuid) -> Result<bool, Error> {
    let mut tx = db.scoped(scope).await?;
    let flag: bool = sqlx::query_scalar("SELECT cancel_requested FROM runs WHERE id = $1")
        .bind(id)
        .fetch_one(&mut *tx)
        .await
        .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    Ok(flag)
}

/// Terminal outcome for `finish`.
#[derive(Debug, Clone)]
pub enum Outcome {
    Succeeded,
    Cancelled,
    /// `code` is stable and machine-readable; `message` is safe to show to the user.
    Failed {
        code: String,
        message: String,
    },
}

/// Worker: records the terminal state (idempotent: an already terminal run is left unchanged).
pub async fn finish(db: &Db, scope: Scope, id: Uuid, outcome: Outcome) -> Result<(), Error> {
    let mut tx = db.scoped(scope).await?;
    let (status, code, message) = match &outcome {
        Outcome::Succeeded => ("succeeded", None, None),
        Outcome::Cancelled => ("cancelled", None, None),
        Outcome::Failed { code, message } => ("failed", Some(code.as_str()), Some(message.as_str())),
    };
    let updated = sqlx::query(
        "UPDATE runs SET status = $2::run_status, error_code = $3, error_message = $4, finished_at = now()
         WHERE id = $1 AND status NOT IN ('succeeded', 'failed', 'cancelled')",
    )
    .bind(id)
    .bind(status)
    .bind(code)
    .bind(message)
    .execute(&mut *tx)
    .await
    .map_err(db_err)?
    .rows_affected();
    if updated > 0 {
        let mut payload = json!({ "status": status });
        if let (Some(c), Some(m)) = (code, message) {
            payload["error"] = json!({ "code": c, "message": m });
        }
        events::append(&mut tx, scope.tenant_id, id, None, EventType::RunStatus, payload).await?;
        crate::learning::settle(&mut tx, id, status).await?;
        stop_helpers(&mut tx, scope, id).await?;
        crate::urgent::others_go_on(&mut tx, scope, id).await?;
        crate::together::ended(&mut tx, scope, id).await?;
    }
    // Credential handles never outlive their run.
    bragnan_vault::broker::revoke_run(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    if updated > 0 && matches!(outcome, Outcome::Succeeded) {
        threads::tell(db, id).await;
    }
    Ok(())
}

/// The helpers of a request that ended and still had work: they end with it.
async fn stop_helpers(tx: &mut Tx, scope: Scope, id: Uuid) -> Result<(), Error> {
    let helpers: Vec<Uuid> = sqlx::query_scalar(
        "UPDATE runs SET status = 'cancelled', finished_at = now()
         WHERE parent_run_id = $1 AND status NOT IN ('succeeded', 'failed', 'cancelled') RETURNING id",
    )
    .bind(id)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    for helper in helpers {
        events::append(
            tx,
            scope.tenant_id,
            helper,
            None,
            EventType::RunStatus,
            json!({ "status": "cancelled" }),
        )
        .await?;
        bragnan_vault::broker::revoke_run(tx, helper).await?;
    }
    Ok(())
}

/// Worker: the last answer a run wrote.
pub async fn last_answer(db: &Db, scope: Scope, id: Uuid) -> Result<Option<String>, Error> {
    let mut tx = db.scoped(scope).await?;
    let answer = sqlx::query_scalar(
        "SELECT content FROM messages WHERE run_id = $1 AND role = 'agent' ORDER BY created_at DESC LIMIT 1",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    Ok(answer)
}

/// Worker: stores the agent's reply and emits `message.created`. It proposes nothing: see [`add_answer`].
pub async fn add_agent_message(db: &Db, scope: Scope, run: &Run, content: &str) -> Result<Message, Error> {
    add_answer(db, scope, run, content, crate::advice::Ways::default()).await
}

/// Worker: the same, for an answer that may propose one of `open` (ADR-0230).
pub async fn add_answer(
    db: &Db,
    scope: Scope,
    run: &Run,
    content: &str,
    open: crate::advice::Ways,
) -> Result<Message, Error> {
    let content = bragnan_views::repaired(&open.only(content));
    let mut tx = db.scoped(scope).await?;
    let content = match run.trigger == BY_AUTOMATION {
        true => crate::automation_care::answered(&mut tx, run.id, &content).await?,
        false => content,
    };
    let message = sqlx::query_as::<_, Message>(sqlx::AssertSqlSafe(format!(
        "INSERT INTO messages (id, tenant_id, conversation_id, user_id, role, content, run_id, context_id, ephemeral)
         SELECT $1, $2, $3, $4, 'agent', $5, $6, r.context_id,
                coalesce((SELECT ephemeral FROM messages i WHERE i.id = r.input_message_id), u.private_mode)
         FROM runs r JOIN users u ON u.id = r.user_id WHERE r.id = $6
         RETURNING {MESSAGE_COLUMNS}"
    )))
    .bind(new_id())
    .bind(scope.tenant_id)
    .bind(run.conversation_id)
    .bind(scope.user_id)
    .bind(&content)
    .bind(run.id)
    .fetch_one(&mut *tx)
    .await
    .map_err(db_err)?;
    events::append(
        &mut tx,
        scope.tenant_id,
        run.id,
        None,
        EventType::MessageCreated,
        json!({ "message_id": message.id, "role": "agent", "content": content }),
    )
    .await?;
    if let Some(way) = bragnan_views::advised(&content) {
        crate::advice::keep(&mut tx, run.id, way).await?;
    }
    events::forget_written(&mut tx, run.id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(message)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles_are_first_line_and_bounded() {
        assert_eq!(title_from("\n  Plan my week \nmore"), "Plan my week");
        let long = "x".repeat(100);
        assert_eq!(title_from(&long).chars().count(), 81);
    }
}
