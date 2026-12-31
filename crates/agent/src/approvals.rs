//! Approval requests (ADR-0009). When the policy says "ask", the run parks in `waiting_user` and an
//! approval is created. The user's answer (API) re-queues the run; the loop then executes the call
//! or tells the model it was declined. Unanswered approvals expire after [`APPROVAL_TTL`], which
//! also re-queues the run so it can finish honestly instead of hanging.
//!
//! A new request also notifies the person (`approval.requested`, high priority), so it reaches
//! them on their devices when they are not watching; the notification is marked read once the
//! request is answered or expires.
//!
//! Similar calls of one turn ask together (ADR-0117): they share a batch, that one answer settles, and
//! the run goes on once none of them waits any more. An answer can cover the same kind of request for
//! longer ([`Remember`], [`grants`]).
//!
//! A service may also ask the person something in the middle of a call (ADR-0164). The question waits here
//! like an approval, and [`reply`] answers it; the call is then made again with the answer.

use bragnan_core::error::{Error, ErrorKind};
use bragnan_core::ids::new_id;
use bragnan_db::{Db, Scope, Tx, db_err, sqlx};
use bragnan_queue::{ClaimedJob, Handler, HandlerFuture, JobContext, JobError, NewJob, Queue};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::asks::{self, Asks};
use crate::autonomy;
use crate::grants::{self, Kind, Reach};
use crate::policy::{self, Decision, Origin, Rule};
use crate::protocol::{EventType, RunStatus};
use bragnan_mcp::modern::{self, Answers};

use crate::tools::{Risk, ServerAsks, Service, Shown, Tool, ToolCtx, ToolDef};
use crate::{RUN_QUEUE, events, runs};

pub const APPROVAL_TTL: Duration = Duration::hours(24);
pub const EXPIRE_JOB_KIND: &str = "agent.approval_expire";
/// Why an approval was asked beyond the tool's own rule: the request had read outside content
/// before an outgoing action (ADR-0039).
pub const OUTSIDE_CONTENT: &str = "outside_content";
/// The same, before opening an address that neither the person nor what was read gave (ADR-0109).
pub const UNKNOWN_ADDRESS: &str = "unknown_address";
/// It would send a private key, the key of a service or the number of a card (ADR-0196).
pub const SECRET: &str = "secret";
/// The request met a text made to steer the assistant (ADR-0196).
pub const TRAP: &str = "trap";
/// The second opinion found that it does not fit what was asked (ADR-0195).
pub const SECOND_OPINION: &str = "second_opinion";

/// A check that the person or their administrator wrote asks (ADR-0212).
pub const OWN_CHECK: &str = "own_check";
/// Such a check did not work: nobody knows what it would have said.
pub const OWN_CHECK_FAILED: &str = "own_check_failed";

/// Why an approval is asked beyond the tool's own rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reason {
    OutsideContent,
    /// Opening an address of this site.
    UnknownAddress(String),
    Secret(bragnan_core::redact::Leak),
    Trap,
    /// With the words of who looked at it; empty when nobody could.
    SecondOpinion(String),
    /// Its name, and the reason it gives.
    OwnCheck(String),
    /// Its name.
    OwnCheckFailed(String),
}

impl Reason {
    /// Whether the answer is for this very action, whatever its risk: the next one may be another matter.
    pub fn stands_alone(&self) -> bool {
        alone(self.as_str())
    }

    pub(crate) fn as_str(&self) -> &'static str {
        match self {
            Reason::OutsideContent => OUTSIDE_CONTENT,
            Reason::UnknownAddress(_) => UNKNOWN_ADDRESS,
            Reason::Secret(_) => SECRET,
            Reason::Trap => TRAP,
            Reason::SecondOpinion(_) => SECOND_OPINION,
            Reason::OwnCheck(_) => OWN_CHECK,
            Reason::OwnCheckFailed(_) => OWN_CHECK_FAILED,
        }
    }

    fn site(&self) -> Option<&str> {
        match self {
            Reason::UnknownAddress(site) => Some(site),
            _ => None,
        }
    }

    /// What goes with it on the card.
    fn detail(&self) -> Option<&str> {
        match self {
            Reason::Secret(leak) => Some(leak.as_str()),
            Reason::SecondOpinion(why) => Some(why.as_str()).filter(|w| !w.is_empty()),
            Reason::OwnCheck(said) | Reason::OwnCheckFailed(said) => Some(said),
            Reason::OutsideContent | Reason::UnknownAddress(_) | Reason::Trap => None,
        }
    }
}

