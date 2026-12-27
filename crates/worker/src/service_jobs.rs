//! What happens in the services people connected (ADR-0166): every minute, those whose time has come are asked, and
//! each event starts the automation that follows it (see `bragnan_agent::service_events`).

use bragnan_agent::service_events;
use bragnan_agent::tools::mcp::McpAccess;
use bragnan_core::config::Config;
use bragnan_queue::{ClaimedJob, Handler, HandlerFuture, JobContext, JobError};
use bragnan_vault::Envelope;
use time::OffsetDateTime;

pub const EVENTS_KIND: &str = "mcp.events";

pub struct Events {
    pub envelope: Envelope,
    pub access: McpAccess,
}

impl Events {
    pub fn from_config(cfg: &Config, envelope: &Envelope, oauth: &bragnan_oauth::Clients) -> Self {
        Self {
            envelope: envelope.clone(),
            access: McpAccess {
                private_origins: std::sync::Arc::new(cfg.mcp_private.clone()),
                oauth: oauth.clone(),
                // Only services with an address are followed.
                sandbox: None,
                no_screens: true,
                agents: false,
            },
        }
    }
}

impl Handler for Events {
    fn kind(&self) -> &'static str {
        EVENTS_KIND
    }

    fn handle(&self, _job: ClaimedJob, ctx: JobContext) -> HandlerFuture {
        let (envelope, access) = (self.envelope.clone(), self.access.clone());
        Box::pin(async move {
            let started = service_events::sweep(ctx.db(), &envelope, &access, OffsetDateTime::now_utc())
                .await
                .map_err(|e| JobError::Retryable(e.to_string()))?;
            if started > 0 {
                tracing::info!(started, "events of connected services");
            }
            Ok(())
        })
    }
}
