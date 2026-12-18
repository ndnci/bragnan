//! Automations (T-002): every minute, queue due occurrences and matching events, execute queued
//! runs and record the outcome of the agent runs they started (see `bragnan_automations::engine`).
//! Script automations run their approved program in the code sandbox (ADR-0066).

use bragnan_agent::runs::{self, StartRun};
use bragnan_agent::sandbox_features::{self, Features};
use bragnan_automations::engine::{self, RunStarter, ScriptFuture, StartFuture};
use bragnan_automations::script;
use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{Db, Scope};
use bragnan_queue::{ClaimedJob, Handler, HandlerFuture, JobContext, JobError};
use bragnan_sandbox::RunRequest;
use bragnan_sandbox::client::SandboxClient;
use uuid::Uuid;

pub const TICK_KIND: &str = "automations.tick";

/// Starts agent runs for automations: the same path as a message from the user, marked as coming
/// from the automation (so its changes never trigger other automations).
pub struct AgentStarter {
    pub db: Db,
    pub sandbox: Option<SandboxClient>,
    /// The sandbox features until an administrator chooses (ADR-0045).
    pub initial: Features,
}

fn refused(code: &str) -> Error {
    Error {
        kind: ErrorKind::Forbidden,
        ..Error::field("sandbox", code)
    }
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

    /// The program reaches only its approved sites that the instance allows as well, and none
    /// when the instance gives the sandbox no internet access.
    fn run_script<'a>(&'a self, mut req: RunRequest) -> ScriptFuture<'a> {
        Box::pin(async move {
            let Some(sandbox) = &self.sandbox else {
                return Err(refused("missing"));
            };
            if let Some(approved) = req.allow.take() {
                let pool = self.db.system();
                if !sandbox_features::for_instance(pool, self.initial).await?.internet {
                    return Err(refused("internet_off"));
                }
                let instance: Option<Option<Vec<String>>> =
                    bragnan_db::sqlx::query_scalar("SELECT sandbox_sites FROM instance_settings")
                        .fetch_optional(pool)
                        .await
                        .map_err(bragnan_db::db_err)?;
                let sites = script::allowed_sites(&approved, instance.flatten().as_deref());
                req.network = !sites.is_empty();
                req.allow = (!sites.is_empty()).then_some(sites);
            }
            sandbox.run(&req).await
        })
    }
}

pub struct Tick {
    pub sandbox: Option<SandboxClient>,
    pub initial: Features,
}

impl Handler for Tick {
    fn kind(&self) -> &'static str {
        TICK_KIND
    }

    fn handle(&self, _job: ClaimedJob, ctx: JobContext) -> HandlerFuture {
        let (sandbox, initial) = (self.sandbox.clone(), self.initial);
        Box::pin(async move {
            let db = ctx.db().clone();
            let starter = AgentStarter {
                db: db.clone(),
                sandbox,
                initial,
            };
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
