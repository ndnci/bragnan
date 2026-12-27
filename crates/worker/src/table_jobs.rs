//! Rows of a file that become rows of a table (ADR-0182), some hundreds at a time.

use bragnan_core::error::ErrorKind;
use bragnan_queue::{ClaimedJob, Handler, HandlerFuture, JobContext, JobError};
use bragnan_tables::import;
use uuid::Uuid;

pub struct Import;

impl Handler for Import {
    fn kind(&self) -> &'static str {
        import::KIND
    }

    fn handle(&self, job: ClaimedJob, ctx: JobContext) -> HandlerFuture {
        Box::pin(async move {
            let id = job
                .payload
                .get("import_id")
                .and_then(serde_json::Value::as_str)
                .and_then(|s| Uuid::parse_str(s).ok())
                .ok_or_else(|| JobError::Permanent("an import without its id".into()))?;
            let Err(e) = import::run(ctx.db(), id).await else {
                return Ok(());
            };
            // What is wrong with the file will be so again; the rest is tried again, where it stopped.
            let for_good = matches!(e.kind, ErrorKind::Validation | ErrorKind::PayloadTooLarge);
            if for_good || job.attempts >= job.max_attempts {
                import::gave_up(ctx.db(), id)
                    .await
                    .map_err(|e| JobError::Retryable(e.to_string()))?;
            }
            Err(if for_good {
                JobError::Permanent(e.to_string())
            } else {
                JobError::Retryable(e.to_string())
            })
        })
    }
}
