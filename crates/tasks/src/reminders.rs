//! Reminders on tasks. Each reminder belongs to the person who set it, even on a shared task. The
//! worker delivers due reminders as notifications (`task.reminder`) exactly once: the notification
//! is keyed by the reminder, and the reminder is marked sent in the same transaction.

use bragnan_core::error::Error;
use bragnan_db::{Tx, db_err, sqlx};
use bragnan_notify as notify;
use serde_json::json;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::{Actor, Reminder, event, get};

/// At most this many pending reminders per task and person.
pub const MAX_PER_TASK: i64 = 10;

pub async fn add(tx: &mut Tx, actor: Actor, task_id: Uuid, at: OffsetDateTime) -> Result<Reminder, Error> {
    let task = get(tx, task_id).await?;
    if at < OffsetDateTime::now_utc() - Duration::minutes(1) {
        return Err(Error::field("remind_at", "past"));
    }
    if at > OffsetDateTime::now_utc() + Duration::days(366 * 5) {
        return Err(Error::field("remind_at", "too_far"));
    }
    let pending: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM task_reminders WHERE task_id = $1 AND user_id = app_user() AND sent_at IS NULL",
    )
    .bind(task_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)?;
    if pending >= MAX_PER_TASK {
        return Err(Error::field("remind_at", "too_many"));
    }
    let id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO task_reminders (id, task_id, tenant_id, workspace_id, user_id, remind_at)
         VALUES ($1, $2, app_tenant(), $3, app_user(), $4)",
    )
    .bind(id)
    .bind(task_id)
    .bind(task.workspace_id)
    .bind(at)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    // Viewers may set personal reminders but not write events on the task.
    if task.can_edit {
        event(
            tx,
            &task,
            actor,
            "reminder_added",
            json!({ "remind_at": at.unix_timestamp() }),
        )
        .await?;
    }
    sqlx::query_as("SELECT id, remind_at, sent_at FROM task_reminders WHERE id = $1")
        .bind(id)
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)
}

pub async fn remove(tx: &mut Tx, task_id: Uuid, id: Uuid) -> Result<(), Error> {
    let r = sqlx::query("DELETE FROM task_reminders WHERE id = $1 AND task_id = $2 AND user_id = app_user()")
        .bind(id)
        .bind(task_id)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    if r.rows_affected() == 0 {
        return Err(Error::not_found());
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Delivered {
    /// Due reminders handled (notified or closed).
    pub processed: usize,
    pub notified: usize,
}

/// Delivers due reminders (system path, worker). Reminders of finished or cancelled tasks, or of
/// people who left the workspace, are closed without a notification.
pub async fn deliver_due(pool: &sqlx::PgPool, limit: i64) -> Result<Delivered, Error> {
    let mut tx = pool.begin().await.map_err(db_err)?;
    let due: Vec<(Uuid, Uuid, Uuid, String, String, i16, bool)> = sqlx::query_as(
        "SELECT r.id, r.user_id, t.id, t.title, t.status::text, t.priority,
                EXISTS (SELECT 1 FROM memberships m WHERE m.workspace_id = t.workspace_id AND m.user_id = r.user_id)
         FROM task_reminders r JOIN tasks t ON t.id = r.task_id
         WHERE r.sent_at IS NULL AND r.remind_at <= now()
         ORDER BY r.remind_at LIMIT $1 FOR UPDATE OF r SKIP LOCKED",
    )
    .bind(limit)
    .fetch_all(&mut *tx)
    .await
    .map_err(db_err)?;
    let mut out = Delivered {
        processed: due.len(),
        notified: 0,
    };
    for (reminder, user, task, title, status, priority, member) in due {
        if member && (status == "todo" || status == "in_progress") {
            notify::notify_system(
                &mut *tx,
                notify::New {
                    user_id: user,
                    kind: "task.reminder",
                    title,
                    body: None,
                    subject: json!({ "kind": "task", "id": task }),
                    priority: if priority >= 3 {
                        notify::Priority::High
                    } else {
                        notify::Priority::Normal
                    },
                    group_key: Some("task.reminder".into()),
                    dedup_key: Some(format!("task.reminder:{reminder}")),
                },
            )
            .await?;
            out.notified += 1;
        }
        sqlx::query("UPDATE task_reminders SET sent_at = now() WHERE id = $1")
            .bind(reminder)
            .execute(&mut *tx)
            .await
            .map_err(db_err)?;
    }
    tx.commit().await.map_err(db_err)?;
    Ok(out)
}
