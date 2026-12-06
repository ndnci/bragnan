//! Maintenance: purge expired/revoked sessions, used/expired bootstrap tokens, finished jobs past
//! their retention period, budget holds left behind by interrupted runs and messages written in
//! private mode after a day, and old notifications. Idempotent by construction (pure deletes by age).

use bragnan_db::sqlx;
use bragnan_queue::{ClaimedJob, Handler, HandlerFuture, JobContext, JobError};

pub const PURGE_KIND: &str = "maintenance.purge";

/// Retention periods (days). Documented in docs/security/data-retention.md.
pub const SESSION_RETENTION_DAYS: i32 = 30;
pub const JOB_RETENTION_DAYS: i32 = 14;
/// Read notifications, then any notification, are deleted after these periods.
pub const READ_NOTIFICATION_RETENTION_DAYS: i32 = 90;
pub const NOTIFICATION_RETENTION_DAYS: i32 = 365;
/// Messages written in private mode.
pub const EPHEMERAL_RETENTION_DAYS: i32 = 1;

pub struct Purge;

impl Handler for Purge {
    fn kind(&self) -> &'static str {
        PURGE_KIND
    }

    fn handle(&self, _job: ClaimedJob, ctx: JobContext) -> HandlerFuture {
        Box::pin(async move {
            let pool = ctx.db().system();
            let sessions = sqlx::query(
                "DELETE FROM sessions WHERE (revoked_at IS NOT NULL OR expires_at < now())
                   AND coalesce(revoked_at, expires_at) < now() - make_interval(days => $1)",
            )
            .bind(SESSION_RETENTION_DAYS)
            .execute(pool)
            .await
            .map_err(|e| JobError::Retryable(e.to_string()))?
            .rows_affected();
            let tokens = sqlx::query("DELETE FROM bootstrap_tokens WHERE used_at IS NOT NULL OR expires_at < now() - interval '1 day'")
                .execute(pool)
                .await
                .map_err(|e| JobError::Retryable(e.to_string()))?
                .rows_affected();
            // API tokens, like sessions: kept a while after they stop working, for review.
            let api_tokens = sqlx::query(
                "DELETE FROM api_tokens WHERE (revoked_at IS NOT NULL OR expires_at < now())
                   AND coalesce(revoked_at, expires_at) < now() - make_interval(days => $1)",
            )
            .bind(SESSION_RETENTION_DAYS)
            .execute(pool)
            .await
            .map_err(|e| JobError::Retryable(e.to_string()))?
            .rows_affected();
            sqlx::query("DELETE FROM worker_heartbeats WHERE last_seen_at < now() - interval '1 day'")
                .execute(pool)
                .await
                .map_err(|e| JobError::Retryable(e.to_string()))?;
            let jobs = sqlx::query(
                "DELETE FROM jobs WHERE status IN ('succeeded', 'cancelled')
                   AND finished_at < now() - make_interval(days => $1)",
            )
            .bind(JOB_RETENTION_DAYS)
            .execute(pool)
            .await
            .map_err(|e| JobError::Retryable(e.to_string()))?
            .rows_affected();
            let holds = sqlx::query("DELETE FROM budget_reservations WHERE expires_at <= now()")
                .execute(pool)
                .await
                .map_err(|e| JobError::Retryable(e.to_string()))?
                .rows_affected();
            // Private mode: messages are kept one day so the conversation stays readable, then deleted.
            let ephemeral = sqlx::query(
                "DELETE FROM messages WHERE ephemeral AND created_at < now() - make_interval(days => $1)",
            )
            .bind(EPHEMERAL_RETENTION_DAYS)
            .execute(pool)
            .await
            .map_err(|e| JobError::Retryable(e.to_string()))?
            .rows_affected();
            let notifications = sqlx::query(
                "DELETE FROM notifications
                 WHERE (read_at IS NOT NULL AND read_at < now() - make_interval(days => $1))
                    OR created_at < now() - make_interval(days => $2)",
            )
            .bind(READ_NOTIFICATION_RETENTION_DAYS)
            .bind(NOTIFICATION_RETENTION_DAYS)
            .execute(pool)
            .await
            .map_err(|e| JobError::Retryable(e.to_string()))?
            .rows_affected();
            tracing::info!(
                sessions,
                tokens,
                api_tokens,
                jobs,
                holds,
                ephemeral,
                notifications,
                "maintenance purge done"
            );
            Ok(())
        })
    }
}
