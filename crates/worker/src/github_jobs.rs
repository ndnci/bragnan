//! App drafts on GitHub (ADR-0078): every minute, the drafts whose revision moved since their last
//! push become one commit each. A failed push waits longer each time; a branch that moved on
//! GitHub waits for the person.

use bragnan_github::Settings;
use bragnan_queue::{ClaimedJob, Handler, HandlerFuture, JobContext, JobError};
use bragnan_vault::Envelope;

pub const PUSH_DRAFTS_KIND: &str = "github.push_drafts";

/// Drafts pushed per tick; the most overdue go first.
const DRAFTS_PER_TICK: i64 = 20;

pub struct PushDrafts {
    pub envelope: Envelope,
    pub settings: Settings,
}

impl Handler for PushDrafts {
    fn kind(&self) -> &'static str {
        PUSH_DRAFTS_KIND
    }

    fn handle(&self, _job: ClaimedJob, ctx: JobContext) -> HandlerFuture {
        let envelope = self.envelope.clone();
        let settings = self.settings.clone();
        Box::pin(async move {
            let db = ctx.db().clone();
            let n = bragnan_github::drafts::push_due(&db, &envelope, &settings, DRAFTS_PER_TICK)
                .await
                .map_err(|e| JobError::Retryable(e.to_string()))?;
            if n > 0 {
                tracing::debug!(drafts = n, "app drafts pushed to GitHub");
            }
            Ok(())
        })
    }
}
