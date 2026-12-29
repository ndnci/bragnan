//! Trying again, a limited number of times (ADR-0127). Whatever Bragnan does again by itself after a
//! failure asks [`may`] first and says how it went ([`failed`], [`worked`]): each failure in a row
//! makes the next try later, and after the last one nothing is tried until something changes. That is a
//! new version, somebody who asks or who changed the settings of what failed ([`forget`]), or a success.
//! A restart is not a change: a worker that is killed again and again would start over each time.
//!
//! A job's own attempts (`bragnan-queue`) are already limited; this is for what starts them again.

use std::time::Duration;

use bragnan_core::Error;
use sqlx::PgPool;
use time::OffsetDateTime;

use crate::db_err;

const MINUTE: u64 = 60;
const HOUR: u64 = 3600;

/// The wait after each failure in a row; after the last, no more.
#[derive(Debug, Clone, Copy)]
pub struct Waits(&'static [u64]);

/// Not tried again by itself: what is remembered so that it is told once.
pub const ONCE: Waits = Waits(&[]);
/// Something light that often comes back by itself: a server that restarts, a provider that is down.
pub const PATIENT: Waits = Waits(&[
    5 * MINUTE,
    15 * MINUTE,
    HOUR,
    3 * HOUR,
    6 * HOUR,
    12 * HOUR,
    24 * HOUR,
    24 * HOUR,
]);
/// Something somebody waits for, cut short by a restart.
pub const SOON: Waits = Waits(&[MINUTE, 10 * MINUTE, HOUR]);
/// An outside service that is asked for much, and says to wait or does not answer, while somebody waits for the end.
pub const SERVICE: Waits = Waits(&[
    MINUTE / 2,
    2 * MINUTE,
    10 * MINUTE,
    30 * MINUTE,
    HOUR,
    3 * HOUR,
]);
/// Something that costs a download, much memory or the start of a container.
pub const COSTLY: Waits = Waits(&[HOUR, 6 * HOUR]);

impl Waits {
    /// How long to wait after this many failures in a row; `None`: no more.
    fn after(self, failures: i32) -> Option<Duration> {
        let n = usize::try_from(failures).ok()?.checked_sub(1)?;
        self.0.get(n).map(|s| Duration::from_secs(*s))
    }
}

/// Something that failed.
#[derive(Debug, Clone, PartialEq, Eq, sqlx::FromRow)]
pub struct Tried {
    pub key: String,
    pub kind: String,
    pub failures: i32,
    pub error: String,
    pub first_at: OffsetDateTime,
    pub last_at: OffsetDateTime,
    /// Absent: not tried again until something changes.
    pub next_at: Option<OffsetDateTime>,
}

/// The version of Bragnan that tries.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The kind of a key: what comes before its identifier.
fn kind(key: &str) -> &str {
    key.split(':').next().unwrap_or(key)
}

/// Whether to try now.
pub async fn may(pool: &PgPool, key: &str) -> Result<bool, Error> {
    let held: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM tries WHERE key = $1 AND version = $2 AND (next_at IS NULL OR next_at > now()))",
    )
    .bind(key)
    .bind(VERSION)
    .fetch_one(pool)
    .await
    .map_err(db_err)?;
    Ok(!held)
}

/// When to try again; nothing when it is now, or not by itself any more.
pub async fn next_at(pool: &PgPool, key: &str) -> Result<Option<OffsetDateTime>, Error> {
    sqlx::query_scalar("SELECT next_at FROM tries WHERE key = $1 AND version = $2")
        .bind(key)
        .bind(VERSION)
        .fetch_optional(pool)
        .await
        .map(Option::flatten)
        .map_err(db_err)
}

/// Among these keys, those not to try now.
pub async fn held(pool: &PgPool, keys: &[String]) -> Result<Vec<String>, Error> {
    sqlx::query_scalar(
        "SELECT key FROM tries WHERE key = ANY ($1) AND version = $2 AND (next_at IS NULL OR next_at > now())",
    )
    .bind(keys)
    .bind(VERSION)
    .fetch_all(pool)
    .await
    .map_err(db_err)
}

