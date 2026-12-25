//! The lists of models of the services, read again once a day (ADR-0168).

use bragnan_agent::model_ends;
use bragnan_core::config::Mode;
use bragnan_queue::{ClaimedJob, Handler, HandlerFuture, JobContext, JobError};
use bragnan_vault::Envelope;

pub struct Refresh {
    pub envelope: Envelope,
    pub mode: Mode,
}

impl Handler for Refresh {
    fn kind(&self) -> &'static str {
        model_ends::REFRESH_KIND
    }

    fn handle(&self, _job: ClaimedJob, ctx: JobContext) -> HandlerFuture {
        let (envelope, mode) = (self.envelope.clone(), self.mode);
        Box::pin(async move {
            tokio::select! {
                r = model_ends::refresh(ctx.db(), &envelope, mode) => r.map_err(|e| JobError::Permanent(e.message)),
                // The next one is tomorrow's.
                () = ctx.cancel.cancelled() => Ok(()),
            }
        })
    }
}
