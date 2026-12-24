//! Apps written in Python (ADR-0049): the runtime is downloaded, checked against its pinned
//! SHA-256 and kept in the apps folder while an administrator has Python apps on, and deleted
//! when they turn them off. Queued on each change and every hour, so a lost file comes back.

use std::path::PathBuf;

use bragnan_apps::{
    market,
    remote::{Catalog, InstanceSigner},
};
use bragnan_core::config::{Config, Mode, RegistrySource};
use bragnan_queue::{ClaimedJob, Handler, HandlerFuture, JobContext, JobError};
use bragnan_vault::Envelope;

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

pub const PUBLICATIONS_KIND: &str = "apps.publications_check";

/// What people sent to the catalog, apps and skills, and still waits there: every few minutes, those
/// whose time has come are asked about, and their authors are told of the decision (ADR-0065).
pub struct Publications {
    pub catalog: Option<RegistrySource>,
    pub production: bool,
    pub envelope: Envelope,
}

impl Publications {
    pub fn from_config(cfg: &Config, envelope: &Envelope) -> Self {
        Self {
            catalog: cfg.apps.catalog.clone(),
            production: cfg.mode == Mode::Production,
            envelope: envelope.clone(),
        }
    }
}

impl Handler for Publications {
    fn kind(&self) -> &'static str {
        PUBLICATIONS_KIND
    }

    fn handle(&self, _job: ClaimedJob, ctx: JobContext) -> HandlerFuture {
        let (catalog, production, envelope) = (self.catalog.clone(), self.production, self.envelope.clone());
        Box::pin(async move {
            let Some(source) = catalog else { return Ok(()) };
            let retry = |e: bragnan_core::Error| JobError::Retryable(e.to_string());
            let identity = bragnan_identity::pairing::identity(ctx.db(), &envelope)
                .await
                .map_err(retry)?;
            let sign = |m: &[u8]| identity.sign(m);
            let signer = InstanceSigner {
                public_key: identity.public_key(),
                sign: &sign,
            };
            let catalog = Catalog {
                source: &source,
                production,
            };
            market::check_publications(ctx.db(), catalog, &signer)
                .await
                .map(|_| ())
                .map_err(retry)
        })
    }
}

pub const NEW_VERSIONS_KIND: &str = "apps.new_versions";

/// Twice a day, who has an app or a skill with a new version is told, once for each version (ADR-0065).
pub struct NewVersions {
    pub catalog: Option<RegistrySource>,
    pub production: bool,
}

impl NewVersions {
    pub fn from_config(cfg: &Config) -> Self {
        Self {
            catalog: cfg.apps.catalog.clone(),
            production: cfg.mode == Mode::Production,
        }
    }
}

impl Handler for NewVersions {
    fn kind(&self) -> &'static str {
        NEW_VERSIONS_KIND
    }

    fn handle(&self, _job: ClaimedJob, ctx: JobContext) -> HandlerFuture {
        let (catalog, production) = (self.catalog.clone(), self.production);
        Box::pin(async move {
            let catalog = catalog.as_ref().map(|source| Catalog { source, production });
            market::tell_new_versions(ctx.db(), catalog)
                .await
                .map(|_| ())
                .map_err(|e| JobError::Retryable(e.to_string()))
        })
    }
}
