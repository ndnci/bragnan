//! The count of installations (ADR-0125): once a week, and when the version changed, a random number made
//! for this only and the version that runs, to the people who make Bragnan, with a proof that costs a few seconds of calculation. Only
//! where an administrator said yes.

use bragnan_core::config::{Config, InstallCount};
use bragnan_core::error::Error;
use bragnan_core::install_proof;
use bragnan_db::{Db, db_err, sqlx};
use bragnan_queue::{ClaimedJob, Handler, HandlerFuture, JobContext, JobError};
use serde::Serialize;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

pub const COUNT_KIND: &str = "installs.count";

/// Between two messages of one version. Another version is said at once: when one has a security hole, the
/// people who correct it see how many still run it.
pub const EVERY: Duration = Duration::days(7);
/// After one that did not arrive.
pub const AGAIN: Duration = Duration::days(1);
const VERSION: &str = env!("CARGO_PKG_VERSION");
const TIMEOUT: std::time::Duration = std::time::Duration::from_secs(20);

/// Exactly what is sent: nothing else leaves.
#[derive(Debug, Serialize)]
struct Sent<'a> {
    id: Uuid,
    version: &'a str,
    week: &'a str,
    proof: u64,
}

/// Where it goes, and how hard its proof is ([`install_proof::BITS`]; less in a test).
#[derive(Clone)]
pub struct Count(pub InstallCount, pub u32);

impl Count {
    pub fn from_config(cfg: &Config) -> Self {
        Self(cfg.install_count.clone(), install_proof::BITS)
    }

    /// Whether something was sent.
    pub async fn tick(&self, db: &Db, now: OffsetDateTime) -> Result<bool, Error> {
        if self.0.on != Some(true) {
            // Another number from now on: what was sent under the old one is nobody's any more.
            sqlx::query(
                "UPDATE install_count SET id = gen_random_uuid(), sent_at = NULL, tried_at = NULL, failed = NULL,
                        week = NULL, proof = NULL, sent_version = NULL, tried_version = NULL
                  WHERE tried_at IS NOT NULL",
            )
            .execute(db.system())
            .await
            .map_err(db_err)?;
            return Ok(false);
        }
        let Some(url) = &self.0.url else { return Ok(false) };
        // Written before the sending: two workers never send at once.
        let id: Option<Uuid> = sqlx::query_scalar(
            "UPDATE install_count SET tried_at = $1, tried_version = $4
              WHERE (tried_at IS NULL OR tried_at <= $2 OR tried_version IS DISTINCT FROM $4)
                AND (sent_at IS NULL OR sent_at <= $3 OR sent_version IS DISTINCT FROM $4)
              RETURNING id",
        )
        .bind(now)
        .bind(now - AGAIN)
        .bind(now - EVERY)
        .bind(VERSION)
        .fetch_optional(db.system())
        .await
        .map_err(db_err)?;
        let Some(id) = id else { return Ok(false) };
        let week = install_proof::week(now);
        let (of, bits) = (week.clone(), self.1);
        let proof = tokio::task::spawn_blocking(move || install_proof::find(id, VERSION, &of, bits))
            .await
            .map_err(Error::internal)?;
        let message = Sent {
            id,
            version: VERSION,
            week: &week,
            proof,
        };
        let failed = send(url, &message).await.err();
        sqlx::query(
            "UPDATE install_count SET failed = $1, sent_at = CASE WHEN $1 IS NULL THEN $2 ELSE sent_at END,
                    sent_version = CASE WHEN $1 IS NULL THEN $5 ELSE sent_version END, week = $3, proof = $4",
        )
        .bind(failed)
        .bind(now)
        .bind(&week)
        .bind(i64::try_from(proof).unwrap_or(i64::MAX))
        .bind(VERSION)
        .execute(db.system())
        .await
        .map_err(db_err)?;
        Ok(failed.is_none())
    }
}

async fn send(url: &str, message: &Sent<'_>) -> Result<(), &'static str> {
    let client = reqwest::Client::builder()
        .timeout(TIMEOUT)
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| "unreachable")?;
    match client.post(url).json(message).send().await {
        Ok(r) if r.status().is_success() => Ok(()),
        Ok(_) => Err("refused"),
        Err(_) => Err("unreachable"),
    }
}

impl Handler for Count {
    fn kind(&self) -> &'static str {
        COUNT_KIND
    }

    fn handle(&self, _job: ClaimedJob, ctx: JobContext) -> HandlerFuture {
        let it = self.clone();
        Box::pin(async move {
            it.tick(ctx.db(), OffsetDateTime::now_utc())
                .await
                .map(|_| ())
                .map_err(|e| JobError::Retryable(e.to_string()))
        })
    }
}