pub(crate) fn alone(reason: &str) -> bool {
    matches!(
        reason,
        SECRET | TRAP | SECOND_OPINION | OWN_CHECK | OWN_CHECK_FAILED
    )
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct Approval {
    pub id: Uuid,
    pub run_id: Uuid,
    pub step_id: Uuid,
    pub tool: String,
    pub tool_call_id: String,
    pub risk: String,
    pub summary: String,
    /// What the card shows, one thing after the other; empty when `summary` says it all.
    pub shown: sqlx::types::Json<Vec<Shown>>,
    pub arguments: Value,
    pub status: String,
    pub remember: Option<String>,
    /// [`OUTSIDE_CONTENT`] or [`UNKNOWN_ADDRESS`] when asked because of outside content; [`SECRET`], [`TRAP`]
    /// or [`SECOND_OPINION`]; [`OWN_CHECK`] or [`OWN_CHECK_FAILED`]; `None` for the tool's own rule.
    pub reason: Option<String>,
    /// For [`SECRET`], what it would send (`private_key`, `key` or `card`); for [`SECOND_OPINION`], why, in
    /// the person's language; for a check that somebody wrote, its name and what it says.
    pub reason_detail: Option<String>,
    /// The site of the address to open, for [`UNKNOWN_ADDRESS`].
    pub site: Option<String>,
    /// The first of those asked at the same time; its own id when it is alone.
    pub batch_id: Uuid,
    /// The request keeps asking for addresses, and cannot search the web here.
    pub search_missing: bool,
    /// What a service asks, instead of an approval: answered by [`reply`].
    pub question: Option<sqlx::types::Json<Asks>>,
    /// The title of the tool when it was asked; absent for older ones.
    pub tool_title: Option<String>,
    /// The connected service the call goes to (ADR-0225).
    pub service_id: Option<Uuid>,
    pub service_name: Option<String>,
    /// Whether "always, everything of this service" covers this call.
    pub service_always: bool,
    /// The person wrote a message instead of answering ([`settle_by_words`]).
    pub in_words: bool,
    /// The automation that started the request, which asks again at each run (ADR-0268).
    pub automation_id: Option<Uuid>,
    pub automation_name: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    pub expires_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339::option")]
    pub decided_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

impl Approval {
    /// Whether the answer may count for longer than this call. A critical one asks every time, unless it goes to a
    /// service the person connected (ADR-0225). After a doubt it only says that no second look is needed: what the
    /// rules ask about is still asked.
    pub fn can_remember(&self) -> bool {
        if self.reason.as_deref() == Some(SECOND_OPINION) {
            return self.question.is_none();
        }
        (self.risk != Risk::Critical.as_str() || self.service_id.is_some())
            && self.question.is_none()
            && !self.reason.as_deref().is_some_and(alone)
    }

    /// What it has in common with others.
    pub fn kind(&self) -> Kind {
        match self.reason.as_deref() {
            Some(UNKNOWN_ADDRESS) => Kind::Addresses,
            Some(SECOND_OPINION) => Kind::Doubt(self.tool.clone()),
            _ => Kind::Tool(self.tool.clone()),
        }
    }
}

const COLUMNS: &str =
    "id, run_id, step_id, tool, tool_call_id, risk, summary, shown, arguments, status::text AS status,
     remember, reason, reason_detail, site, coalesce(batch_id, id) AS batch_id, search_missing, question,
     tool_title, service_id, service_name, service_always, in_words, expires_at, decided_at,
     created_at,
     (SELECT root.automation_id FROM runs r JOIN runs root ON root.id = coalesce(r.parent_run_id, r.id)
       WHERE r.id = run_id) AS automation_id,
     (SELECT au.name FROM runs r JOIN runs root ON root.id = coalesce(r.parent_run_id, r.id)
        JOIN automations au ON au.id = root.automation_id WHERE r.id = run_id) AS automation_name";

/// How long an approval answer counts for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Remember {
    /// This call only.
    Once,
    /// This site, for the rest of the request.
    Site,
    /// Everything of the same kind, for the rest of the request.
    Request,
    /// Everything of the same kind, for an hour.
    Hour,
    /// The same, for 24 hours.
    Day,
    /// Everything of the same kind, in every run of the automation that asks (ADR-0268).
    Automation,
    /// Everything of the same kind, in every automation, and not in the person's own requests.
    Automations,
    /// The same, until changed in My Bragnan → Permissions.
    Always,
}

/// How a call that the person accepted beforehand is written ([`crate::accept_all`]): nobody answers with it.
const CONVERSATION: &str = "conversation";

impl Remember {
    fn as_str(self) -> &'static str {
        match self {
            Remember::Once => "once",
            Remember::Site => "site",
            Remember::Request => "request",
            Remember::Hour => "hour",
            Remember::Day => "day",
            Remember::Automation => "automation",
            Remember::Automations => "automations",
            Remember::Always => "always",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        [
            Remember::Once,
            Remember::Site,
            Remember::Request,
            Remember::Hour,
            Remember::Day,
            Remember::Automation,
            Remember::Automations,
            Remember::Always,
        ]
        .into_iter()
        .find(|r| r.as_str() == s)
    }

    /// How far the answer goes beyond the calls it was asked about.
    fn reach(self, root: Uuid, automation: Option<Uuid>) -> Option<Reach> {
        let until = |hours| Some(OffsetDateTime::now_utc() + Duration::hours(hours));
        match self {
            Remember::Once | Remember::Site => None,
            Remember::Request => Some(Reach::Request(root)),
            Remember::Hour => Some(Reach::Everywhere(until(1))),
            Remember::Day => Some(Reach::Everywhere(until(24))),
            Remember::Automation => automation.map(Reach::Automation),
            Remember::Automations => automation.map(|_| Reach::Automations),
            Remember::Always => Some(Reach::Everywhere(None)),
        }
    }
}

/// What the person answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Answer {
    pub approve: bool,
    pub remember: Remember,
    /// The same answer for those asked at the same time.
    pub all: bool,
    /// Beyond this call, it is about everything of the connected service (ADR-0225).
    pub service: bool,
    /// Beyond this call, it is about whatever could be allowed one by one: for this request or an hour.
    pub everything: bool,
}

#[derive(Debug, Serialize, Deserialize)]
struct ExpireJob {
    approval_id: Uuid,
    tenant_id: Uuid,
    user_id: Uuid,
}

pub async fn for_call(tx: &mut Tx, run_id: Uuid, call_id: &str) -> Result<Option<Approval>, Error> {
    sqlx::query_as::<_, Approval>(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM approvals WHERE run_id = $1 AND tool_call_id = $2"
    )))
    .bind(run_id)
    .bind(call_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)
}

/// What the tool says of a call to the person who answers.
#[derive(Debug, Clone, Default)]
pub struct Said {
    /// The whole request in words, instead of the arguments.
    pub words: Option<String>,
    /// What it is about, by its name, instead of arguments that are identifiers.
    pub about: Option<String>,
    /// Written before the arguments (ADR-0052).
    pub note: Option<String>,
    /// Shown instead of the arguments.
    pub shown: Option<Vec<Shown>>,
    /// The connected service it goes to.
    pub service: Option<Service>,
}

impl Said {
    pub async fn by(tool: &dyn Tool, ctx: &ToolCtx, args: &Value) -> Self {
        let words = match tool.approval_words(ctx, args).await {
            Some(words) => Some(words),
            // Opening an address: the card has the action's name already, the address is what to read.
            None => tool
                .opens(&bragnan_core::redact::redact_json(args))
                .map(str::to_owned),
        };
        let service = tool.service();
        if words.is_some() {
            return Self {
                words,
                service,
                ..Self::default()
            };
        }
        let about = tool.approval_about(ctx, args).await;
        let note = match about {
            Some(_) => None,
            None => tool.approval_note(ctx, args).await,
        };
        let shown = match about {
            Some(_) => None,
            None => {
                tool.approval_shown(ctx, &bragnan_core::redact::redact_json(args))
                    .await
            }
        };
        Self {
            words,
            about,
            note,
            shown,
            service,
        }
    }
}

