//! Automations (T-002): every minute, queue due occurrences and matching events, execute queued
//! runs and record the outcome of the agent runs they started (see `bragnan_automations::engine`).
//! Script automations run their approved program in the code sandbox (ADR-0066).

use std::future::Future;
use std::pin::Pin;

use bragnan_agent::RUN_QUEUE;
use bragnan_agent::memory::Embedders;
use bragnan_agent::program_uses::Desk;
use bragnan_agent::runs::{self, StartRun};
use bragnan_agent::sandbox_features::{self, Features};
use bragnan_agent::threads;
use bragnan_agent::tools::Registry;
use bragnan_agent::workshops::Bench;
use bragnan_automations::engine::{self, Program as Asked, RunStarter, ScriptFuture, StartFuture};
use bragnan_automations::script::{self, Place};
use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{Db, Scope, db_err, sqlx};
use bragnan_net::way_out::Written;
use bragnan_queue::{ClaimedJob, Handler, HandlerFuture, JobContext, JobError, NewJob, Queue};
use bragnan_sandbox::asking::Answers;
use bragnan_sandbox::client::SandboxClient;
use bragnan_sandbox::{RunRequest, RunResult};
use bragnan_vault::Envelope;
use bragnan_ways_out::{Tunnels, Use};
use uuid::Uuid;

pub use engine::TICK_KIND;

/// Starts agent runs for automations: the same path as a message from the user, marked as coming
/// from the automation (so its changes never trigger other automations).
pub struct AgentStarter {
    pub db: Db,
    pub queue: Queue,
    pub sandbox: Option<SandboxClient>,
    /// The sandbox features until an administrator chooses (ADR-0045).
    pub initial: Features,
    pub envelope: Envelope,
    /// The service that keeps the tunnels of the ways out open, when there is one.
    pub tunnels: Option<Tunnels>,
    /// The instance has the morning brief.
    pub briefs: bool,
    /// It keeps texts up to date on pages (ADR-0307).
    pub kept_texts: bool,
    /// It has the conversations of the shared spaces (ADR-0271).
    pub spaces: bool,
    /// What the programs may use, among the tools of the assistant (ADR-0290).
    pub tools: Registry,
    pub embedders: Embedders,
}

impl AgentStarter {
    async fn run(
        &self,
        sandbox: &SandboxClient,
        scope: Scope,
        req: &RunRequest,
        of: &Asked,
        answers: Option<&dyn Answers>,
    ) -> Result<RunResult, Error> {
        match (of.place, answers) {
            (Place::Workshop, _) => {
                let bench = Bench {
                    db: &self.db,
                    client: sandbox,
                    scope,
                };
                bench.beside(of.automation_id, req, answers).await
            }
            (Place::Sandbox, Some(answers)) => sandbox.run_asking(req, answers).await,
            (Place::Sandbox, None) => sandbox.run(req).await,
        }
    }

    /// The tools that the role of the person allows (ADR-0096).
    async fn tools(&self, scope: Scope) -> Result<Registry, Error> {
        let mut tx = self.db.scoped(scope).await?;
        let role = bragnan_db::capabilities(&mut tx).await?;
        tx.commit().await.map_err(bragnan_db::db_err)?;
        Ok(self.tools.for_role(role))
    }

