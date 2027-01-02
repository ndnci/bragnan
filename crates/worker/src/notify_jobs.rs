//! Notification jobs: delivery to email and Web Push (see `bragnan_notify::deliver`) and birthday
//! reminders (M-009).

use std::sync::Arc;

use bragnan_notify::deliver::Channels;
use bragnan_queue::{ClaimedJob, Handler, HandlerFuture, JobContext, JobError};

pub use bragnan_notify::deliver::JOB_KIND as DELIVER_KIND;
pub const BIRTHDAYS_KIND: &str = "people.birthdays";

pub struct Deliver {
    pub channels: Arc<Channels>,
}

impl Handler for Deliver {
    fn kind(&self) -> &'static str {
        DELIVER_KIND
    }

    fn handle(&self, _job: ClaimedJob, ctx: JobContext) -> HandlerFuture {
        let channels = self.channels.clone();
        Box::pin(async move {
            let s = bragnan_notify::deliver::run(ctx.db().system(), &channels)
                .await
                .map_err(|e| JobError::Retryable(e.to_string()))?;
            if s.sent + s.failed > 0 {
                tracing::info!(
                    sent = s.sent,
                    skipped = s.skipped,
                    retried = s.retried,
                    failed = s.failed,
                    "notifications delivered"
                );
            }
            Ok(())
        })
    }
}

/// Whose turn it is on a page (ADR-0308): the groups are followed, and each person is told of their turn.
pub struct Turns;

impl Handler for Turns {
    fn kind(&self) -> &'static str {
        bragnan_pages::people::JOB_KIND
    }

    fn handle(&self, job: ClaimedJob, ctx: JobContext) -> HandlerFuture {
        Box::pin(async move {
            let one = job.payload["tile"].as_str().and_then(|t| t.parse().ok());
            let told = bragnan_pages::people::sweep(ctx.db().system(), time::OffsetDateTime::now_utc(), one)
                .await
                .map_err(|e| JobError::Retryable(e.to_string()))?;
            if told > 0 {
                tracing::info!(told, "people told of their turn");
            }
            Ok(())
        })
    }
}

pub struct Birthdays;

impl Handler for Birthdays {
    fn kind(&self) -> &'static str {
        BIRTHDAYS_KIND
    }

    fn handle(&self, _job: ClaimedJob, ctx: JobContext) -> HandlerFuture {
        Box::pin(async move {
            let n = bragnan_notify::birthdays::remind(ctx.db().system(), time::OffsetDateTime::now_utc())
                .await
                .map_err(|e| JobError::Retryable(e.to_string()))?;
            if n > 0 {
                tracing::info!(created = n, "birthday reminders");
            }
            Ok(())
        })
    }
}
