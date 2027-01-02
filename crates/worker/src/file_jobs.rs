//! Files (S-002/S-003): malware scans of new versions when a ClamAV daemon is configured, and the
//! purge of trash past its retention, of browser recordings past theirs, and of stored objects
//! nothing points at any more.

use std::sync::Arc;

use bragnan_files::Stores;
use bragnan_queue::{ClaimedJob, Handler, HandlerFuture, JobContext, JobError};
use time::OffsetDateTime;

pub const SCAN_KIND: &str = "files.scan";
pub const PURGE_KIND: &str = "files.purge";
pub const MIGRATE_KIND: &str = "files.migrate";
pub const LINKS_KIND: &str = "files.links";
pub const DATES_KIND: &str = "files.dates";

pub struct Scan {
    pub stores: Arc<Stores>,
    /// The environment's scanner; an administrator's choice in the interface comes first.
    pub clamd: Option<String>,
}

impl Handler for Scan {
    fn kind(&self) -> &'static str {
        SCAN_KIND
    }

    fn handle(&self, _job: ClaimedJob, ctx: JobContext) -> HandlerFuture {
        let (stores, clamd) = (self.stores.clone(), self.clamd.clone());
        Box::pin(async move {
            let clamd = bragnan_files::scan::address(ctx.db().system(), clamd.as_deref())
                .await
                .map_err(|e| JobError::Retryable(e.message))?;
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

/// Reads the names that notes saved before ADR-0218 write between double brackets, a few at a time, until none is left.
pub struct Links {
    pub stores: Arc<Stores>,
    pub on: bool,
}

impl Handler for Links {
    fn kind(&self) -> &'static str {
        LINKS_KIND
    }

    fn handle(&self, _job: ClaimedJob, ctx: JobContext) -> HandlerFuture {
        let (stores, on) = (self.stores.clone(), self.on);
        Box::pin(async move {
            if !on {
                return Ok(());
            }
            let n = bragnan_files::notes::read_old(ctx.db().system(), &stores)
                .await
                .map_err(|e| JobError::Retryable(e.to_string()))?;
            if n > 0 {
                tracing::info!(read = n, "names of notes read");
            }
            Ok(())
        })
    }
}

/// Reads the day each new picture was taken (ADR-0304), for up to about 50 seconds per run.
pub struct Dates {
    pub stores: Arc<Stores>,
}

impl Handler for Dates {
    fn kind(&self) -> &'static str {
        DATES_KIND
    }

    fn handle(&self, _job: ClaimedJob, ctx: JobContext) -> HandlerFuture {
        let stores = self.stores.clone();
        Box::pin(async move {
            let started = std::time::Instant::now();
            let n = bragnan_files::taken::read_new(ctx.db().system(), &stores, || {
                started.elapsed() < std::time::Duration::from_secs(50)
            })
            .await
            .map_err(|e| JobError::Retryable(e.to_string()))?;
            if n > 0 {
                tracing::info!(read = n, "days of pictures read");
            }
            Ok(())
        })
    }
}

/// Copies the objects of storage migrations, in batches, for up to about 50 seconds per run.
pub struct Migrate {
    pub stores: Arc<Stores>,
}

impl Handler for Migrate {
    fn kind(&self) -> &'static str {
        MIGRATE_KIND
    }

    fn handle(&self, _job: ClaimedJob, ctx: JobContext) -> HandlerFuture {
        let stores = self.stores.clone();
        Box::pin(async move {
            let started = std::time::Instant::now();
            let mut total = bragnan_files::migrate::Progress::default();
            while started.elapsed() < std::time::Duration::from_secs(50) {
                let p = bragnan_files::migrate::copy_batch(ctx.db().system(), &stores, 25)
                    .await
                    .map_err(|e| JobError::Retryable(e.to_string()))?;
                total.copied += p.copied;
                total.failed += p.failed;
                if p.copied == 0 && p.failed == 0 {
                    break;
                }
            }
            if total.copied + total.failed > 0 {
                tracing::info!(copied = total.copied, failed = total.failed, "storage migration");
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
            // Browser recordings past their owner's retention go for good, before their objects are
            // deleted below (BR-003).
            let recordings = bragnan_agent::browser_recording::expire(ctx.db().system())
                .await
                .map_err(|e| JobError::Retryable(e.to_string()))?;
            if recordings > 0 {
                tracing::info!(recordings, "browser recordings past their retention deleted");
            }
            let sites = bragnan_agent::browser_sites::expire(ctx.db().system())
                .await
                .map_err(|e| JobError::Retryable(e.to_string()))?;
            if sites > 0 {
                tracing::info!(sites, "sites unused for long forgotten by the browser");
            }
            let rooms = bragnan_files::together::clean(ctx.db().system())
                .await
                .map_err(|e| JobError::Retryable(e.to_string()))?;
            if rooms > 0 {
                tracing::info!(rooms, "rooms of files nobody writes in any more forgotten");
            }
            // Files given to make a table, that nobody decided about.
            bragnan_tables::import::sweep(ctx.db(), OffsetDateTime::now_utc())
                .await
                .map_err(|e| JobError::Retryable(e.to_string()))?;
            bragnan_agent::copying::sweep(ctx.db())
                .await
                .map_err(|e| JobError::Retryable(e.to_string()))?;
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
