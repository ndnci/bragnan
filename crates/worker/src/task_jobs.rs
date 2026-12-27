//! Task jobs: due reminders become notifications (exactly once, see `bragnan_tasks::reminders`), and the tasks
//! people left to their assistant are begun and followed (`bragnan_agent::alone`).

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

pub const ALONE_KIND: &str = "tasks.alone";

/// `on`: the switch of the instance.
pub struct Alone {
    pub on: bool,
}

impl Handler for Alone {
    fn kind(&self) -> &'static str {
        ALONE_KIND
    }

    fn handle(&self, _job: ClaimedJob, ctx: JobContext) -> HandlerFuture {
        let on = self.on;
        Box::pin(async move {
            let s = bragnan_agent::alone::tick(ctx.db(), on, time::OffsetDateTime::now_utc())
                .await
                .map_err(|e| JobError::Retryable(e.to_string()))?;
            if s != bragnan_agent::alone::Stats::default() {
                tracing::info!(
                    started = s.started,
                    ended = s.ended,
                    stopped = s.stopped,
                    "tasks left to the assistant"
                );
            }
            Ok(())
        })
    }
}
