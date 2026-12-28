//! Address books (ADR-0192): every five minutes, those whose time has come are read again (each one every six hours).
//! One that fails waits longer each time, then is left alone until the person asks (`bragnan_calendar::contacts`).

use bragnan_agent::ways;
use bragnan_calendar::{Settings, contacts};
use bragnan_queue::{ClaimedJob, Handler, HandlerFuture, JobContext, JobError};
use bragnan_vault::Envelope;

pub const SYNC_KIND: &str = "contacts.sync";

/// Accounts read each time; those that wait the longest go first.
const ACCOUNTS_PER_TICK: i64 = 10;

pub struct Sync {
    pub on: bool,
    pub envelope: Envelope,
    pub settings: Settings,
}

impl Handler for Sync {
    fn kind(&self) -> &'static str {
        SYNC_KIND
    }

    fn handle(&self, _job: ClaimedJob, ctx: JobContext) -> HandlerFuture {
        let (on, envelope, settings) = (self.on, self.envelope.clone(), self.settings.clone());
        Box::pin(async move {
            if !on {
                return Ok(());
            }
            let db = ctx.db().clone();
            contacts::sync::due(&db, &envelope, ACCOUNTS_PER_TICK, |scope| {
                ways::calendars(&db, scope, &envelope, &settings)
            })
            .await
            .map_err(|e| JobError::Retryable(e.to_string()))?;
            Ok(())
        })
    }
}