/// Longest text of the arguments on a card.
const SHOWN: usize = 600;

/// The arguments as a person reads them: one on each line with its name, a single one alone. A key among them
/// stays hidden: this text is also in the notification.
fn readable(args: &Value) -> String {
    fn value(v: &Value) -> String {
        match v {
            Value::String(s) => s.clone(),
            Value::Array(all) if all.iter().all(|v| !v.is_object() && !v.is_array()) => {
                all.iter().map(value).collect::<Vec<_>>().join(", ")
            }
            other => other.to_string(),
        }
    }
    let mut given: Vec<(&String, String)> = args
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(_, v)| !v.is_null())
        .map(|(name, v)| {
            (
                name,
                bragnan_core::redact::mask_secret_lines(&value(v)).into_owned(),
            )
        })
        .collect();
    // A long text comes last: what is cut is never whom it goes to.
    given.sort_by_key(|(_, v)| v.chars().count() > 120);
    let text = match given.as_slice() {
        [(_, one)] => one.clone(),
        several => several
            .iter()
            .map(|(name, v)| format!("{}: {v}", name.replace('_', " ")))
            .collect::<Vec<_>>()
            .join("\n"),
    };
    bounded(text)
}

fn bounded(text: String) -> String {
    cut(text, SHOWN)
}

fn cut(text: String, most: usize) -> String {
    if text.chars().count() > most {
        text.chars().take(most).collect::<String>() + "…"
    } else {
        text
    }
}

/// Longest text of one argument on a card, which scrolls.
const SHOWN_WHOLE: usize = 8000;

/// Arguments that hold a program.
const PROGRAMS: [&str; 4] = ["code", "script", "source", "program"];

/// What the card shows, for a client that lays it out: nothing when the tool has words of its own. The
/// long texts come last, and none is cut before it is very long: a person decides on what they can read.
pub fn shown(args: &Value, said: &Said) -> Vec<Shown> {
    if said.words.is_some() || said.about.is_some() {
        return Vec::new();
    }
    let redacted = bragnan_core::redact::redact_json(args);
    let mut out: Vec<Shown> = match &said.shown {
        Some(shown) => shown.clone(),
        None => {
            let language = redacted["language"].as_str().unwrap_or("text");
            redacted
                .as_object()
                .into_iter()
                .flatten()
                .filter(|(_, v)| !v.is_null())
                .map(|(name, v)| {
                    let mut s = Shown::value(name, v);
                    if s.code.is_none() && PROGRAMS.contains(&name.as_str()) {
                        s.code = Some(language.to_owned());
                    }
                    s
                })
                .collect()
        }
    };
    out.sort_by_key(|s| s.text.chars().count() > 120);
    if let Some(note) = &said.note {
        out.insert(0, Shown::text("note", note.clone()));
    }
    for s in &mut out {
        let text = bragnan_core::redact::mask_secret_lines(&s.text).into_owned();
        s.text = cut(text, SHOWN_WHOLE);
    }
    out
}

/// Readable description of a call for the approval card: the tool's own words when it has some,
/// else its title, then what it is about, or the arguments (redacted and bounded) and its note. The
/// clients that show the title themselves leave it out.
pub fn describe(def: &ToolDef, args: &Value, said: &Said) -> (String, Value) {
    let redacted = bragnan_core::redact::redact_json(args);
    let mask = |s: &str| bragnan_core::redact::mask_secret_lines(s).into_owned();
    if let Some(words) = &said.words {
        return (mask(words), redacted);
    }
    if let Some(about) = &said.about {
        return (format!("{}: {}", def.title, bounded(mask(about))), redacted);
    }
    let shown = match &said.shown {
        Some(parts) => bounded(
            parts
                .iter()
                .map(|s| format!("{}: {}", s.name.replace('_', " "), mask(&s.text)))
                .collect::<Vec<_>>()
                .join("\n"),
        ),
        None => readable(&redacted),
    };
    let apart = if shown.contains('\n') { "\n" } else { " " };
    let what = match &said.note {
        Some(note) if shown.is_empty() => format!(": {note}"),
        Some(note) => format!(": {note}\n{shown}"),
        None if shown.is_empty() => String::new(),
        None => format!(":{apart}{shown}"),
    };
    (format!("{}{what}", def.title), redacted)
}

/// A call to ask about.
pub struct Ask<'a> {
    pub step_id: Uuid,
    pub def: &'a ToolDef,
    pub call_id: &'a str,
    pub args: &'a Value,
    pub reason: Option<&'a Reason>,
    pub said: &'a Said,
}

/// Addresses a request asks for, one after the other, before the card proposes to turn the web search on.
const ADDRESSES_WITHOUT_SEARCH: i64 = 3;

/// Asks about calls of the same kind at once: one card, one notification. `can_search`: whether the
/// request has a way to search the web.
pub async fn request_all(
    tx: &mut Tx,
    scope: Scope,
    run_id: Uuid,
    asks: &[Ask<'_>],
    can_search: bool,
) -> Result<Vec<Approval>, Error> {
    let mut made: Vec<Approval> = Vec::with_capacity(asks.len());
    for ask in asks {
        let batch = made.first().map(|a| a.id);
        made.push(request(tx, scope, run_id, ask, batch, can_search).await?);
    }
    Ok(made)
}

/// Writes that a call was accepted beforehand (ADR-0283): the same trace as an answer, and nobody is told.
pub(crate) async fn accept(tx: &mut Tx, scope: Scope, run_id: Uuid, ask: &Ask<'_>) -> Result<(), Error> {
    let made = insert(tx, scope, run_id, ask, None, false).await?;
    sqlx::query("UPDATE approvals SET status = 'approved', remember = $2, decided_at = now() WHERE id = $1")
        .bind(made.id)
        .bind(CONVERSATION)
        .execute(&mut **tx)
        .await
        .map(|_| ())
        .map_err(db_err)
}

/// The same for one that was asked about before the person accepted everything. `false`: it was answered meanwhile.
pub(crate) async fn accept_asked(tx: &mut Tx, scope: Scope, id: Uuid) -> Result<bool, Error> {
    let settled: Option<Approval> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "UPDATE approvals SET status = 'approved', remember = $2, decided_at = now()
          WHERE id = $1 AND status = 'pending' RETURNING {COLUMNS}"
    )))
    .bind(id)
    .bind(CONVERSATION)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?;
    let Some(a) = settled else { return Ok(false) };
    requeue(tx, scope, &a, "approved").await?;
    settle_notification(tx, &a).await?;
    Ok(true)
}

