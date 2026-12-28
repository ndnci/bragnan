//! Calendar sync (ADR-0071): every two minutes, the accounts whose time has come are synced
//! (incrementally where the service allows it). Each account waits longer after each failure;
//! the failure is shown on the account in My Bragnan.

use bragnan_agent::ways;
use bragnan_calendar::Settings;
use bragnan_queue::{ClaimedJob, Handler, HandlerFuture, JobContext, JobError};
use bragnan_vault::Envelope;

pub const SYNC_KIND: &str = "calendar.sync";

/// Accounts synced per tick; the most overdue go first.
const ACCOUNTS_PER_TICK: i64 = 25;

pub struct Sync {
    pub envelope: Envelope,
    pub settings: Settings,
}

impl Handler for Sync {
    fn kind(&self) -> &'static str {
        SYNC_KIND
    }

    fn handle(&self, _job: ClaimedJob, ctx: JobContext) -> HandlerFuture {
        let envelope = self.envelope.clone();
        let settings = self.settings.clone();
        Box::pin(async move {
            let db = ctx.db().clone();
            let n = bragnan_calendar::sync::due(&db, &envelope, ACCOUNTS_PER_TICK, |scope| {
                ways::calendars(&db, scope, &envelope, &settings)
            })
            .await
            .map_err(|e| JobError::Retryable(e.to_string()))?;
            if n > 0 {
                tracing::debug!(accounts = n, "calendar accounts synced");
            }
            Ok(())
        })
    }
}
