//! Files (S-002/S-003): malware scans of new versions when a ClamAV daemon is configured, and the
//! purge of trash past its retention and of stored objects nothing points at any more.

use std::sync::Arc;

use bragnan_files::Stores;
use bragnan_queue::{ClaimedJob, Handler, HandlerFuture, JobContext, JobError};
use time::OffsetDateTime;

pub const SCAN_KIND: &str = "files.scan";
pub const PURGE_KIND: &str = "files.purge";

pub struct Scan {
    pub stores: Arc<Stores>,
    /// `None`: no scanner configured; new versions are marked `skipped` when uploaded.
    pub clamd: Option<String>,
}

impl Handler for Scan {
    fn kind(&self) -> &'static str {
        SCAN_KIND
    }

    fn handle(&self, _job: ClaimedJob, ctx: JobContext) -> HandlerFuture {
        let (stores, clamd) = (self.stores.clone(), self.clamd.clone());
        Box::pin(async move {
            let Some(clamd) = clamd else { return Ok(()) };
            let n = bragnan_files::scan_pending(ctx.db().system(), &stores, &clamd)
                .await
                .map_err(|e| JobError::Retryable(e.to_string()))?;
            if n > 0 {
                tracing::info!(scanned = n, "files scanned");
            }
            Ok(())
        })
    }
}

pub struct Purge {
    pub stores: Arc<Stores>,
    pub trash_days: u32,
}

impl Handler for Purge {
    fn kind(&self) -> &'static str {
        PURGE_KIND
    }

    fn handle(&self, _job: ClaimedJob, ctx: JobContext) -> HandlerFuture {
        let (stores, days) = (self.stores.clone(), self.trash_days);
        Box::pin(async move {
            let p = bragnan_files::purge(ctx.db().system(), &stores, OffsetDateTime::now_utc(), days)
                .await
                .map_err(|e| JobError::Retryable(e.to_string()))?;
            if p.files + p.folders + p.objects + p.failed > 0 {
                tracing::info!(
                    files = p.files,
                    folders = p.folders,
                    objects = p.objects,
                    failed = p.failed,
                    "files purged"
                );
            }
            Ok(())
        })
    }
}