/// Creates the approval request for a call, emits `approval.requested` and schedules its expiry.
async fn request(
    tx: &mut Tx,
    scope: Scope,
    run_id: Uuid,
    ask: &Ask<'_>,
    batch: Option<Uuid>,
    can_search: bool,
) -> Result<Approval, Error> {
    let Ask {
        step_id,
        def,
        reason,
        said,
        ..
    } = *ask;
    let site = reason.and_then(Reason::site);
    let search_missing = !can_search
        && site.is_some()
        && 1 + sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM approvals WHERE run_id = $1 AND reason = 'unknown_address'",
        )
        .bind(run_id)
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)?
            >= ADDRESSES_WITHOUT_SEARCH;
    let approval = insert(tx, scope, run_id, ask, batch, search_missing).await?;
    let service = said
        .service
        .as_ref()
        .map(|s| json!({ "name": s.name, "always": !s.destroys }));
    events::append(
        tx,
        scope.tenant_id,
        run_id,
        Some(step_id),
        EventType::ApprovalRequested,
        json!({ "approval_id": approval.id, "tool": def.name, "service": service, "title": def.title, "risk": def.risk.as_str(),
                "summary": approval.summary, "expires_at": approval.expires_at.unix_timestamp(),
                "can_remember": approval.can_remember(), "reason": approval.reason,
                "reason_detail": approval.reason_detail, "site": site,
                "batch_id": approval.batch_id, "search_missing": search_missing, "shown": approval.shown,
                "automation": approval.automation_name }),
    )
    .await?;
    if batch.is_none() {
        notify_pending(tx, scope, &approval, def.title).await?;
    }
    expire_later(tx, scope, &approval).await?;
    Ok(approval)
}

async fn insert(
    tx: &mut Tx,
    scope: Scope,
    run_id: Uuid,
    ask: &Ask<'_>,
    batch: Option<Uuid>,
    search_missing: bool,
) -> Result<Approval, Error> {
    let Ask {
        step_id,
        def,
        call_id,
        args,
        reason,
        said,
    } = *ask;
    let (summary, arguments) = describe(def, args, said);
    let shown = shown(args, said);
    let id = new_id();
    sqlx::query_as::<_, Approval>(sqlx::AssertSqlSafe(format!(
        "INSERT INTO approvals (id, tenant_id, user_id, run_id, step_id, tool, tool_call_id, risk, summary, arguments, expires_at, reason, site, batch_id, search_missing, shown, reason_detail,
                                service_id, service_name, service_always, tool_title)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, $18, left($19, 200), $20, left($21, 300))
         RETURNING {COLUMNS}"
    )))
    .bind(id)
    .bind(scope.tenant_id)
    .bind(scope.user_id)
    .bind(run_id)
    .bind(step_id)
    .bind(def.name)
    .bind(call_id)
    .bind(def.risk.as_str())
    .bind(&summary)
    .bind(&arguments)
    .bind(OffsetDateTime::now_utc() + APPROVAL_TTL)
    .bind(reason.map(Reason::as_str))
    .bind(reason.and_then(Reason::site))
    .bind(batch.unwrap_or(id))
    .bind(search_missing)
    .bind(sqlx::types::Json(&shown))
    .bind(reason.and_then(Reason::detail))
    .bind(said.service.as_ref().map(|s| s.id))
    .bind(said.service.as_ref().map(|s| &s.name))
    .bind(said.service.as_ref().is_some_and(|s| !s.destroys))
    .bind(def.title)
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)
}

/// Lets the run finish by itself if nobody answers.
async fn expire_later(tx: &mut Tx, scope: Scope, approval: &Approval) -> Result<(), Error> {
    let job = NewJob::new(
        RUN_QUEUE,
        EXPIRE_JOB_KIND,
        serde_json::to_value(ExpireJob {
            approval_id: approval.id,
            tenant_id: scope.tenant_id,
            user_id: scope.user_id,
        })
        .map_err(Error::internal)?,
    )
    .tenant(scope.tenant_id)
    .run_at(approval.expires_at)
    .idempotency_key(format!("approval-expire:{}", approval.id));
    Queue::enqueue_in(tx, job).await?;
    Ok(())
}

// ── Questions of a service ─────────────────────────────────────────────────────────────────────

/// Times a service may ask something during one call.
pub const MAX_ROUNDS: usize = 5;

/// What a service asked during a call so far.
#[derive(Debug, PartialEq)]
pub enum Asked {
    Nothing,
    Waiting,
    /// The last answer, and how many times it asked.
    Answered(Answers, usize),
    Declined,
    /// They wrote a message instead ([`settle_by_words`]).
    Words,
    Expired,
}

fn question_id(call_id: &str, round: usize) -> String {
    format!("{call_id}#q{round}")
}

type LastQuestion = (String, Option<Value>, Option<String>, bool);

/// Where the questions of a call are.
pub async fn asked(tx: &mut Tx, run_id: Uuid, call_id: &str) -> Result<Asked, Error> {
    let rows: Vec<LastQuestion> = sqlx::query_as(
        "SELECT status::text, reply, server_state, in_words FROM approvals
          WHERE run_id = $1 AND question IS NOT NULL AND starts_with(tool_call_id, $2)
          ORDER BY created_at DESC, id DESC",
    )
    .bind(run_id)
    .bind(format!("{call_id}#q"))
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    let rounds = rows.len();
    let Some((status, reply, state, in_words)) = rows.into_iter().next() else {
        return Ok(Asked::Nothing);
    };
    Ok(match (status.as_str(), reply) {
        ("pending", _) => Asked::Waiting,
        ("approved", Some(Value::Object(responses))) => Asked::Answered(Answers { responses, state }, rounds),
        // Its answer was used and forgotten already: the call starts over.
        ("approved", _) => Asked::Nothing,
        ("denied", _) if in_words => Asked::Words,
        ("denied", _) => Asked::Declined,
        _ => Asked::Expired,
    })
}

