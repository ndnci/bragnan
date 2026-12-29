//! Notifications (T-003): one inbox per user.
//!
//! Producers call [`notify`] inside the transaction of the change that causes the notification
//! (so nothing is announced that was rolled back), or [`notify_system`] from background jobs.
//! `dedup_key` makes producers idempotent: a retried job never notifies twice. `group_key` lets
//! the inbox fold a burst of the same kind into one line.

pub mod birthdays;
pub mod blocks;
pub mod deliver;
pub mod desktop;
pub mod email;
pub mod expo;
pub mod follow;
pub mod invitation;
pub mod outgoing;
pub mod readings;
pub mod reminders;
pub mod settings;
pub mod subjects;
pub mod test_send;
pub mod text;
pub mod webpush;

use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{Tx, db_err, sqlx};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use time::OffsetDateTime;
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, sqlx::Type, utoipa::ToSchema)]
#[sqlx(type_name = "notification_priority", rename_all = "snake_case")]
#[serde(rename_all = "snake_case")]
pub enum Priority {
    Low,
    Normal,
    High,
}

/// A notification to create.
#[derive(Debug, Clone)]
pub struct New<'a> {
    pub user_id: Uuid,
    /// `area.event`, e.g. `task.reminder`.
    pub kind: &'a str,
    pub title: String,
    pub body: Option<String>,
    /// What it is about, e.g. `{"kind": "task", "id": "…"}`.
    pub subject: Value,
    pub priority: Priority,
    pub group_key: Option<String>,
    pub dedup_key: Option<String>,
}

/// The longest text of a message, in characters.
const MAX_BODY: usize = 2000;

pub(crate) fn clip(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let mut out: String = s.chars().take(max.saturating_sub(1)).collect();
    out.push('…');
    out
}

/// The kinds whose text the assistant or one of its programs writes, in Markdown like its answers: it is shown
/// as it is meant wherever marks can be shown, and without them elsewhere. The text of an app stays as it is.
const WRITTEN: &[&str] = &[
    "automation.notice",
    "automation.proposal",
    "automation.result",
    "call.over",
    "goal.paused",
    "goal.reached",
    "reminder.due",
    "skill.learned",
    "task.worked",
];

/// Whether the text of this kind of message is Markdown.
pub fn is_markdown(kind: &str) -> bool {
    WRITTEN.contains(&kind)
}

/// The text of a message without any mark, for what shows none: a push, an email, a line of a list.
/// `addresses`: a link keeps its address, after its words.
pub fn plain(kind: &str, body: &str, addresses: bool) -> String {
    if !is_markdown(kind) {
        return body.to_owned();
    }
    let rich = bragnan_channels::format::rich(body);
    if addresses { rich.words() } else { rich.text }
}

/// A text with its last words always there, however long it is: what is cut is before them.
pub fn ending_with(text: &str, last: &str) -> String {
    let room = MAX_BODY.saturating_sub(last.chars().count() + 2);
    format!("{}\n\n{last}", clip(text.trim(), room))
}

pub(crate) fn valid_kind(kind: &str) -> bool {
    kind.len() <= 60
        && kind.split_once('.').is_some_and(|(a, b)| {
            !a.is_empty()
                && !b.is_empty()
                && a.chars()
                    .chain(b.chars())
                    .all(|c| c.is_ascii_lowercase() || c == '_')
        })
}

fn check(n: &New<'_>) -> Result<(), Error> {
    if !valid_kind(n.kind) {
        return Err(Error::new(ErrorKind::Internal, "invalid notification kind"));
    }
    // Told to whoever adds a kind, by their first test; never a reason to lose one for real.
    if cfg!(debug_assertions) && follow::rule(n.kind).is_none() {
        return Err(Error::new(
            ErrorKind::Internal,
            format!("say in follow::KINDS when {} is read by itself", n.kind),
        ));
    }
    Ok(())
}

/// Notifies `n.user_id` inside the caller's scoped transaction: allowed for oneself and for people
/// who share a workspace with the caller. Returns `None` when `dedup_key` already existed.
pub async fn notify(tx: &mut Tx, n: New<'_>) -> Result<Option<Uuid>, Error> {
    check(&n)?;
    sqlx::query_scalar("SELECT app_notify($1, $2, $3, $4, $5, $6, $7, $8)")
        .bind(n.user_id)
        .bind(n.kind)
        .bind(clip(n.title.trim(), 300))
        .bind(n.body.as_deref().map(|b| clip(b.trim(), MAX_BODY)))
        .bind(&n.subject)
        .bind(n.priority)
        .bind(n.group_key.as_deref().map(|g| clip(g, 200)))
        .bind(n.dedup_key.as_deref().map(|d| clip(d, 200)))
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)
}

