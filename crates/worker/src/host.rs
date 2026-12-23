//! Bragnan watches the server it runs on (ADR-0127). When the server suffers, whatever the reason, its own
//! optional work ([`bragnan_queue::OPTIONAL_KINDS`]) waits first, Health says so, and administrators are
//! told. They are also told, once, when the code sandbox turned itself off.
//!
//! It takes minutes of trouble to start waiting, and more minutes of calm to start again: a build or a
//! backup is no reason.

use std::time::Duration;

use bragnan_core::host::{Cause, Sample, own_memory};
use bragnan_db::{Db, db_err, sqlx, tries};
use bragnan_notify::{New, Priority, notify_system, text};
use bragnan_sandbox::client::SandboxClient;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

const EVERY: Duration = Duration::from_secs(15);
/// How long the trouble lasts before the optional work waits, and the calm before it goes on.
const TROUBLE: Duration = Duration::from_secs(120);
const CALM: Duration = Duration::from_secs(300);
/// Under which the sandbox's failure is remembered, so that it is told once.
pub const SANDBOX: &str = "sandbox";

/// Follows the samples; says when the optional work must wait.
#[derive(Debug, Default)]
struct Watch {
    strained: Option<Cause>,
    /// Since when the other state is seen.
    turning: Option<Instant>,
}

impl Watch {
    /// The cause while the optional work must wait.
    fn see(&mut self, s: &Sample, own: Option<f64>, now: Instant) -> Option<Cause> {
        let seen = s.trouble(own, self.strained.is_some());
        if seen.is_some() == self.strained.is_some() {
            self.turning = None;
        } else {
            let since = *self.turning.get_or_insert(now);
            let needed = if seen.is_some() { TROUBLE } else { CALM };
            if now.duration_since(since) >= needed {
                self.strained = seen;
                self.turning = None;
            }
        }
        self.strained
    }
}

/// Runs for as long as the worker does.
pub async fn watch(db: Db, worker_id: String, sandbox: Option<SandboxClient>, shutdown: CancellationToken) {
    let mut watch = Watch::default();
    // A worker that was killed takes up what the one before it saw.
    if recorded(&db).await {
        watch.strained = Some(Cause::Load);
    }
    let mut tick = tokio::time::interval(EVERY);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut round = 0u32;
    loop {
        tokio::select! {
            () = shutdown.cancelled() => return,
            _ = tick.tick() => {}
        }
        round = round.wrapping_add(1);
        let own = own_memory();
        if own.is_some_and(|o| o >= 75.0) && round % 4 == 1 {
            log_memory(&db, &worker_id, own.unwrap_or_default()).await;
        }
        if let Some(s) = Sample::read() {
            let before = watch.strained;
            let now = watch.see(&s, own, Instant::now());
            if let Err(e) = record(&db, before, now, &s).await {
                tracing::warn!(error = %e.message, "the state of the server was not recorded");
            }
        }
        if round % 4 == 1
            && let Some(client) = &sandbox
            && let Err(e) = tell_sandbox(&db, client).await
        {
            tracing::warn!(error = %e.message, "administrators were not told about the sandbox");
        }
    }
}

async fn recorded(db: &Db) -> bool {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM host_strain WHERE seen_at > now() - interval '3 minutes')",
    )
    .fetch_one(db.system())
    .await
    .unwrap_or(false)
}

/// Which jobs run while the worker gets close to its memory limit: what to look at if it is killed.
async fn log_memory(db: &Db, worker_id: &str, percent: f64) {
    let kinds: Vec<String> = sqlx::query_scalar(
        "SELECT kind || CASE WHEN count(*) > 1 THEN ' ×' || count(*) ELSE '' END
         FROM jobs WHERE status = 'running' AND locked_by = $1 GROUP BY kind ORDER BY kind",
    )
    .bind(worker_id)
    .fetch_all(db.system())
    .await
    .unwrap_or_default();
    tracing::warn!(percent = percent.round(), running = %kinds.join(", "), "this worker is close to its memory limit");
}

