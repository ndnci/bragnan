//! The nightly backup (ADR-0063), asked of the manager when an administrator turned it on, and the
//! daily check of the instance's domains (ADR-0075).

use bragnan_core::config::Config;
use bragnan_db::sqlx;
use bragnan_manager::{Action, Keep, ManagerClient};
use bragnan_queue::{ClaimedJob, Handler, HandlerFuture, JobContext, JobError};

pub const NIGHTLY_BACKUP_KIND: &str = "server.backup.nightly";

/// The hour (UTC) the nightly backup is asked for.
pub const NIGHTLY_HOUR: u8 = 3;

pub struct NightlyBackup {
    pub manager: Option<ManagerClient>,
    pub keep: Option<Keep>,
}

impl NightlyBackup {
    pub fn from_config(cfg: &Config) -> Self {
        Self {
            manager: ManagerClient::from_config(cfg),
            keep: Keep::from_config(cfg),
        }
    }
}

impl Handler for NightlyBackup {
    fn kind(&self) -> &'static str {
        NIGHTLY_BACKUP_KIND
    }

    fn handle(&self, _job: ClaimedJob, ctx: JobContext) -> HandlerFuture {
        let (manager, keep) = (self.manager.clone(), self.keep);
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
            match manager.start(&Action::Backup, keep).await {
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

pub const DOMAINS_RECHECK_KIND: &str = "domains.recheck";

/// The hour (UTC) the instance's domains are looked up again (ADR-0075).
pub const DOMAINS_HOUR: u8 = 4;

/// Looks the verified domains up again, once a day: a domain whose records no longer reach the
/// server is marked failing (Caddy stops getting certificates for it) and administrators are told.
pub struct DomainsRecheck {
    pub dns_json_url: String,
    pub main: String,
}

impl DomainsRecheck {
    pub fn from_config(cfg: &Config) -> Self {
        Self {
            dns_json_url: cfg.dns_json_url.clone(),
            main: bragnan_core::hostname::host_of(&cfg.public_url).unwrap_or_default(),
        }
    }
}

impl Handler for DomainsRecheck {
    fn kind(&self) -> &'static str {
        DOMAINS_RECHECK_KIND
    }

    fn handle(&self, _job: ClaimedJob, ctx: JobContext) -> HandlerFuture {
        let dns = self.dns_json_url.clone();
        let main = self.main.clone();
        Box::pin(async move {
            let pool = ctx.db().system();
            let lost = bragnan_domains::recheck(pool, &dns, &main)
                .await
                .map_err(|e| JobError::Retryable(e.message))?;
            if lost.is_empty() {
                return Ok(());
            }
            let admins = bragnan_db::who_can(pool, bragnan_core::access::Capability::Connections, None)
                .await
                .map_err(|e| JobError::Retryable(e.message))?;
            let day = time::OffsetDateTime::now_utc().date();
            for l in &lost {
                tracing::warn!(domain = %l.domain, error = %l.error, "a domain no longer reaches the server");
                for (id, locale) in &admins {
                    let t = bragnan_notify::text::texts(locale);
                    bragnan_notify::notify_system(
                        pool,
                        bragnan_notify::New {
                            user_id: *id,
                            kind: "instance.domain_failing",
                            title: bragnan_notify::text::fill(t.domain_failing_title, &[("domain", &l.domain)]),
                            body: Some(t.domain_failing_body.to_owned()),
                            // Opens Administration, Domains.
                            subject: serde_json::json!({ "kind": "settings", "id": "domains", "domain": l.domain }),
                            priority: bragnan_notify::Priority::High,
                            group_key: None,
                            dedup_key: Some(format!("domain_failing:{}:{day}", l.domain)),
                        },
                    )
                    .await
                    .map_err(|e| JobError::Retryable(e.message))?;
                }
            }
            Ok(())
        })
    }
}
