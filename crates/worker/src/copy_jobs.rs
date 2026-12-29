//! What another service holds, copied into a table (ADR-0243): one job works some minutes, and the following one goes on.

use bragnan_agent::copying::{
    KIND,
    run::{self, Copier},
};
use bragnan_queue::{ClaimedJob, Handler, HandlerFuture, JobContext, JobError};
use uuid::Uuid;

pub struct Copies(pub Copier);

impl Handler for Copies {
    fn kind(&self) -> &'static str {
        KIND
    }

    fn handle(&self, job: ClaimedJob, ctx: JobContext) -> HandlerFuture {
        let copier = self.0.clone();
        Box::pin(async move {
            let id = job.payload["copy_id"]
                .as_str()
                .and_then(|s| Uuid::parse_str(s).ok())
                .ok_or_else(|| JobError::Permanent("a copy without its id".into()))?;
            let turn = job.payload["turn"]
                .as_i64()
                .and_then(|n| i32::try_from(n).ok())
                .ok_or_else(|| JobError::Permanent("a copy without its turn".into()))?;
            let went = tokio::select! {
                r = run::go_on(&copier, ctx.db(), id, turn) => r,
                // What is written stays, and the same job goes on from there after the restart.
                () = ctx.cancel.cancelled() => return Err(JobError::Retryable("stopped with the server".into())),
            };
            let Err(e) = went else { return Ok(()) };
            if job.attempts >= job.max_attempts {
                run::gave_up(ctx.db(), id, turn)
                    .await
                    .map_err(|e| JobError::Retryable(e.to_string()))?;
                return Err(JobError::Permanent(e.to_string()));
            }
            Err(JobError::Retryable(e.to_string()))
        })
    }
}
