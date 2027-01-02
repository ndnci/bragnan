//! Maintenance: purge expired/revoked sessions, used/expired bootstrap tokens, finished jobs past
//! their retention period, budget holds left behind by interrupted runs and messages written in
//! private mode after a day, old notifications finished or abandoned OAuth sign-ins
//! and links to answers that are over. Rolls up old model usage into daily totals. Idempotent by construction (pure deletes by age).

use bragnan_db::sqlx;
use bragnan_queue::{ClaimedJob, Handler, HandlerFuture, JobContext, JobError};

pub const PURGE_KIND: &str = "maintenance.purge";

/// Retention periods (days). Documented in docs/security/data-retention.md.
pub const SESSION_RETENTION_DAYS: i32 = 30;
pub const JOB_RETENTION_DAYS: i32 = 14;
/// Jobs that failed for good stay longer, to understand why.
const DEAD_JOB_RETENTION_DAYS: i32 = 30;
/// Read notifications, then any notification, are deleted after these periods.
pub const READ_NOTIFICATION_RETENTION_DAYS: i32 = 90;
pub const NOTIFICATION_RETENTION_DAYS: i32 = 365;
/// Messages written in private mode.
pub const EPHEMERAL_RETENTION_DAYS: i32 = 1;

/// Private conversations whose time is over, or that the person wants gone (ADR-0118).
pub const PRIVATE_KIND: &str = "maintenance.private";

pub struct PrivateRequests {
    /// Hours they stay after their last message (`BRAGNAN_PRIVATE_HOURS`).
    pub hours: u32,
}

impl Handler for PrivateRequests {
    fn kind(&self) -> &'static str {
        PRIVATE_KIND
    }

    fn handle(&self, _job: ClaimedJob, ctx: JobContext) -> HandlerFuture {
        let hours = self.hours;
        Box::pin(async move {
            let gone = bragnan_agent::private::sweep(ctx.db(), Some(hours))
                .await
                .map_err(|e| JobError::Retryable(e.message))?;
            if gone > 0 {
                tracing::info!(gone, "private conversations deleted");
            }
            // And the pictures of a screen that a request looked at, when it waits for too long (ADR-0147).
            bragnan_agent::sights::sweep(ctx.db())
                .await
                .map_err(|e| JobError::Retryable(e.message))?;
            Ok(())
        })
    }
}

pub struct Purge {
    /// Days model usage stays call by call before it is rolled up (`BRAGNAN_USAGE_DETAIL_DAYS`).
    pub usage_detail_days: u32,
}

impl Handler for Purge {
    fn kind(&self) -> &'static str {
        PURGE_KIND
    }

    fn handle(&self, _job: ClaimedJob, ctx: JobContext) -> HandlerFuture {
        let usage_detail_days = self.usage_detail_days;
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
                      AND finished_at < now() - make_interval(days => $1)
                   OR status = 'dead' AND finished_at < now() - make_interval(days => $2)",
            )
            .bind(JOB_RETENTION_DAYS)
            .bind(DEAD_JOB_RETENTION_DAYS)
            .execute(pool)
            .await
            .map_err(|e| JobError::Retryable(e.to_string()))?
            .rows_affected();
            let holds = sqlx::query("DELETE FROM budget_reservations WHERE expires_at <= now()")
                .execute(pool)
                .await
                .map_err(|e| JobError::Retryable(e.to_string()))?
                .rows_affected();
            // What was asked of people's computers (ADR-0144).
            let computer_orders = bragnan_agent::computers::sweep(ctx.db())
                .await
                .map_err(|e| JobError::Retryable(e.message))?;
            // Private mode: kept one day so that the conversation stays readable, then deleted.
            let ephemeral = bragnan_agent::private::sweep_mode(ctx.db(), EPHEMERAL_RETENTION_DAYS)
                .await
                .map_err(|e| JobError::Retryable(e.message))?;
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
            // Sign-ins at another service that were finished or abandoned (C-005).
            let oauth_attempts =
                sqlx::query("DELETE FROM oauth_attempts WHERE consumed_at IS NOT NULL OR expires_at < now()")
                    .execute(pool)
                    .await
                    .map_err(|e| JobError::Retryable(e.to_string()))?
                    .rows_affected();
            // Invitations nobody answered in time (ADR-0302).
            bragnan_notify::invitation::expired(pool)
                .await
                .map_err(|e| JobError::Retryable(e.message))?;
            // Links to answers that are over, with the copy each held (ADR-0158).
            let answer_links = bragnan_agent::answer_links::sweep(pool)
                .await
                .map_err(|e| JobError::Retryable(e.message))?;
            // Pages on the web whose day has passed, with the copy each held (ADR-0270).
            let public_pages = bragnan_pages::public::sweep(ctx.db())
                .await
                .map_err(|e| JobError::Retryable(e.message))?;
            // What pages were a long time ago (ADR-0291).
            let page_versions = bragnan_pages::history::sweep(ctx.db())
                .await
                .map_err(|e| JobError::Retryable(e.message))?;
            // Days of habits that no page reads any more (ADR-0304).
            let habits = bragnan_pages::habits::sweep(ctx.db())
                .await
                .map_err(|e| JobError::Retryable(e.message))?;
            // Keys of imports over SSH that were never used (ADR-0057).
            let ssh_import_keys = bragnan_agent::imports::remote::expire(pool)
                .await
                .map_err(|e| JobError::Retryable(e.to_string()))?;
            // Statistics: old calls become daily totals; budgets and statistics read both.
            let usage_rolled_up = bragnan_agent::stats::rollup(ctx.db(), usage_detail_days)
                .await
                .map_err(|e| JobError::Retryable(e.message))?;
            tracing::info!(
                usage_rolled_up,
                sessions,
                tokens,
                api_tokens,
                jobs,
                holds,
                ephemeral,
                computer_orders,
                notifications,
                oauth_attempts,
                answer_links,
                public_pages,
                page_versions,
                habits,
                ssh_import_keys,
                "maintenance purge done"
            );
            Ok(())
        })
    }
}