/// Asks the person what a service wants to know during a call. `round`: from 1.
pub async fn question(
    tx: &mut Tx,
    scope: Scope,
    run_id: Uuid,
    step_id: Uuid,
    def: &ToolDef,
    (call_id, round): (&str, usize),
    wants: &ServerAsks,
) -> Result<Approval, Error> {
    let said: Vec<String> = wants
        .asks
        .questions
        .iter()
        .map(|q| match &q.url {
            Some(url) => format!("{} ({url})", q.message),
            None => q.message.clone(),
        })
        .collect();
    let summary = match &wants.asks.phone {
        Some(phone) => phone.why.clone(),
        None => format!("{}: {}", wants.asks.server, said.join("\n")),
    };
    let summary = cut(summary, 1900);
    let id = new_id();
    let approval = sqlx::query_as::<_, Approval>(sqlx::AssertSqlSafe(format!(
        "INSERT INTO approvals (id, tenant_id, user_id, run_id, step_id, tool, tool_call_id, risk, summary, expires_at, batch_id, question, server_state, tool_title)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $1, $11, $12, left($13, 300)) RETURNING {COLUMNS}"
    )))
    .bind(id)
    .bind(scope.tenant_id)
    .bind(scope.user_id)
    .bind(run_id)
    .bind(step_id)
    .bind(def.name)
    .bind(question_id(call_id, round))
    .bind(def.risk.as_str())
    .bind(&summary)
    .bind(OffsetDateTime::now_utc() + APPROVAL_TTL)
    .bind(sqlx::types::Json(&wants.asks))
    .bind(&wants.state)
    .bind(def.title)
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)?;
    events::append(
        tx,
        scope.tenant_id,
        run_id,
        Some(step_id),
        EventType::ApprovalRequested,
        json!({ "approval_id": approval.id, "tool": def.name, "title": def.title, "risk": def.risk.as_str(),
                "summary": summary, "expires_at": approval.expires_at.unix_timestamp(), "can_remember": false,
                "reason": null, "site": null, "batch_id": approval.batch_id, "search_missing": false,
                "shown": [], "question": wants.asks }),
    )
    .await?;
    notify_pending(tx, scope, &approval, def.title).await?;
    expire_later(tx, scope, &approval).await?;
    Ok(approval)
}

/// The person's answer to what a service asked: for each question, by its key, the values of its fields.
/// Saying no is [`answer`], as for an approval.
pub async fn reply(db: &Db, scope: Scope, id: Uuid, given: &Value) -> Result<Approval, Error> {
    let mut tx = db.scoped(scope).await?;
    let current = waiting(&mut tx, id).await?;
    let Some(asks) = &current.question else {
        return Err(Error::field("reply", "invalid"));
    };
    let responses = match &asks.0.phone {
        Some(phone) => asks::given(&phone.want, given),
        None => modern::accepted(&asks.0.questions, given),
    }
    .map_err(|(field, code)| Error::field(&field, code))?;
    let settled = sqlx::query_as::<_, Approval>(sqlx::AssertSqlSafe(format!(
        "UPDATE approvals SET status = 'approved', remember = 'once', decided_at = now(), reply = $2
          WHERE id = $1 RETURNING {COLUMNS}"
    )))
    .bind(id)
    .bind(Value::Object(responses))
    .fetch_one(&mut *tx)
    .await
    .map_err(db_err)?;
    requeue(&mut tx, scope, &settled, "approved").await?;
    settle_notification(&mut tx, &settled).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(settled)
}

/// Forgets what was answered during a call that ended.
pub async fn forget_replies(tx: &mut Tx, step_id: Uuid) -> Result<(), Error> {
    sqlx::query(
        "UPDATE approvals SET reply = NULL, server_state = NULL
          WHERE step_id = $1 AND question IS NOT NULL AND status <> 'pending'",
    )
    .bind(step_id)
    .execute(&mut **tx)
    .await
    .map(|_| ())
    .map_err(db_err)
}

/// Tells the person that a request waits for them, in their language.
async fn notify_pending(tx: &mut Tx, scope: Scope, a: &Approval, action: &str) -> Result<(), Error> {
    let locale: String = sqlx::query_scalar("SELECT locale FROM users WHERE id = $1")
        .bind(scope.user_id)
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)?;
    let t = bragnan_notify::text::texts(&locale);
    bragnan_notify::notify(
        tx,
        bragnan_notify::New {
            user_id: scope.user_id,
            kind: "approval.requested",
            title: match &a.question {
                Some(asks) if asks.0.phone.is_some() => t.phone_title.into(),
                Some(asks) => bragnan_notify::text::fill(t.question_title, &[("name", &asks.0.server)]),
                None => match &a.automation_name {
                    Some(name) => {
                        bragnan_notify::text::fill(t.approval_automation_title, &[("automation", name)])
                    }
                    None => t.approval_title.into(),
                },
            },
            body: Some(match &a.question {
                Some(sqlx::types::Json(Asks {
                    phone: Some(phone), ..
                })) => phone.why.clone(),
                Some(asks) => asks
                    .0
                    .questions
                    .first()
                    .map_or_else(String::new, |q| q.message.clone()),
                None => {
                    let body = match a.automation_name {
                        Some(_) => t.approval_automation_body,
                        None => t.approval_body,
                    };
                    bragnan_notify::text::fill(body, &[("action", action)])
                }
            }),
            subject: json!({ "kind": "approval", "id": a.id, "run_id": a.run_id }),
            priority: bragnan_notify::Priority::High,
            group_key: Some("approval.requested".into()),
            dedup_key: Some(format!("approval:{}", a.batch_id)),
        },
    )
    .await?;
    Ok(())
}

