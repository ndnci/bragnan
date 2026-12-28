//! The calls the assistant joins (ADR-0222): one job for each look at a call, so that a worker that restarts goes on where
//! it was. A call ends by itself (`bragnan_agent::meetings`): these looks have an end.

use std::sync::Arc;

use bragnan_agent::meetings::{self, Attendant, STEP_KIND};
use bragnan_agent::tools::meetings::Access;
use bragnan_core::config::Config;
use bragnan_db::Scope;
use bragnan_files::{Limits, Stores};
use bragnan_queue::{ClaimedJob, Handler, HandlerFuture, JobContext, JobError};
use bragnan_vault::Envelope;
use serde::Deserialize;
use tokio::sync::Semaphore;
use uuid::Uuid;

/// The calls looked at together: writing down what was said keeps a place of the worker for a while.
static LOOKS: Semaphore = Semaphore::const_new(2);
const BUSY: std::time::Duration = std::time::Duration::from_secs(3);

#[derive(Clone)]
pub struct Step {
    /// Nothing where the instance joins no call.
    access: Option<Access>,
    envelope: Envelope,
    stores: Arc<Stores>,
    limits: Limits,
}

#[derive(Deserialize)]
struct Asked {
    user_id: Uuid,
    id: Uuid,
}

impl Step {
    pub fn from_config(cfg: &Config, envelope: Envelope, stores: Arc<Stores>) -> Self {
        Self {
            access: crate::sound::of_calls(cfg),
            envelope,
            stores,
            limits: Limits {
                default_quota: cfg.files.default_quota_bytes,
                scanning: cfg.files.clamav_addr.is_some(),
            },
        }
    }

    async fn look(&self, job: &ClaimedJob, ctx: &JobContext) -> Result<(), JobError> {
        let asked: Asked =
            serde_json::from_value(job.payload.clone()).map_err(|e| JobError::Permanent(e.to_string()))?;
        let tenant_id = job
            .tenant_id
            .ok_or_else(|| JobError::Permanent("no tenant".into()))?;
        let Some(Access { client, ears }) = &self.access else {
            return Err(JobError::Permanent("calls cannot be joined here".into()));
        };
        let retry = |e: bragnan_core::Error| JobError::Retryable(e.message);
        let scope = Scope {
            tenant_id,
            user_id: asked.user_id,
        };
        let Ok(_turn) = LOOKS.try_acquire() else {
            return meetings::again(&ctx.queue, scope, asked.id, BUSY)
                .await
                .map_err(retry);
        };
        let attendant = Attendant {
            db: ctx.db(),
            envelope: &self.envelope,
            booth: client,
            ears,
            stores: &self.stores,
            limits: self.limits,
            scope,
            cancel: &ctx.cancel,
        };
        match attendant.step(asked.id).await {
            Ok(Some(after)) => meetings::again(&ctx.queue, scope, asked.id, after)
                .await
                .map_err(retry),
            Ok(None) => Ok(()),
            Err(e) => {
                // The last attempt says so to the person instead of leaving it unfinished.
                if job.attempts >= job.max_attempts {
                    attendant.give_up(asked.id).await.map_err(retry)?;
                }
                Err(retry(e))
            }
        }
    }
}

impl Handler for Step {
    fn kind(&self) -> &'static str {
        STEP_KIND
    }

    fn handle(&self, job: ClaimedJob, ctx: JobContext) -> HandlerFuture {
        let step = self.clone();
        Box::pin(async move { step.look(&job, &ctx).await })
    }
}