async fn record(
    db: &Db,
    before: Option<Cause>,
    now: Option<Cause>,
    s: &Sample,
) -> Result<(), bragnan_core::Error> {
    let Some(cause) = now else {
        if before.is_some() {
            sqlx::query("DELETE FROM host_strain")
                .execute(db.system())
                .await
                .map_err(db_err)?;
            tracing::info!("the server is well again: the optional work goes on");
        }
        return Ok(());
    };
    sqlx::query(
        "INSERT INTO host_strain (cause, load, cores, memory_free) VALUES ($1, $2, $3, $4)
         ON CONFLICT (singleton) DO UPDATE SET cause = EXCLUDED.cause, load = EXCLUDED.load, cores = EXCLUDED.cores,
             memory_free = EXCLUDED.memory_free, seen_at = now()",
    )
    .bind(cause.as_str())
    .bind(s.load)
    .bind(i32::try_from(s.cores).unwrap_or(i32::MAX))
    .bind(s.memory_free)
    .execute(db.system())
    .await
    .map_err(db_err)?;
    if before.is_none() {
        tracing::warn!(
            cause = cause.as_str(),
            load = s.load,
            cores = s.cores,
            memory_free = s.memory_free.round(),
            "the server suffers: the optional work waits"
        );
        let day = time::OffsetDateTime::now_utc().date();
        tell(db, "instance.strain", &format!("strain:{day}"), |t| {
            let body = match cause {
                Cause::Load => text::fill(
                    t.strain_load,
                    &[
                        ("load", &format!("{:.0}", s.load)),
                        ("cores", &s.cores.to_string()),
                    ],
                ),
                Cause::Memory => t.strain_memory.to_owned(),
                Cause::Worker => t.strain_worker.to_owned(),
            };
            (t.strain_title.to_owned(), body)
        })
        .await?;
    }
    Ok(())
}

/// Tells administrators once that the sandbox is off, and forgets it when it works again.
async fn tell_sandbox(db: &Db, client: &SandboxClient) -> Result<(), bragnan_core::Error> {
    // One that does not answer is Health's to show: it may only be starting.
    let Ok(health) = client.health().await else {
        return Ok(());
    };
    match (health.starts, health.off) {
        (Some(true), _) => tries::worked(db.system(), SANDBOX).await,
        (_, Some(off)) => {
            if tries::may(db.system(), SANDBOX).await?
                && tries::failed(db.system(), SANDBOX, &off.why, tries::ONCE).await?
            {
                tell(
                    db,
                    "instance.sandbox_off",
                    &format!("sandbox_off:{}", off.since),
                    |t| {
                        (
                            t.sandbox_off_title.to_owned(),
                            text::fill(t.sandbox_off_body, &[("reason", &off.why)]),
                        )
                    },
                )
                .await?;
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

/// One notification per administrator, in their language; it opens Health.
async fn tell(
    db: &Db,
    kind: &'static str,
    once: &str,
    words: impl Fn(&text::Texts) -> (String, String),
) -> Result<(), bragnan_core::Error> {
    for (id, locale) in
        bragnan_db::who_can(db.system(), bragnan_core::access::Capability::Server, None).await?
    {
        let (title, body) = words(text::texts(&locale));
        notify_system(
            db.system(),
            New {
                user_id: id,
                kind,
                title,
                body: Some(body),
                subject: serde_json::json!({ "kind": "health" }),
                priority: Priority::High,
                group_key: None,
                dedup_key: Some(once.to_owned()),
            },
        )
        .await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(load: f64, memory_free: f64) -> Sample {
        Sample {
            load,
            cores: 4,
            memory_free,
            memory_stall: 0.0,
        }
    }

    #[test]
    fn trouble_must_last_and_calm_even_more() {
        let mut w = Watch::default();
        let start = Instant::now();
        let mut at = 0;
        let mut see = |w: &mut Watch, s: Sample, secs: u64| {
            at += secs;
            w.see(&s, None, start + Duration::from_secs(at))
        };
        // The load of the incident: 320 on four processors.
        assert_eq!(see(&mut w, sample(320.0, 40.0), 15), None);
        assert_eq!(see(&mut w, sample(320.0, 40.0), 60), None);
        // A moment of calm starts the count again.
        assert_eq!(see(&mut w, sample(1.0, 40.0), 15), None);
        assert_eq!(see(&mut w, sample(320.0, 40.0), 15), None);
        assert_eq!(see(&mut w, sample(320.0, 40.0), 120), Some(Cause::Load));
        // Better, not well: it goes on waiting.
        assert_eq!(see(&mut w, sample(8.0, 40.0), 600), Some(Cause::Load));
        assert_eq!(see(&mut w, sample(2.0, 40.0), 15), Some(Cause::Load));
        assert_eq!(see(&mut w, sample(2.0, 40.0), 299), Some(Cause::Load));
        assert_eq!(see(&mut w, sample(2.0, 40.0), 1), None);
    }

    #[test]
    fn each_cause_is_named() {
        assert_eq!(sample(1.0, 3.0).trouble(None, false), Some(Cause::Memory));
        assert_eq!(sample(12.0, 50.0).trouble(None, false), Some(Cause::Load));
        assert_eq!(sample(1.0, 50.0).trouble(Some(90.0), false), Some(Cause::Worker));
        assert_eq!(sample(11.0, 50.0).trouble(Some(50.0), false), None);
    }
}
