//! The nightly backup (ADR-0063): asked of the manager when an administrator turned it on.

use bragnan_core::config::Config;
use bragnan_db::sqlx;
use bragnan_manager::{Action, ManagerClient};
use bragnan_queue::{ClaimedJob, Handler, HandlerFuture, JobContext, JobError};

pub const NIGHTLY_BACKUP_KIND: &str = "server.backup.nightly";

/// The hour (UTC) the nightly backup is asked for.
pub const NIGHTLY_HOUR: u8 = 3;

pub struct NightlyBackup {
    pub manager: Option<ManagerClient>,
}

impl NightlyBackup {
    pub fn from_config(cfg: &Config) -> Self {
        Self {
            manager: ManagerClient::from_config(cfg),
        }
    }
}

impl Handler for NightlyBackup {
    fn kind(&self) -> &'static str {
        NIGHTLY_BACKUP_KIND
    }

    fn handle(&self, _job: ClaimedJob, ctx: JobContext) -> HandlerFuture {
        let manager = self.manager.clone();
        Box::pin(async move {
            let Some(manager) = manager else {
                return Ok(());
            };
            let on: bool = sqlx::query_scalar("SELECT backups_nightly FROM instance_settings")
                .fetch_optional(ctx.db().system())
                .await
                .map_err(|e| JobError::Retryable(e.to_string()))?
                .unwrap_or(false);
            if !on {
                return Ok(());
            }
            match manager.start(&Action::Backup).await {
                Ok(job) => {
                    tracing::info!(job = %job.id, "nightly backup started");
                    Ok(())
                }
                // Another job (an update) is running: tomorrow's backup will come.
                Err(e) if e.kind == bragnan_core::error::ErrorKind::Conflict => {
                    tracing::warn!("nightly backup skipped: the manager is busy");
                    Ok(())
                }
                Err(e) => Err(JobError::Retryable(e.to_string())),
            }
        })
    }
}
