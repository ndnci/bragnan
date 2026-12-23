//! Apps written in Python (ADR-0049): the runtime is downloaded, checked against its pinned
//! SHA-256 and kept in the apps folder while an administrator has Python apps on, and deleted
//! when they turn them off. Queued on each change and every hour, so a lost file comes back.

use std::path::PathBuf;

use bragnan_queue::{ClaimedJob, Handler, HandlerFuture, JobContext, JobError};

pub use bragnan_apps::python::instance::KIND as PYTHON_RUNTIME_KIND;

pub struct PythonRuntime {
    pub apps_dir: PathBuf,
    /// Production only downloads from public HTTPS hosts; a test instance may use a local one.
    pub production: bool,
}

impl Handler for PythonRuntime {
    fn kind(&self) -> &'static str {
        PYTHON_RUNTIME_KIND
    }

    fn handle(&self, job: ClaimedJob, ctx: JobContext) -> HandlerFuture {
        let again = job.payload["again"] == true;
        let dir = self.apps_dir.clone();
        let policy = if self.production {
            bragnan_net::Policy::PublicOnly
        } else {
            bragnan_net::Policy::AllowPrivate
        };
        Box::pin(async move {
            bragnan_apps::python::instance::reconcile(ctx.db(), &dir, policy, again)
                .await
                .map_err(|e| JobError::Retryable(e.message))
        })
    }
}