/// Notifies from a background job (system path). The tenant comes from the user's row.
pub async fn notify_system<'e, E>(exec: E, n: New<'_>) -> Result<Option<Uuid>, Error>
where
    E: sqlx::Executor<'e, Database = sqlx::Postgres>,
{
    check(&n)?;
    sqlx::query_scalar(
        "INSERT INTO notifications (id, tenant_id, user_id, kind, title, body, subject, priority, group_key, dedup_key)
         SELECT $1, u.tenant_id, u.id, $3, $4, $5, $6, $7, $8, $9 FROM users u WHERE u.id = $2
         ON CONFLICT (user_id, dedup_key) WHERE dedup_key IS NOT NULL DO NOTHING
         RETURNING id",
    )
    .bind(Uuid::new_v4())
    .bind(n.user_id)
    .bind(n.kind)
    .bind(clip(n.title.trim(), 300))
    .bind(n.body.as_deref().map(|b| clip(b.trim(), MAX_BODY)))
    .bind(&n.subject)
    .bind(n.priority)
    .bind(n.group_key.as_deref().map(|g| clip(g, 200)))
    .bind(n.dedup_key.as_deref().map(|d| clip(d, 200)))
    .fetch_optional(exec)
    .await
    .map_err(db_err)
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow, utoipa::ToSchema)]
pub struct Notification {
    pub id: Uuid,
    pub kind: String,
    pub title: String,
    pub body: Option<String>,
    /// The text is Markdown, as the assistant writes; otherwise it is shown as it is.
    #[sqlx(default)]
    pub markdown: bool,
    #[schema(value_type = Object)]
    pub subject: Value,
    pub priority: Priority,
    pub group_key: Option<String>,
    /// The subject it is filed under (ADR-0068).
    pub subject_id: Option<Uuid>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub read_at: Option<OffsetDateTime>,
    /// When it is said again, while it waits for a decision (ADR-0224).
    #[serde(with = "time::serde::rfc3339::option")]
    pub next_reminder_at: Option<OffsetDateTime>,
    /// How many times it was said again.
    pub reminders: i16,
    /// What it waited for was decided: nothing more is said about it.
    pub settled: bool,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

#[derive(Debug, Clone, Default)]
pub struct InboxFilter {
    pub unread_only: bool,
    pub before: Option<OffsetDateTime>,
    /// Only this subject's messages.
    pub subject_id: Option<Uuid>,
    pub limit: i64,
}

/// The caller's notifications, newest first.
pub async fn list(tx: &mut Tx, f: &InboxFilter) -> Result<Vec<Notification>, Error> {
    let mut all: Vec<Notification> = sqlx::query_as(
        "SELECT id, kind, title, body, subject, priority, group_key, subject_id, read_at,
                next_reminder_at, reminders, settled, created_at
           FROM notifications
         WHERE user_id = app_user() AND ($1 = false OR read_at IS NULL)
           AND ($2::timestamptz IS NULL OR created_at < $2)
           AND ($4::uuid IS NULL OR subject_id = $4)
         ORDER BY created_at DESC, id DESC LIMIT $3",
    )
    .bind(f.unread_only)
    .bind(f.before)
    .bind(f.limit.clamp(1, 200))
    .bind(f.subject_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    for n in &mut all {
        n.markdown = is_markdown(&n.kind);
    }
    Ok(all)
}

pub async fn unread_count(tx: &mut Tx) -> Result<i64, Error> {
    sqlx::query_scalar("SELECT count(*) FROM notifications WHERE user_id = app_user() AND read_at IS NULL")
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)
}

/// Marks the given notifications (or all when `ids` is `None`) as read; returns how many changed. One opened
/// is still said again while it waits for a decision, since opening it is not one; "all read" says that the
/// person knows, and nothing is said again.
pub async fn mark_read(tx: &mut Tx, ids: Option<&[Uuid]>) -> Result<u64, Error> {
    let r = sqlx::query(
        "UPDATE notifications SET read_at = now()
         WHERE user_id = app_user() AND read_at IS NULL AND ($1::uuid[] IS NULL OR id = ANY ($1))",
    )
    .bind(ids)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    if ids.is_none() {
        sqlx::query(
            "UPDATE notifications SET next_reminder_at = NULL
              WHERE user_id = app_user() AND next_reminder_at IS NOT NULL",
        )
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    }
    Ok(r.rows_affected())
}

pub async fn delete(tx: &mut Tx, id: Uuid) -> Result<(), Error> {
    let r = sqlx::query("DELETE FROM notifications WHERE id = $1 AND user_id = app_user()")
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    if r.rows_affected() == 0 {
        return Err(Error::not_found());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_are_area_dot_event() {
        assert!(valid_kind("task.reminder"));
        assert!(valid_kind("person.birthday"));
        assert!(!valid_kind("task"));
        assert!(!valid_kind("Task.reminder"));
        assert!(!valid_kind("task.re-minder"));
    }

    #[test]
    fn long_texts_are_clipped() {
        assert_eq!(clip("abcdef", 4), "abc…");
        assert_eq!(clip("abc", 4), "abc");
    }
}