/// Records a failure. Returns `true` when it was the last try: the moment to tell somebody, once.
pub async fn failed(pool: &PgPool, key: &str, error: &str, waits: Waits) -> Result<bool, Error> {
    let error: String = error.chars().take(300).collect();
    let failures: i32 = sqlx::query_scalar(
        "INSERT INTO tries (key, kind, error, version) VALUES ($1, $2, $3, $4)
         ON CONFLICT (key) DO UPDATE SET error = EXCLUDED.error, last_at = now(), version = EXCLUDED.version,
             failures = CASE WHEN tries.version = EXCLUDED.version THEN tries.failures + 1 ELSE 1 END,
             first_at = CASE WHEN tries.version = EXCLUDED.version THEN tries.first_at ELSE now() END
         RETURNING failures",
    )
    .bind(key)
    .bind(kind(key))
    .bind(&error)
    .bind(VERSION)
    .fetch_one(pool)
    .await
    .map_err(db_err)?;
    let wait = waits.after(failures);
    sqlx::query("UPDATE tries SET next_at = now() + make_interval(secs => $2) WHERE key = $1")
        .bind(key)
        .bind(wait.map(|w| w.as_secs_f64()))
        .execute(pool)
        .await
        .map_err(db_err)?;
    let last = wait.is_none() && failures as usize == waits.0.len() + 1;
    if last {
        tracing::warn!(key, failures, %error, "failed too many times: not tried again until something changes");
    }
    Ok(last)
}

/// Counts a try before it is made, for heavy work that can take the whole process down: a worker killed
/// for its memory says nothing afterwards. [`worked`] erases it, [`explain`] says what went wrong.
pub async fn begin(pool: &PgPool, key: &str, waits: Waits) -> Result<bool, Error> {
    failed(pool, key, "interrupted", waits).await
}

/// Why the try that [`begin`] counted failed.
pub async fn explain(pool: &PgPool, key: &str, error: &str) -> Result<(), Error> {
    sqlx::query("UPDATE tries SET error = left($2, 300) WHERE key = $1")
        .bind(key)
        .bind(error)
        .execute(pool)
        .await
        .map(|_| ())
        .map_err(db_err)
}

/// It worked, or it is not wanted any more, or somebody changed it: the next try is a first one.
pub async fn forget(pool: &PgPool, key: &str) -> Result<(), Error> {
    sqlx::query("DELETE FROM tries WHERE key = $1")
        .bind(key)
        .execute(pool)
        .await
        .map(|_| ())
        .map_err(db_err)
}

/// It worked.
pub async fn worked(pool: &PgPool, key: &str) -> Result<(), Error> {
    forget(pool, key).await
}

/// An administrator asks to try everything again. What is only remembered so that it is told once stays.
pub async fn forget_all(pool: &PgPool) -> Result<u64, Error> {
    sqlx::query("DELETE FROM tries WHERE kind <> 'sandbox'")
        .execute(pool)
        .await
        .map(|r| r.rows_affected())
        .map_err(db_err)
}

/// What is no longer tried, the oldest first.
pub async fn stopped(pool: &PgPool) -> Result<Vec<Tried>, Error> {
    sqlx::query_as(
        "SELECT key, kind, failures, error, first_at, last_at, next_at FROM tries
         WHERE next_at IS NULL AND version = $1 AND kind <> 'sandbox' ORDER BY first_at LIMIT 100",
    )
    .bind(VERSION)
    .fetch_all(pool)
    .await
    .map_err(db_err)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waits_grow_then_end() {
        for w in [PATIENT, SOON, COSTLY] {
            assert!(w.0.windows(2).all(|p| p[0] <= p[1]));
            let n = w.0.len() as i32;
            assert_eq!(w.after(1), Some(Duration::from_secs(w.0[0])));
            assert_eq!((w.after(n + 1), w.after(n + 500)), (None, None));
        }
        assert_eq!(
            (kind("mail:abc"), kind("python_runtime")),
            ("mail", "python_runtime")
        );
    }
}
