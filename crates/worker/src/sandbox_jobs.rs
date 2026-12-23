//! The code sandbox's images pulled on demand (ADR-0045): by the controller while the browser, apps in
//! Rust or the workshop (ADR-0090) are on, removed when they are off. Queued on each change of the
//! features, at the start of the worker and every hour, so an image of a new version comes after an
//! update. People who asked for a feature that is on now are told (ADR-0091): the code sandbox itself
//! is installed on the server, not turned on from a screen.

use bragnan_agent::feature_requests;
use bragnan_agent::sandbox_features::{self, Features};
use bragnan_queue::{ClaimedJob, Handler, HandlerFuture, JobContext, JobError};
use bragnan_sandbox::client::SandboxClient;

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
