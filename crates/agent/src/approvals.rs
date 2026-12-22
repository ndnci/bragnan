//! Approval requests (ADR-0009). When the policy says "ask", the run parks in `waiting_user` and an
//! approval is created. The user's answer (API) re-queues the run; the loop then executes the call
//! or tells the model it was declined. Unanswered approvals expire after [`APPROVAL_TTL`], which
//! also re-queues the run so it can finish honestly instead of hanging.
//!
//! A new request also notifies the person (`approval.requested`, high priority), so it reaches
//! them on their devices when they are not watching; the notification is marked read once the
//! request is answered or expires.

use bragnan_core::error::{Error, ErrorKind};
use bragnan_core::ids::new_id;
use bragnan_db::{Db, Scope, Tx, db_err, sqlx};
use bragnan_queue::{ClaimedJob, Handler, HandlerFuture, JobContext, JobError, NewJob, Queue};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::policy::{self, Origin, Rule};
use crate::protocol::{EventType, RunStatus};
use crate::tools::{Risk, Tool, ToolCtx, ToolDef};
use crate::{RUN_QUEUE, events, runs};

pub const APPROVAL_TTL: Duration = Duration::hours(24);
pub const EXPIRE_JOB_KIND: &str = "agent.approval_expire";
/// Why an approval was asked beyond the tool's own rule: the request had read outside content
/// before an outgoing action (ADR-0039).
pub const OUTSIDE_CONTENT: &str = "outside_content";
/// The same, before opening an address that neither the person nor what was read gave (ADR-0109).
pub const UNKNOWN_ADDRESS: &str = "unknown_address";

/// Why an approval is asked beyond the tool's own rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reason {
    OutsideContent,
    /// Opening an address of this site.
    UnknownAddress(String),
}

impl Reason {
    fn as_str(&self) -> &'static str {
        match self {
            Reason::OutsideContent => OUTSIDE_CONTENT,
            Reason::UnknownAddress(_) => UNKNOWN_ADDRESS,
        }
    }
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
    pub arguments: Value,
    pub status: String,
    pub remember: Option<String>,
    /// [`OUTSIDE_CONTENT`] or [`UNKNOWN_ADDRESS`] when asked because of outside content; `None` for the
    /// tool's own rule.
    pub reason: Option<String>,
    /// The site of the address to open, for [`UNKNOWN_ADDRESS`].
    pub site: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    pub expires_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339::option")]
    pub decided_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

impl Approval {
    /// Whether the answer may become a rule for the action. A critical one asks every time; one asked
    /// because of what the request read would ask again whatever the rule.
    pub fn can_remember(&self) -> bool {
        self.risk != Risk::Critical.as_str() && self.reason.is_none()
    }
}

const COLUMNS: &str =
    "id, run_id, step_id, tool, tool_call_id, risk, summary, arguments, status::text AS status,
     remember, reason, site, expires_at, decided_at, created_at";

/// How long an approval answer counts for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Remember {
    /// This call only.
    Once,
    /// This site, for the rest of the request.
    Site,
    /// Allow this tool without asking for 24 hours.
    Day,
    /// Allow this tool without asking until changed in My Bragnan → Permissions.
    Always,
}

impl Remember {
    fn as_str(self) -> &'static str {
        match self {
            Remember::Once => "once",
            Remember::Site => "site",
            Remember::Day => "day",
            Remember::Always => "always",
        }
    }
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
    /// Written after the arguments (ADR-0052).
    pub note: Option<String>,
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
        let note = match words {
            Some(_) => None,
            None => tool.approval_note(ctx, args).await,
        };
        Self { words, note }
    }
}

/// Readable description of a call for the approval card: the tool's own words when it has some,
/// else its title, the arguments (redacted and bounded) and its note.
pub fn describe(def: &ToolDef, args: &Value, said: &Said) -> (String, Value) {
    let redacted = bragnan_core::redact::redact_json(args);
    if let Some(words) = &said.words {
        return (
            bragnan_core::redact::mask_secret_lines(words).into_owned(),
            redacted,
        );
    }
    let mut shown = redacted.to_string();
    if shown.chars().count() > 600 {
        shown = shown.chars().take(600).collect::<String>() + "…";
    }
    let note = said.note.as_ref().map(|n| format!(" — {n}")).unwrap_or_default();
    (format!("{}: {shown}{note}", def.title), redacted)
}

