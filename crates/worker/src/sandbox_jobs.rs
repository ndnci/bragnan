//! The code sandbox's images pulled on demand (ADR-0045): by the controller while apps in Rust or the
//! workshop (ADR-0090) are on, removed when they are off. Queued on each change of the features and
//! every hour, so an image of a new version comes after an update.

use bragnan_agent::sandbox_features::{self, Features};
use bragnan_queue::{ClaimedJob, Handler, HandlerFuture, JobContext, JobError};
use bragnan_sandbox::client::SandboxClient;

pub use sandbox_features::BUILD_IMAGE_KIND;

pub struct BuildImage {
    pub sandbox: Option<SandboxClient>,
    /// The environment's features, which apply until an administrator chooses.
    pub initial: Features,
}

impl Handler for BuildImage {
    fn kind(&self) -> &'static str {
        BUILD_IMAGE_KIND
    }

    fn handle(&self, _job: ClaimedJob, ctx: JobContext) -> HandlerFuture {
        let sandbox = self.sandbox.clone();
        let initial = self.initial;
        Box::pin(async move {
            sandbox_features::reconcile_images(ctx.db().system(), initial, sandbox.as_ref())
                .await
                .map_err(|e| JobError::Retryable(e.message))
        })
    }
}
