//! The code sandbox's images pulled on demand (ADR-0045): by the controller while the browser, apps in
//! Rust or the workshop (ADR-0090) are on, removed when they are off. Queued on each change of the
//! features, at the start of the worker and every hour, so an image of a new version comes after an
//! update. People who asked for a feature that is on now are told (ADR-0091): the code sandbox itself
//! is installed on the server, not turned on from a screen.

use std::collections::BTreeMap;
use std::time::Duration;

use bragnan_agent::feature_requests;
use bragnan_agent::sandbox_features::{self, Features};
use bragnan_core::access::Capability;
use bragnan_core::error::Error;
use bragnan_db::{Db, db_err, sqlx};
use bragnan_notify::{New, Priority, notify_system, text};
use bragnan_queue::{ClaimedJob, Handler, HandlerFuture, JobContext, JobError};
use bragnan_sandbox::client::SandboxClient;
use bragnan_sandbox::limits::{Report, Source};
use tokio_util::sync::CancellationToken;

pub use sandbox_features::BUILD_IMAGE_KIND;

pub struct BuildImage {
    pub sandbox: Option<SandboxClient>,
    /// What the instance has besides the sandbox: who asked for it is told.
    pub setup: feature_requests::Setup,
    /// The environment's features, which apply until an administrator chooses.
    pub initial: Features,
}

impl Handler for BuildImage {
    fn kind(&self) -> &'static str {
        BUILD_IMAGE_KIND
    }

    fn handle(&self, job: ClaimedJob, ctx: JobContext) -> HandlerFuture {
        let sandbox = self.sandbox.clone();
        let initial = self.initial;
        let setup = self.setup.clone();
        // An administrator just asked: what failed before is tried at once.
        let again = job.payload["again"] == true;
        Box::pin(async move {
            sandbox_features::reconcile_images(ctx.db().system(), initial, sandbox.as_ref(), again)
                .await
                .map_err(|e| JobError::Retryable(e.message))?;
            let on = sandbox_features::for_instance(ctx.db().system(), initial)
                .await
                .map_err(|e| JobError::Retryable(e.message))?;
            let here = feature_requests::Here {
                features: on,
                sandbox: sandbox.is_some(),
                setup,
            };
            feature_requests::settle(ctx.db(), None, &here)
                .await
                .map_err(|e| JobError::Retryable(e.message))
        })
    }
}

/// How often the controller is given its limits again: it forgets them when it starts.
const EVERY: Duration = Duration::from_secs(60);

/// Brings the limits set in the app to the sandbox's controller (ADR-0133), until `stop`: a worker with other
/// settings takes over then. It needs no end: one light request, that starts nothing and leaves nothing
/// behind; a controller that does not answer is Health's to show.
pub async fn follow_limits(db: Db, sandbox: Option<SandboxClient>, stop: CancellationToken) {
    let Some(sandbox) = sandbox else { return };
    let mut tick = tokio::time::interval(EVERY);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            () = stop.cancelled() => return,
            _ = tick.tick() => {}
        }
        let told = match sandbox.bring_limits().await {
            Ok(Some(report)) => advise(&db, &report).await,
            // A controller of an earlier version, until it is updated too.
            Ok(None) => Ok(()),
            Err(e) => {
                tracing::debug!(error = %e.message, "the sandbox was not given its limits");
                Ok(())
            }
        };
        if let Err(e) = told {
            tracing::warn!(error = %e.message, "administrators were not told about the sandbox's limits");
        }
    }
}

type Advice = BTreeMap<String, f64>;

/// The memory a server reports moves a little from one start to the next: that is no other server.
const SAME: f64 = 0.1;

/// What to remember for the limits set by hand, and whether the recommendation is another one now.
fn compare(before: &Advice, report: &Report) -> (Advice, bool) {
    let mut other = false;
    let now = report
        .limits
        .iter()
        .filter(|l| l.source == Source::App)
        .map(|l| {
            let kept = match before.get(&l.key) {
                Some(b) if (b - l.recommended).abs() <= b.abs() * SAME => *b,
                Some(_) => {
                    other = true;
                    l.recommended
                }
                None => l.recommended,
            };
            (l.key.clone(), kept)
        })
        .collect();
    (now, other)
}

/// Tells administrators, once, that the server recommends something else than when they set a limit.
pub async fn advise(db: &Db, report: &Report) -> Result<(), Error> {
    let known: serde_json::Value = sqlx::query_scalar("SELECT sandbox_advice FROM instance_settings")
        .fetch_optional(db.system())
        .await
        .map_err(db_err)?
        .unwrap_or_default();
    let before: Advice = serde_json::from_value(known.clone()).unwrap_or_default();
    let (now, other) = compare(&before, report);
    if now == before {
        return Ok(());
    }
    // Several workers may see it: the first one tells.
    let mine = sqlx::query("UPDATE instance_settings SET sandbox_advice = $1 WHERE sandbox_advice = $2")
        .bind(serde_json::json!(now))
        .bind(known)
        .execute(db.system())
        .await
        .map_err(db_err)?
        .rows_affected()
        > 0;
    if !(mine && other) {
        return Ok(());
    }
    for (id, locale) in bragnan_db::who_can(db.system(), Capability::Server, None).await? {
        let t = text::texts(&locale);
        notify_system(
            db.system(),
            New {
                user_id: id,
                kind: "instance.sandbox_limits",
                title: t.sandbox_limits_title.to_owned(),
                body: Some(t.sandbox_limits_body.to_owned()),
                subject: serde_json::json!({ "kind": "settings", "id": "instance" }),
                priority: Priority::Normal,
                group_key: None,
                dedup_key: None,
            },
        )
        .await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use bragnan_sandbox::limits::State;

    use super::*;

    fn report(limits: &[(&str, Source, f64)]) -> Report {
        Report {
            memory_mb: 8000,
            cpus: 4.0,
            limits: limits
                .iter()
                .map(|(key, source, recommended)| State {
                    key: (*key).into(),
                    value: 1.0,
                    source: *source,
                    recommended: *recommended,
                    min: 1.0,
                    max: 64.0,
                })
                .collect(),
        }
    }

    #[test]
    fn only_another_server_under_a_limit_set_by_hand_is_told() {
        let set = |r| report(&[("runs", Source::App, r), ("workshops", Source::Auto, r)]);
        let (first, other) = compare(&Advice::new(), &set(2.0));
        assert_eq!(first, [("runs".to_owned(), 2.0)].into());
        assert!(!other, "setting a limit is no news");
        assert!(!compare(&first, &set(2.0)).1);
        let (next, other) = compare(&first, &set(8.0));
        assert!(other);
        assert!(!compare(&next, &set(8.0)).1, "told once");
        // What follows the server again is forgotten.
        assert!(
            compare(&next, &report(&[("runs", Source::Auto, 8.0)]))
                .0
                .is_empty()
        );
    }

    #[test]
    fn a_little_less_memory_after_a_restart_is_no_other_server() {
        let set = |r| report(&[("workshop_memory_mb", Source::App, r)]);
        let (first, _) = compare(&Advice::new(), &set(1966.0));
        let (second, other) = compare(&first, &set(1960.0));
        assert!(!other);
        // It does not drift either: what was told stays the reference.
        assert_eq!(first, second);
    }
}