/// The request was answered or expired: its notification is read, unless others of its batch wait.
async fn settle_notification(tx: &mut Tx, a: &Approval) -> Result<(), Error> {
    let others: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM approvals WHERE batch_id = $1 AND status = 'pending')",
    )
    .bind(a.batch_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)?;
    if others {
        return Ok(());
    }
    bragnan_notify::follow::settled(tx, &format!("approval:{}", a.batch_id)).await
}

/// What waits for an answer, the last questions first; those asked together, in the order of the calls.
pub async fn list_pending(tx: &mut Tx) -> Result<Vec<Approval>, Error> {
    sqlx::query_as::<_, Approval>(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM approvals WHERE status = 'pending' AND expires_at > now()
          ORDER BY created_at DESC, id LIMIT 100"
    )))
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

/// Worker: parks a run until its approvals are answered. An answer may have come between the question and
/// this moment, when nothing was parked yet to wake up, and so may a stop: the run then goes straight back
/// to the queue.
pub async fn wait(db: &Db, scope: Scope, run_id: Uuid) -> Result<(), Error> {
    let mut tx = db.scoped(scope).await?;
    // The same lock as `requeue`: an answer is either seen here, or sees the run parked.
    let stopped: bool = sqlx::query_scalar("SELECT cancel_requested FROM runs WHERE id = $1 FOR UPDATE")
        .bind(run_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(db_err)?;
    let waits = !stopped && pending(&mut tx, run_id).await?;
    let status = if waits {
        RunStatus::WaitingUser
    } else {
        RunStatus::Queued
    };
    runs::set_status(&mut tx, scope, run_id, status, json!({ "reason": "approval" })).await?;
    if !waits {
        runs::enqueue(
            &mut tx,
            scope,
            run_id,
            &format!("run:{run_id}:answered:{}", new_id()),
        )
        .await?;
    }
    tx.commit().await.map_err(db_err)
}

/// Whether a question of the run has no answer yet.
async fn pending(tx: &mut Tx, run_id: Uuid) -> Result<bool, Error> {
    sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM approvals WHERE run_id = $1 AND status = 'pending')")
        .bind(run_id)
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)
}

/// Says that a request was answered, and moves its parked run back to the queue once nothing else waits
/// for the person.
async fn requeue(tx: &mut Tx, scope: Scope, a: &Approval, status: &str) -> Result<(), Error> {
    events::append(
        tx,
        scope.tenant_id,
        a.run_id,
        Some(a.step_id),
        EventType::ApprovalResolved,
        json!({ "approval_id": a.id, "status": status }),
    )
    .await?;
    let run_status: String = sqlx::query_scalar("SELECT status::text FROM runs WHERE id = $1 FOR UPDATE")
        .bind(a.run_id)
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)?;
    let others = pending(tx, a.run_id).await?;
    if !others && run_status == RunStatus::WaitingUser.as_str() {
        runs::set_status(tx, scope, a.run_id, RunStatus::Queued, json!({})).await?;
        runs::enqueue(
            tx,
            scope,
            a.run_id,
            &format!("run:{}:approval:{}", a.run_id, a.id),
        )
        .await?;
    }
    Ok(())
}

/// Locks what waits for the person in a request, before the request itself: the order of [`answer`].
pub async fn hold(tx: &mut Tx, run_id: Uuid) -> Result<(), Error> {
    sqlx::query(
        "SELECT 1 FROM approvals WHERE run_id = $1 AND status = 'pending' ORDER BY created_at, id FOR UPDATE",
    )
    .bind(run_id)
    .execute(&mut **tx)
    .await
    .map(|_| ())
    .map_err(db_err)
}

/// The person wrote a message while a request waited for them (ADR-0241): what waits is not done, and the request goes
/// on with what they wrote. Words never allow anything, whatever they say. The browser they were handed is the
/// assistant's again: that allows nothing either.
pub async fn settle_by_words(tx: &mut Tx, scope: Scope, run_id: Uuid) -> Result<(), Error> {
    let settled: Vec<Approval> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "UPDATE approvals SET status = (CASE WHEN tool = $2 THEN 'approved' ELSE 'denied' END)::approval_status,
                remember = 'once', decided_at = now(), in_words = true
          WHERE run_id = $1 AND status = 'pending' RETURNING {COLUMNS}"
    )))
    .bind(run_id)
    .bind(crate::tools::browser::HANDOVER)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    for a in &settled {
        requeue(tx, scope, a, &a.status).await?;
        settle_notification(tx, a).await?;
    }
    Ok(())
}

/// Whether the person wrote a message instead of saying that they are done with a call.
pub async fn in_words(db: &Db, scope: Scope, step_id: Uuid) -> Result<bool, Error> {
    let mut tx = db.scoped(scope).await?;
    let said =
        sqlx::query_scalar("SELECT coalesce(bool_or(in_words), false) FROM approvals WHERE step_id = $1")
            .bind(step_id)
            .fetch_one(&mut *tx)
            .await
            .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    Ok(said)
}

/// The user's answer to one call. See [`answer`].
pub async fn decide(
    db: &Db,
    scope: Scope,
    id: Uuid,
    approve: bool,
    remember: Remember,
    def: Option<&ToolDef>,
) -> Result<Approval, Error> {
    let said = Answer {
        approve,
        remember,
        all: false,
        service: false,
        everything: false,
    };
    answer(db, scope, id, said, def).await
}

/// The one to answer, locked. Refused when it was answered already, or too late.
async fn waiting(tx: &mut Tx, id: Uuid) -> Result<Approval, Error> {
    let current = sqlx::query_as::<_, Approval>(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM approvals WHERE id = $1 FOR UPDATE"
    )))
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?
    .ok_or_else(Error::not_found)?;
    if current.status != "pending" {
        return Err(Error::new(
            ErrorKind::Conflict,
            "This request was already answered.",
        ));
    }
    if current.expires_at <= OffsetDateTime::now_utc() {
        return Err(Error::new(ErrorKind::Conflict, "This request has expired."));
    }
    Ok(current)
}

