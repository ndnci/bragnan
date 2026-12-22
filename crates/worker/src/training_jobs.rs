//! Training (ADR-0114): one job for each step, so that a worker that restarts goes on where it was, and one
//! for each use of a model. A robot that learns takes its turn with the tables.
//!
//! The worker runs a few jobs at once, conversations included: at most one step and one use at a time, so
//! that people training models never keep the others from talking to Bragnan.

use std::sync::Arc;

use bragnan_agent::robots;
use bragnan_agent::sandbox_features::{self, Features};
use bragnan_agent::training::{self, Desk, PREDICT_KIND, STEP_KIND};
use bragnan_db::Scope;
use bragnan_files::{Limits, Stores};
use bragnan_queue::{ClaimedJob, Handler, HandlerFuture, JobContext, JobError};
use bragnan_sandbox::client::SandboxClient;
use serde::Deserialize;
use tokio::sync::Semaphore;
use uuid::Uuid;

static STEPS: Semaphore = Semaphore::const_new(1);
static USES: Semaphore = Semaphore::const_new(1);

/// What both jobs work with.
#[derive(Clone)]
pub struct Training {
    pub sandbox: Option<SandboxClient>,
    pub stores: Arc<Stores>,
    pub limits: Limits,
    /// The features on until an administrator chooses.
    pub initial: Features,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Work {
    Step,
    Predict,
    Robot,
}

#[derive(Deserialize)]
struct Asked {
    user_id: Uuid,
    id: Uuid,
}

impl Training {
    async fn work(self, job: ClaimedJob, ctx: JobContext, what: Work) -> Result<(), JobError> {
        let asked: Asked =
            serde_json::from_value(job.payload.clone()).map_err(|e| JobError::Permanent(e.to_string()))?;
        let tenant_id = job
            .tenant_id
            .ok_or_else(|| JobError::Permanent("no tenant".into()))?;
        let Some(client) = self.sandbox else {
            return Err(JobError::Permanent("the code sandbox is not set up".into()));
        };
        let retry = |e: bragnan_core::Error| JobError::Retryable(e.message);
        let scope = Scope {
            tenant_id,
            user_id: asked.user_id,
        };
        let Ok(_turn) = (if what == Work::Predict { &USES } else { &STEPS }).try_acquire() else {
            return training::later(&ctx.queue, scope, &job.kind, asked.id)
                .await
                .map_err(retry);
        };
        let on = sandbox_features::for_instance(ctx.db().system(), self.initial)
            .await
            .map_err(retry)?;
        let desk = Desk {
            db: ctx.db(),
            client: &client,
            stores: &self.stores,
            limits: self.limits,
            workshop: on.workshop,
            scope,
        };
        let work = async {
            match what {
                Work::Step => desk.step(asked.id).await,
                Work::Predict => desk.predict(asked.id).await,
                Work::Robot => robots::step(&desk, asked.id).await,
            }
        };
        let done = tokio::select! {
            r = work => r,
            // The worker stops: the step starts again in the next one.
            () = ctx.cancel.cancelled() => return Err(JobError::Retryable("the worker stopped".into())),
        };
        let Err(e) = done else { return Ok(()) };
        // The last attempt says so to the person instead of leaving it unfinished.
        if job.attempts >= job.max_attempts {
            match what {
                Work::Step => desk.give_up(asked.id).await,
                Work::Predict => desk.cannot(asked.id, "unavailable").await,
                Work::Robot => robots::give_up(&desk, asked.id).await,
            }
            .map_err(retry)?;
        }
        Err(retry(e))
    }
}

pub struct Step(pub Training);

impl Handler for Step {
    fn kind(&self) -> &'static str {
        STEP_KIND
    }

    fn handle(&self, job: ClaimedJob, ctx: JobContext) -> HandlerFuture {
        Box::pin(self.0.clone().work(job, ctx, Work::Step))
    }
}

pub struct Predict(pub Training);

impl Handler for Predict {
    fn kind(&self) -> &'static str {
        PREDICT_KIND
    }

    fn handle(&self, job: ClaimedJob, ctx: JobContext) -> HandlerFuture {
        Box::pin(self.0.clone().work(job, ctx, Work::Predict))
    }
}

pub struct Robot(pub Training);

impl Handler for Robot {
    fn kind(&self) -> &'static str {
        robots::STEP_KIND
    }

    fn handle(&self, job: ClaimedJob, ctx: JobContext) -> HandlerFuture {
        Box::pin(self.0.clone().work(job, ctx, Work::Robot))
    }
}
