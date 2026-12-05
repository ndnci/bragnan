//! Automations (T-002): every minute, queue due occurrences and matching events, execute queued
//! runs and record the outcome of the agent runs they started (see `bragnan_automations::engine`).

use bragnan_agent::runs::{self, StartRun};
use bragnan_automations::engine::{self, RunStarter, StartFuture};
use bragnan_db::{Db, Scope};
use bragnan_queue::{ClaimedJob, Handler, HandlerFuture, JobContext, JobError};
use uuid::Uuid;

pub const TICK_KIND: &str = "automations.tick";

/// Starts agent runs for automations: the same path as a message from the user, marked as coming
/// from the automation (so its changes never trigger other automations).
pub struct AgentStarter {
    pub db: Db,
}

impl RunStarter for AgentStarter {
    fn start<'a>(&'a self, scope: Scope, text: String, automation: (Uuid, Uuid)) -> StartFuture<'a> {
        Box::pin(async move {
            let (run, _) = runs::start(
                &self.db,
                scope,
                StartRun {
                    text,
                    new_topic: true,
                    automation: Some(automation),
                    attachments: Vec::new(),
                    ..Default::default()
                },
            )
            .await?;
            Ok(run.id)
        })
    }
}

pub struct Tick;

impl Handler for Tick {
    fn kind(&self) -> &'static str {
        TICK_KIND
    }

    fn handle(&self, _job: ClaimedJob, ctx: JobContext) -> HandlerFuture {
        Box::pin(async move {
            let db = ctx.db().clone();
            let starter = AgentStarter { db: db.clone() };
            let s = engine::tick(&db, &starter)
                .await
                .map_err(|e| JobError::Retryable(e.to_string()))?;
            if s.queued + s.succeeded + s.started + s.skipped + s.retried + s.failed > 0 {
                tracing::info!(
                    queued = s.queued,
                    succeeded = s.succeeded,
                    started = s.started,
                    skipped = s.skipped,
                    retried = s.retried,
                    failed = s.failed,
                    "automations"
                );
            }
            Ok(())
        })
    }
}