/// Beyond a request and a time: what a service says destroys something is then allowed by itself.
fn for_good(remember: Remember) -> bool {
    matches!(
        remember,
        Remember::Always | Remember::Automation | Remember::Automations
    )
}

/// Whether `r` is a run of the automation that `$14` names, or of any with `$15`, or a helper of one.
const SAME: &str = "EXISTS (SELECT 1 FROM runs root
     WHERE root.id = coalesce(r.parent_run_id, r.id) AND root.automation_id IS NOT NULL
       AND ($15 OR root.automation_id = $14))";

/// The user's answer. Only the user can call this (API, user session); never a tool. It also settles
/// the other requests it covers: those asked at the same time, those of a kind it allows for longer.
/// `def`: the tool, when it still exists; "always" writes no rule without it.
pub async fn answer(
    db: &Db,
    scope: Scope,
    id: Uuid,
    said: Answer,
    def: Option<&ToolDef>,
) -> Result<Approval, Error> {
    let mut tx = db.scoped(scope).await?;
    let current = waiting(&mut tx, id).await?;
    // A question is not answered by a yes.
    if said.approve && current.question.is_some() {
        return Err(Error::field("reply", "required"));
    }
    let remember = if said.approve {
        said.remember
    } else {
        Remember::Once
    };
    if remember != Remember::Once && !current.can_remember() {
        return Err(Error::field("remember", "critical_requires_approval"));
    }
    if remember == Remember::Site && current.site.is_none() {
        return Err(Error::field("remember", "invalid"));
    }
    if matches!(remember, Remember::Automation | Remember::Automations) && current.automation_id.is_none() {
        return Err(Error::field("remember", "no_automation"));
    }
    if said.everything && (said.service || !matches!(remember, Remember::Request | Remember::Hour)) {
        return Err(Error::field("everything", "invalid"));
    }
    // Everything of its service, for longer than this call.
    let whole = current.service_id.filter(|_| said.service);
    if said.service && remember != Remember::Once {
        // After a doubt, the question is not whether the service is allowed.
        if whole.is_none() || remember == Remember::Site || matches!(current.kind(), Kind::Doubt(_)) {
            return Err(Error::field("service", "invalid"));
        }
        // What the service says destroys something is allowed by itself.
        if for_good(remember) && !current.service_always {
            return Err(Error::field("service", "destroys"));
        }
    }
    let root: Uuid = sqlx::query_scalar("SELECT coalesce(parent_run_id, id) FROM runs WHERE id = $1")
        .bind(current.run_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(db_err)?;
    let reach = remember.reach(root, current.automation_id);
    match (reach, whole) {
        (Some(reach), Some(service)) => {
            grants::give(&mut tx, scope, &Kind::Service(service), None, reach).await?;
        }
        (Some(reach), None) if said.everything => {
            grants::give(&mut tx, scope, &Kind::Everything, None, reach).await?;
        }
        (Some(reach), None) => allow(&mut tx, scope, &current, reach, def).await?,
        (None, _) => {}
    }
    let others: Vec<Approval> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM approvals a
          WHERE status = 'pending' AND expires_at > now() AND id <> $1 AND question IS NULL
            AND (risk <> 'critical' OR service_id IS NOT NULL)
            AND (($2 AND batch_id = $3)
                 OR ($4 AND reason IS NOT DISTINCT FROM $5 AND ($5 IS NOT DISTINCT FROM $6 OR tool = $7)
                     AND ($8 OR EXISTS (SELECT 1 FROM runs r
                                         WHERE r.id = a.run_id AND ($9 IN (r.id, r.parent_run_id) OR {SAME}))))
                 OR (run_id = $10 AND site = $11)
                 OR ($4 AND service_id = $12 AND coalesce(reason, 'outside_content') = 'outside_content'
                     AND (service_always OR NOT $13)
                     AND ($8 OR EXISTS (SELECT 1 FROM runs r
                                         WHERE r.id = a.run_id AND ($9 IN (r.id, r.parent_run_id) OR {SAME})))
                     AND NOT EXISTS (SELECT 1 FROM tool_policies p
                                      WHERE p.tool = a.tool AND p.decision = 'ask' AND p.revoked_at IS NULL)))
          ORDER BY created_at, id FOR UPDATE"
    )))
    .bind(id)
    .bind(said.all)
    .bind(current.batch_id)
    .bind(reach.is_some())
    .bind(current.reason.as_deref())
    .bind(UNKNOWN_ADDRESS)
    .bind(&current.tool)
    .bind(matches!(reach, Some(Reach::Everywhere(_))))
    .bind(root)
    .bind(current.run_id)
    .bind(current.site.as_deref().filter(|_| remember == Remember::Site))
    .bind(whole)
    .bind(for_good(remember))
    .bind(current.automation_id.filter(|_| remember == Remember::Automation))
    .bind(remember == Remember::Automations)
    .fetch_all(&mut *tx)
    .await
    .map_err(db_err)?;

    let status = if said.approve { "approved" } else { "denied" };
    let ids: Vec<Uuid> = std::iter::once(id).chain(others.iter().map(|a| a.id)).collect();
    // All at once: a run goes on when the last of its requests is settled.
    let settled: Vec<Approval> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "UPDATE approvals SET status = $2::approval_status, remember = $3, decided_at = now()
         WHERE id = ANY ($1) RETURNING {COLUMNS}"
    )))
    .bind(&ids)
    .bind(status)
    .bind(remember.as_str())
    .fetch_all(&mut *tx)
    .await
    .map_err(db_err)?;
    let mut answered = None;
    for id in ids {
        let Some(a) = settled.iter().find(|a| a.id == id) else {
            continue;
        };
        requeue(&mut tx, scope, a, status).await?;
        settle_notification(&mut tx, a).await?;
        answered.get_or_insert_with(|| a.clone());
    }
    tx.commit().await.map_err(db_err)?;
    answered.ok_or_else(Error::not_found)
}