    /// The way out of the programs of the owner (ADR-0137). One that does not open now is tried later with
    /// the program: nothing goes directly in its place.
    async fn way_out(&self, scope: Scope) -> Result<Option<Written>, Error> {
        let mut tx = self.db.scoped(scope).await?;
        let picked = bragnan_ways_out::pick(&mut tx, &self.envelope, Use::Code).await?;
        drop(tx);
        match picked {
            Some(p) if !p.only_when_refused => match p.open(self.tunnels.as_ref()).await {
                Ok(out) => Ok(Written::of(&out)),
                Err(_) => Err(Error::new(ErrorKind::Unavailable, "The way out does not open.")),
            },
            _ => Ok(None),
        }
    }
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
            let for_space: bool = sqlx::query_scalar(
                "SELECT coalesce((action_config ->> 'for_space')::boolean, false) FROM automations WHERE id = $1",
            )
            .bind(automation.0)
            .fetch_one(self.db.system())
            .await
            .map_err(db_err)?;
            // Turned off since: it never answers its owner alone in place of a space.
            if for_space && !self.spaces {
                return Err(Error {
                    kind: ErrorKind::Forbidden,
                    ..Error::field("for_space", "feature_off")
                });
            }
            let (run, _) = runs::start(
                &self.db,
                scope,
                StartRun {
                    text,
                    new_topic: true,
                    automation: Some(automation),
                    thread: for_space.then_some(threads::Written::Automation(automation.0)),
                    attachments: Vec::new(),
                    ..Default::default()
                },
            )
            .await?;
            Ok(run.id)
        })
    }

    fn briefs(&self) -> bool {
        self.briefs
    }

    fn kept_texts(&self) -> bool {
        self.kept_texts
    }

    fn run_apart<'a>(&'a self, run: Uuid) -> Pin<Box<dyn Future<Output = Result<(), Error>> + Send + 'a>> {
        Box::pin(async move {
            // Once: a program that already did something is not started again because the server restarted.
            let job = NewJob::new(RUN_QUEUE, engine::PROGRAM_KIND, serde_json::json!({ "run": run }))
                .idempotency_key(format!("automations.program:{run}:{}", Uuid::now_v7()))
                .max_attempts(1);
            self.queue.enqueue(job).await.map(drop)
        })
    }

    /// The program reaches only its approved sites that the instance allows as well, and none
    /// when the instance gives the sandbox no internet access.
    fn run_script<'a>(&'a self, scope: Scope, mut req: RunRequest, of: Asked) -> ScriptFuture<'a> {
        Box::pin(async move {
            let Some(sandbox) = &self.sandbox else {
                return Err(refused("missing"));
            };
            let pool = self.db.system();
            let features = sandbox_features::for_instance(pool, self.initial).await?;
            if of.place == Place::Workshop && !(features.workshop && sandbox.workshop()) {
                return Err(refused("no_workshop"));
            }
            if let Some(approved) = req.allow.take() {
                if !features.internet {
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
            if req.network {
                req.out = self.way_out(scope).await?;
            }
            if of.uses.is_empty() {
                return self.run(sandbox, scope, &req, &of, None).await;
            }
            let tools = self.tools(scope).await?;
            let embedder = self.embedders.for_search(&self.db, scope).await;
            let desk = Desk::new(
                &self.db,
                &self.envelope,
                embedder,
                &tools,
                scope,
                of.automation_id,
                of.uses.clone(),
                None,
            )
            .of(of.run);
            let done = self.run(sandbox, scope, &req, &of, Some(&desk)).await;
            let did = desk.end().await?;
            // What it did is not done again: this run is over, whatever stopped it.
            if done.is_err() && did.run.is_some() {
                return Err(refused("interrupted"));
            }
            done
        })
    }
}

/// What the jobs of automations run with.
#[derive(Clone)]
pub struct Tick {
    pub sandbox: Option<SandboxClient>,
    pub initial: Features,
    pub envelope: Envelope,
    pub tunnels: Option<Tunnels>,
    pub briefs: bool,
    pub kept_texts: bool,
    pub spaces: bool,
    pub tools: Registry,
    pub embedders: Embedders,
}

impl Tick {
    fn starter(self, ctx: &JobContext) -> AgentStarter {
        AgentStarter {
            db: ctx.db().clone(),
            queue: ctx.queue.clone(),
            sandbox: self.sandbox,
            initial: self.initial,
            envelope: self.envelope,
            tunnels: self.tunnels,
            briefs: self.briefs,
            kept_texts: self.kept_texts,
            spaces: self.spaces,
            tools: self.tools,
            embedders: self.embedders,
        }
    }
}

/// One program beside its person's workshop (ADR-0234): it may take half an hour, and nothing else waits for it.
pub struct Program(pub Tick);

impl Handler for Program {
    fn kind(&self) -> &'static str {
        engine::PROGRAM_KIND
    }

    fn handle(&self, job: ClaimedJob, ctx: JobContext) -> HandlerFuture {
        let with = self.0.clone();
        Box::pin(async move {
            let run = job.payload["run"]
                .as_str()
                .and_then(|s| Uuid::parse_str(s).ok())
                .ok_or_else(|| JobError::Permanent("no run".into()))?;
            let starter = with.starter(&ctx);
            tokio::select! {
                r = engine::apart(ctx.db(), &starter, run) => r.map_err(|e| JobError::Permanent(e.to_string())),
                // The server stops: the history says that it was interrupted.
                () = ctx.cancel.cancelled() => Ok(()),
            }
        })
    }
}

impl Handler for Tick {
    fn kind(&self) -> &'static str {
        TICK_KIND
    }

    fn handle(&self, _job: ClaimedJob, ctx: JobContext) -> HandlerFuture {
        let with = self.clone();
        Box::pin(async move {
            let db = ctx.db().clone();
            let starter = with.starter(&ctx);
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
