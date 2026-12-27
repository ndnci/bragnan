//! Key rotation: re-encrypts secrets whose key version is older than the keyring's current version.
//! Runs on the owner connection (system path, all tenants), in small batches with SKIP LOCKED so
//! concurrent workers and user edits never conflict. Idempotent: rows already current are skipped.

use bragnan_db::{Db, sqlx};
use bragnan_queue::{ClaimedJob, Handler, HandlerFuture, JobContext, JobError};
use uuid::Uuid;

use crate::crypto::{Envelope, Sealed};

pub const REWRAP_KIND: &str = "vault.rewrap";
const BATCH: i64 = 100;

/// Every table holding envelope-encrypted data, with its AAD purpose. Each must have the columns
/// `id, tenant_id, key_version, wrapped_dek, ciphertext` (ciphertext may be NULL: skipped).
pub const ENCRYPTED_TABLES: &[(&str, &str)] = &[
    ("secrets", "secret.fields"),
    ("model_providers", "provider.key"),
    ("instance_keys", "instance.key"),
    ("automation_webhook_keys", "automation.webhook"),
    ("storage_backends", "storage.credentials"),
    ("user_totp", "user.totp"),
    ("app_secrets", "app.secret"),
    ("app_publisher_keys", "app.publisher_key"),
    ("mail_accounts", "mail.password"),
    ("mcp_servers", "mcp.token"),
    ("oauth_connections", "oauth.tokens"),
    ("oauth_attempts", "oauth.attempt"),
    ("agent_import_remotes", "import.ssh_key"),
    ("kept_files", "kept.file"),
    ("platform_connections", "platform.token"),
    ("instance_mail", "instance.mail"),
    ("instance_options", "instance.option"),
    ("calendar_accounts", "calendar.secret"),
    ("contact_accounts", "contacts.secret"),
    ("bank_keys", "bank.key"),
    ("bank_sources", "bank.access"),
    ("drives", "drive.credentials"),
    ("ways_out", "way_out.secret"),
    ("github_apps", "github.app"),
    ("github_attempts", "github.attempt"),
    ("github_accounts", "github.tokens"),
    ("chat_links", "chat.destination"),
    ("browser_sites", "browser.site"),
];

/// Number of secrets per key version, for `bragnan vault status` and the health center.
pub async fn status(db: &Db) -> Result<Vec<(i32, i64)>, sqlx::Error> {
    let union = ENCRYPTED_TABLES
        .iter()
        .map(|(t, _)| format!("SELECT key_version FROM {t} WHERE ciphertext IS NOT NULL"))
        .collect::<Vec<_>>()
        .join(" UNION ALL ");
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT key_version, count(*) FROM ({union}) v GROUP BY key_version ORDER BY key_version"
    )))
    .fetch_all(db.system())
    .await
}

/// (id, tenant, key_version, wrapped_dek, ciphertext)
type SealedRow = (Uuid, Uuid, i32, Vec<u8>, Vec<u8>);

/// Re-wraps up to `BATCH` rows; returns how many were updated.
pub async fn rewrap_batch(db: &Db, env: &Envelope) -> Result<u64, JobError> {
    let mut total = 0;
    for (table, purpose) in ENCRYPTED_TABLES {
        total += rewrap_table(db, env, table, purpose).await?;
    }
    Ok(total)
}

async fn rewrap_table(db: &Db, env: &Envelope, table: &str, purpose: &str) -> Result<u64, JobError> {
    let current = env.keyring().current_version() as i32;
    let mut tx = db
        .system()
        .begin()
        .await
        .map_err(|e| JobError::Retryable(e.to_string()))?;
    let rows: Vec<SealedRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT id, tenant_id, key_version, wrapped_dek, ciphertext FROM {table}
         WHERE ciphertext IS NOT NULL AND key_version < $1 ORDER BY id LIMIT $2 FOR UPDATE SKIP LOCKED"
    )))
    .bind(current)
    .bind(BATCH)
    .fetch_all(&mut *tx)
    .await
    .map_err(|e| JobError::Retryable(e.to_string()))?;
    let mut done = 0;
    for (id, tenant, version, wrapped_dek, ciphertext) in rows {
        let sealed = Sealed {
            key_version: version as u32,
            wrapped_dek,
            ciphertext,
        };
        // A missing old key is an operator error: stop and surface it instead of retrying forever.
        let new = env
            .rewrap(tenant, id, purpose, &sealed)
            .map_err(|e| JobError::Permanent(format!("secret {id}: {}", e.message)))?;
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "UPDATE {table} SET key_version = $2, wrapped_dek = $3, ciphertext = $4 WHERE id = $1"
        )))
        .bind(id)
        .bind(new.key_version as i32)
        .bind(&new.wrapped_dek)
        .bind(&new.ciphertext)
        .execute(&mut *tx)
        .await
        .map_err(|e| JobError::Retryable(e.to_string()))?;
        done += 1;
    }
    tx.commit()
        .await
        .map_err(|e| JobError::Retryable(e.to_string()))?;
    Ok(done)
}

pub struct Rewrap {
    pub envelope: Envelope,
}

impl Handler for Rewrap {
    fn kind(&self) -> &'static str {
        REWRAP_KIND
    }

    fn handle(&self, _job: ClaimedJob, ctx: JobContext) -> HandlerFuture {
        let env = self.envelope.clone();
        Box::pin(async move {
            let mut total = 0;
            loop {
                if ctx.cancel.is_cancelled() {
                    return Err(JobError::Retryable("cancelled; will resume".into()));
                }
                let n = rewrap_batch(ctx.db(), &env).await?;
                total += n;
                if n == 0 {
                    break;
                }
            }
            tracing::info!(
                total,
                version = env.keyring().current_version(),
                "vault re-wrap done"
            );
            Ok(())
        })
    }
}

/// A re-encryption is queued or running.
pub async fn running(db: &Db) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM jobs WHERE kind = $1 AND status IN ('queued', 'running'))",
    )
    .bind(REWRAP_KIND)
    .fetch_one(db.system())
    .await
}

/// Queues the re-encryption to the current key, unless one is already queued or running: two
/// clicks at once give one job, and a click after the last one ended gives a new one.
pub async fn start(db: &Db, env: &Envelope) -> Result<bragnan_queue::Enqueued, bragnan_core::Error> {
    // The key names the last job that ended: it is the same for two clicks now, new after a job ends.
    let last: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM jobs WHERE kind = $1 AND status NOT IN ('queued', 'running')
         ORDER BY created_at DESC, id DESC LIMIT 1",
    )
    .bind(REWRAP_KIND)
    .fetch_optional(db.system())
    .await
    .map_err(bragnan_core::Error::internal)?;
    let after = last.map_or_else(|| "first".to_owned(), |id| id.simple().to_string());
    let job = bragnan_queue::NewJob::new("maintenance", REWRAP_KIND, serde_json::json!({})).idempotency_key(
        format!("vault.rewrap.v{}.{after}", env.keyring().current_version()),
    );
    bragnan_queue::Queue::new(db.clone()).enqueue(job).await
}
