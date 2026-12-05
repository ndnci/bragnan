//! Task jobs: due reminders become notifications (exactly once, see `bragnan_tasks::reminders`).

use bragnan_queue::{ClaimedJob, Handler, HandlerFuture, JobContext, JobError};

pub const REMINDERS_KIND: &str = "tasks.reminders";
const BATCH: i64 = 200;

pub struct Reminders;

impl Handler for Reminders {
    fn kind(&self) -> &'static str {
        REMINDERS_KIND
    }

    fn handle(&self, _job: ClaimedJob, ctx: JobContext) -> HandlerFuture {
        Box::pin(async move {
            let pool = ctx.db().system();
            let mut total = 0;
            // Bounded: at most ten batches per run; the next run picks up the rest.
            for _ in 0..10 {
                let d = bragnan_tasks::reminders::deliver_due(pool, BATCH)
                    .await
                    .map_err(|e| JobError::Retryable(e.to_string()))?;
                total += d.notified;
                if (d.processed as i64) < BATCH {
                    break;
                }
            }
            if total > 0 {
                tracing::info!(sent = total, "task reminders delivered");
            }
            Ok(())
        })
    }
}
