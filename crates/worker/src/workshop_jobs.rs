//! What people ask for their workshop from the screen (ADR-0090), and the homes of workshops that
//! are gone, deleted every hour when they could not be at once.

use bragnan_agent::workshops::{self, Bench, WORK_KIND, Work};
use bragnan_db::Scope;
use bragnan_queue::{ClaimedJob, Handler, HandlerFuture, JobContext, JobError};
use bragnan_sandbox::client::SandboxClient;
use serde::Deserialize;
use uuid::Uuid;

pub const REMOVALS_KIND: &str = "workshop.removals";

pub struct WorkOn {
    pub sandbox: Option<SandboxClient>,
}

#[derive(Deserialize)]
struct Asked {
    user_id: Uuid,
    work: Work,
}

impl Handler for WorkOn {
    fn kind(&self) -> &'static str {
        WORK_KIND
    }

    fn handle(&self, job: ClaimedJob, ctx: JobContext) -> HandlerFuture {
        let sandbox = self.sandbox.clone();
        Box::pin(async move {
            let asked: Asked = serde_json::from_value(job.payload.clone())
                .map_err(|e| JobError::Permanent(e.to_string()))?;
            let tenant_id = job
                .tenant_id
                .ok_or_else(|| JobError::Permanent("no tenant".into()))?;
            let Some(client) = sandbox else {
                return Err(JobError::Permanent("the code sandbox is not set up".into()));
            };
            let bench = Bench {
                db: ctx.db(),
                client: &client,
                scope: Scope {
                    tenant_id,
                    user_id: asked.user_id,
                },
            };
            bench
                .work(&asked.work)
                .await
                .map_err(|e| JobError::Retryable(e.message))
        })
    }
}

pub struct Removals {
    pub sandbox: Option<SandboxClient>,
}

impl Handler for Removals {
    fn kind(&self) -> &'static str {
        REMOVALS_KIND
    }

    fn handle(&self, _job: ClaimedJob, ctx: JobContext) -> HandlerFuture {
        let sandbox = self.sandbox.clone();
        Box::pin(async move {
            let Some(client) = sandbox else { return Ok(()) };
            workshops::remove_homes(ctx.db(), &client)
                .await
                .map_err(|e| JobError::Retryable(e.message))
        })
    }
}
