//! Connected password managers (ADR-0048): every hour, each source's items are listed again so
//! that names and sites in Bragnan follow the password manager. Values are never read here.
//!
//! Virtual cards (ADR-0079): every minute, the cards whose purchase is over are closed at their
//! issuer.

use bragnan_db::{Scope, sqlx};
use bragnan_queue::{ClaimedJob, Handler, HandlerFuture, JobContext, JobError};
use uuid::Uuid;

pub const SYNC_SOURCES_KIND: &str = "vault.sources_sync";
pub const CLOSE_CARDS_KIND: &str = "vault.cards_close";

pub struct SyncSources {
    pub envelope: bragnan_vault::Envelope,
}

impl Handler for SyncSources {
    fn kind(&self) -> &'static str {
        SYNC_SOURCES_KIND
    }

    fn handle(&self, _job: ClaimedJob, ctx: JobContext) -> HandlerFuture {
        let envelope = self.envelope.clone();
        Box::pin(async move {
            let db = ctx.db();
            let sources: Vec<(Uuid, Uuid, Uuid)> = sqlx::query_as(
                "SELECT id, tenant_id, owner_user_id FROM vault_sources
                 WHERE synced_at IS NULL OR synced_at < now() - interval '50 minutes'
                 ORDER BY synced_at NULLS FIRST LIMIT 100",
            )
            .fetch_all(db.system())
            .await
            .map_err(|e| JobError::Retryable(e.to_string()))?;
            for (id, tenant_id, user_id) in sources {
                // One source that does not answer does not stop the others: its error is recorded.
                if let Err(e) =
                    bragnan_vault::sources::sync(db, &envelope, Scope { tenant_id, user_id }, id).await
                {
                    tracing::warn!(source = %id, error = %e.message, "password manager sync failed");
                }
            }
            Ok(())
        })
    }
}

pub struct CloseCards {
    pub envelope: bragnan_vault::Envelope,
}

impl Handler for CloseCards {
    fn kind(&self) -> &'static str {
        CLOSE_CARDS_KIND
    }

    fn handle(&self, _job: ClaimedJob, ctx: JobContext) -> HandlerFuture {
        let envelope = self.envelope.clone();
        Box::pin(async move {
            // A card that cannot be closed now keeps its own retry time: the job itself never fails
            // for one of them.
            let closed = bragnan_vault::issued::close_due(ctx.db(), &envelope)
                .await
                .map_err(|e| JobError::Retryable(e.message))?;
            if closed > 0 {
                tracing::info!(closed, "virtual cards closed");
            }
            Ok(())
        })
    }
}