/// Creates the approval request for a call, emits `approval.requested` and schedules its expiry.
#[allow(clippy::too_many_arguments)]
pub async fn request(
    tx: &mut Tx,
    scope: Scope,
    run_id: Uuid,
    step_id: Uuid,
    def: &ToolDef,
    call_id: &str,
    args: &Value,
    reason: Option<&Reason>,
    said: &Said,
) -> Result<Approval, Error> {
    let (summary, arguments) = describe(def, args, said);
    let site = match reason {
        Some(Reason::UnknownAddress(site)) => Some(site.as_str()),
        _ => None,
    };
    let expires_at = OffsetDateTime::now_utc() + APPROVAL_TTL;
    let approval = sqlx::query_as::<_, Approval>(sqlx::AssertSqlSafe(format!(
        "INSERT INTO approvals (id, tenant_id, user_id, run_id, step_id, tool, tool_call_id, risk, summary, arguments, expires_at, reason, site)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13) RETURNING {COLUMNS}"
    )))
    .bind(new_id())
    .bind(scope.tenant_id)
    .bind(scope.user_id)
    .bind(run_id)
    .bind(step_id)
    .bind(def.name)
    .bind(call_id)
    .bind(def.risk.as_str())
    .bind(&summary)
    .bind(&arguments)
    .bind(expires_at)
    .bind(reason.map(Reason::as_str))
    .bind(site)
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
                "summary": summary, "expires_at": expires_at.unix_timestamp(),
                "can_remember": approval.can_remember(), "reason": approval.reason, "site": site }),
    )
    .await?;
    notify_pending(tx, scope, &approval, def.title).await?;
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
    .run_at(expires_at)
    .idempotency_key(format!("approval-expire:{}", approval.id));
    Queue::enqueue_in(tx, job).await?;
    Ok(approval)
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
            title: t.approval_title.into(),
            body: Some(bragnan_notify::text::fill(t.approval_body, &[("action", action)])),
            subject: json!({ "kind": "approval", "id": a.id, "run_id": a.run_id }),
            priority: bragnan_notify::Priority::High,
            group_key: Some("approval.requested".into()),
            dedup_key: Some(format!("approval:{}", a.id)),
        },
    )
    .await?;
    Ok(())
}

/// The request was answered or expired: its notification is read.
async fn settle_notification(tx: &mut Tx, approval_id: Uuid) -> Result<(), Error> {
    sqlx::query("UPDATE notifications SET read_at = now() WHERE dedup_key = $1 AND read_at IS NULL")
        .bind(format!("approval:{approval_id}"))
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    Ok(())
}

pub async fn list_pending(tx: &mut Tx) -> Result<Vec<Approval>, Error> {
    sqlx::query_as::<_, Approval>(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM approvals WHERE status = 'pending' AND expires_at > now() ORDER BY created_at DESC LIMIT 100"
    )))
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

/// Moves the parked run back to the queue after an answer.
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
    if run_status == RunStatus::WaitingUser.as_str() {
        sqlx::query("UPDATE runs SET status = 'queued' WHERE id = $1")
            .bind(a.run_id)
            .execute(&mut **tx)
            .await
            .map_err(db_err)?;
        events::append(
            tx,
            scope.tenant_id,
            a.run_id,
            None,
            EventType::RunStatus,
            json!({ "status": "queued" }),
        )
        .await?;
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

/// The user's answer. Only the user can call this (API, user session); never a tool.
pub async fn decide(
    db: &Db,
    scope: Scope,
    id: Uuid,
    approve: bool,
    remember: Remember,
    def: Option<&ToolDef>,
) -> Result<Approval, Error> {
    let mut tx = db.scoped(scope).await?;
    let current = sqlx::query_as::<_, Approval>(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM approvals WHERE id = $1 FOR UPDATE"
    )))
    .bind(id)
    .fetch_optional(&mut *tx)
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
    let remember = if approve { remember } else { Remember::Once };
    if remember != Remember::Once && current.risk == Risk::Critical.as_str() {
        return Err(Error::field("remember", "critical_requires_approval"));
    }
    if remember == Remember::Site && current.site.is_none() {
        return Err(Error::field("remember", "invalid"));
    }
    let status = if approve { "approved" } else { "denied" };
    let approval = sqlx::query_as::<_, Approval>(sqlx::AssertSqlSafe(format!(
        "UPDATE approvals SET status = $2::approval_status, remember = $3, decided_at = now()
         WHERE id = $1 RETURNING {COLUMNS}"
    )))
    .bind(id)
    .bind(status)
    .bind(remember.as_str())
    .fetch_one(&mut *tx)
    .await
    .map_err(db_err)?;
    if approve && matches!(remember, Remember::Day | Remember::Always) {
        // Unknown tools (e.g. a removed plugin) get no lasting rule.
        if let Some(def) = def {
            let expires =
                (remember == Remember::Day).then(|| OffsetDateTime::now_utc() + Duration::hours(24));
            policy::set(&mut tx, scope, def, Rule::Allow, Origin::Approval, expires).await?;
        }
    }
    requeue(&mut tx, scope, &approval, status).await?;
    settle_notification(&mut tx, approval.id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(approval)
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
                settle_notification(&mut tx, a.id)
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