/// Keeps that the person allowed what `a` has in common with others.
async fn allow(
    tx: &mut Tx,
    scope: Scope,
    a: &Approval,
    reach: Reach,
    def: Option<&ToolDef>,
) -> Result<(), Error> {
    // The tool runs already: only the second look goes.
    if let kind @ Kind::Doubt(_) = a.kind() {
        return grants::give(tx, scope, &kind, a.tool_title.as_deref(), reach).await;
    }
    // Whether the tool would ask by its own rule, whatever the request read.
    let by_rule = match def {
        Some(def) => {
            let autonomy = autonomy::mine(tx).await?;
            let stake = autonomy::stake(def, Some(&a.arguments));
            let rule = policy::active_rule(tx, def.name).await?;
            policy::effective(rule, def, stake, &autonomy) == Decision::Ask
        }
        None => false,
    };
    // For good, the rule is on the tool itself, where Permissions shows it. A removed tool gets none.
    // Nor does what asks every time (ADR-0225): the grant alone says it.
    if let (Some(def), true, Reach::Everywhere(None)) =
        (def.filter(|_| a.risk != Risk::Critical.as_str()), by_rule, reach)
    {
        policy::set(tx, scope, def, Rule::Allow, Origin::Approval, None).await?;
        if a.reason.is_none() {
            return Ok(());
        }
    } else if by_rule && a.kind() == Kind::Addresses {
        grants::give(
            tx,
            scope,
            &Kind::Tool(a.tool.clone()),
            a.tool_title.as_deref(),
            reach,
        )
        .await?;
    }
    // A tool of a service is not among those `def` is looked for in, and is there all the same.
    if def.is_none() && a.service_id.is_none() && a.reason.is_none() && !matches!(reach, Reach::Request(_)) {
        return Ok(());
    }
    let title = a.tool_title.as_deref().filter(|_| a.kind() != Kind::Addresses);
    grants::give(tx, scope, &a.kind(), title, reach).await
}

/// Expires an unanswered approval and lets its run finish (`agent.approval_expire`).
pub struct ExpireApprovals;

impl Handler for ExpireApprovals {
    fn kind(&self) -> &'static str {
        EXPIRE_JOB_KIND
    }

    fn handle(&self, job: ClaimedJob, ctx: JobContext) -> HandlerFuture {
        Box::pin(async move {
            let p: ExpireJob = serde_json::from_value(job.payload.clone())
                .map_err(|e| JobError::Permanent(format!("invalid approval expiry payload: {e}")))?;
            let scope = Scope {
                tenant_id: p.tenant_id,
                user_id: p.user_id,
            };
            let mut tx = ctx
                .db()
                .scoped(scope)
                .await
                .map_err(|e| JobError::Retryable(e.message))?;
            let expired = sqlx::query_as::<_, Approval>(sqlx::AssertSqlSafe(format!(
                "UPDATE approvals SET status = 'expired', decided_at = now()
                 WHERE id = $1 AND status = 'pending' AND expires_at <= now() RETURNING {COLUMNS}"
            )))
            .bind(p.approval_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|e| JobError::Retryable(e.to_string()))?;
            if let Some(a) = expired {
                requeue(&mut tx, scope, &a, "expired")
                    .await
                    .map_err(|e| JobError::Retryable(e.message))?;
                settle_notification(&mut tx, &a)
                    .await
                    .map_err(|e| JobError::Retryable(e.message))?;
            }
            tx.commit()
                .await
                .map_err(|e| JobError::Retryable(e.to_string()))?;
            Ok(())
        })
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::tools::Effect;

    fn def() -> ToolDef {
        ToolDef {
            name: "send_email",
            title: "Send an email",
            description: "",
            parameters: json!({}),
            effect: Effect::External,
            risk: Risk::Critical,
            timeout: std::time::Duration::from_secs(1),
            internal: false,
            core: false,
        }
    }

    #[test]
    fn a_card_is_written_for_a_person() {
        let said = |said: Said, args: Value| describe(&def(), &args, &said).0;
        let args =
            json!({ "to": ["ada@example.test", "bob@example.test"], "reply_to": null, "send_at": "9:00" });
        assert_eq!(
            said(Said::default(), args.clone()),
            "Send an email:\nsend at: 9:00\nto: ada@example.test, bob@example.test"
        );
        assert_eq!(
            said(Said::default(), json!({ "to": "ada" })),
            "Send an email: ada"
        );
        assert_eq!(said(Said::default(), json!({})), "Send an email");
        let note = Said {
            note: Some("From work".into()),
            ..Said::default()
        };
        assert_eq!(
            said(note, json!({ "to": "ada" })),
            "Send an email: From work\nada"
        );
        let about = Said {
            about: Some("The draft to Ada".into()),
            ..Said::default()
        };
        assert_eq!(said(about, args), "Send an email: The draft to Ada");
        let long = said(Said::default(), json!({ "body": "x".repeat(5000), "to": "ada" }));
        assert!(long.starts_with("Send an email:\nto: ada\nbody: xxx"), "{long}");
        assert!(long.chars().count() < SHOWN + 30 && long.ends_with('…'));
    }

    #[test]
    fn a_card_shows_one_thing_after_the_other() {
        let args = json!({ "body": { "content": "hi" }, "to": ["ada", "bob"], "cc": null,
                           "code": "print(1)", "language": "python", "raw": "[{\"a\":1}]" });
        let all = shown(&args, &Said::default());
        let of = |name: &str| all.iter().find(|s| s.name == name).unwrap();
        assert_eq!(all.len(), 5, "{all:?}");
        assert_eq!((of("to").text.as_str(), &of("to").code), ("ada, bob", &None));
        assert_eq!(of("body").text, "{\n  \"content\": \"hi\"\n}");
        assert_eq!(of("body").code.as_deref(), Some("json"));
        assert_eq!(of("raw").code.as_deref(), Some("json"));
        assert_eq!(of("code").code.as_deref(), Some("python"));

        // Read before the arguments; a long one is last, and readable to its end.
        let said = Said {
            note: Some("From work".into()),
            ..Said::default()
        };
        let long = shown(&json!({ "a": "x".repeat(3000), "b": "short" }), &said);
        let names: Vec<_> = long.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["note", "b", "a"]);
        assert_eq!(long[2].text.len(), 3000);

        // A tool with its own words needs nothing else.
        let words = Said {
            words: Some("Do it".into()),
            ..Said::default()
        };
        assert!(shown(&args, &words).is_empty());
    }
}
