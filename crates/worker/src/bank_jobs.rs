//! Bank accounts (ADR-0216): every five minutes, the sources whose time has come are read again (each one every eight
//! hours). One that fails waits longer each time, then is left alone until the person asks (`bragnan_bank::store`).

use bragnan_bank::{Settings, sync};
use bragnan_queue::{ClaimedJob, Handler, HandlerFuture, JobContext, JobError};
use bragnan_vault::Envelope;

pub const SYNC_KIND: &str = "bank.sync";

/// Sources read each time; those that wait the longest go first.
const SOURCES_PER_TICK: i64 = 5;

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
            sync::due(&db, &envelope, &settings, SOURCES_PER_TICK)
                .await
                .map_err(|e| JobError::Retryable(e.to_string()))?;
            Ok(())
        })
    }
}
