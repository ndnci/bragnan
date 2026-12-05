//! Signed webhooks (T-002): an external system starts an automation.
//!
//! The caller signs `"{timestamp}.{body}"` with HMAC-SHA256 and the automation's secret:
//!
//! ```text
//! X-Bragnan-Timestamp: 1799999999
//! X-Bragnan-Signature: v1=<hex>
//! ```
//!
//! - The timestamp must be within 5 minutes of the server's clock.
//! - Each signature is accepted once (replay protection).
//! - The body (at most 64 KiB) becomes the run's input: data for the agent, never instructions.
//! - The secret is shown once, when created or rotated, and is stored sealed by the vault.
//! - Unknown, paused or non-webhook automations and bad signatures get the same answer.

use aws_lc_rs::{
    hmac,
    rand::{SecureRandom, SystemRandom},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{db_err, sqlx};
use bragnan_vault::{Envelope, Sealed};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;
use zeroize::Zeroizing;

pub const MAX_BODY: usize = 64 * 1024;
const TOLERANCE: Duration = Duration::minutes(5);
const PURPOSE: &str = "automation.webhook";

/// Creates or replaces the secret of a webhook automation; returns it (shown once).
pub async fn rotate_secret(
    pool: &PgPool,
    env: &Envelope,
    tenant: Uuid,
    automation: Uuid,
) -> Result<String, Error> {
    let mut raw = Zeroizing::new([0u8; 32]);
    SystemRandom::new()
        .fill(raw.as_mut())
        .map_err(|_| Error::new(ErrorKind::Internal, "random generation failed"))?;
    let secret = Zeroizing::new(format!("whsec_{}", B64.encode(raw.as_ref())));
    let sealed = env.seal(tenant, automation, PURPOSE, secret.as_bytes())?;
    sqlx::query(
        "INSERT INTO automation_webhook_keys (id, tenant_id, key_version, wrapped_dek, ciphertext) VALUES ($1, $2, $3, $4, $5)
         ON CONFLICT (id) DO UPDATE SET key_version = EXCLUDED.key_version, wrapped_dek = EXCLUDED.wrapped_dek,
             ciphertext = EXCLUDED.ciphertext, created_at = now()",
    )
    .bind(automation)
    .bind(tenant)
    .bind(sealed.key_version as i32)
    .bind(&sealed.wrapped_dek)
    .bind(&sealed.ciphertext)
    .execute(pool)
    .await
    .map_err(db_err)?;
    Ok(secret.to_string())
}

/// Hex HMAC-SHA256 of `"{timestamp}.{body}"` (what a sender computes).
pub fn sign(secret: &str, timestamp: i64, body: &[u8]) -> String {
    let key = hmac::Key::new(hmac::HMAC_SHA256, secret.as_bytes());
    let mut ctx = hmac::Context::with_key(&key);
    ctx.update(timestamp.to_string().as_bytes());
    ctx.update(b".");
    ctx.update(body);
    ctx.sign().as_ref().iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(s: &str) -> Option<Vec<u8>> {
    if !s.len().is_multiple_of(2) || s.len() > 128 {
        return None;
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok())
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Rejected {
    /// Unknown, paused or not a webhook automation, bad or stale signature: one answer for all.
    Unauthorized,
    Replayed,
    TooLarge,
    RateLimited,
}

/// Verifies a delivery and queues a run; returns the automation run id.
pub async fn receive(
    pool: &PgPool,
    env: &Envelope,
    automation: Uuid,
    timestamp: Option<&str>,
    signature: Option<&str>,
    body: &[u8],
    now: OffsetDateTime,
) -> Result<Result<Uuid, Rejected>, Error> {
    if body.len() > MAX_BODY {
        return Ok(Err(Rejected::TooLarge));
    }
    let Some(ts) = timestamp.and_then(|t| t.trim().parse::<i64>().ok()) else {
        return Ok(Err(Rejected::Unauthorized));
    };
    if (now.unix_timestamp() - ts).abs() > TOLERANCE.whole_seconds() {
        return Ok(Err(Rejected::Unauthorized));
    }
    let Some(sig) = signature
        .and_then(|s| s.trim().strip_prefix("v1="))
        .and_then(unhex)
    else {
        return Ok(Err(Rejected::Unauthorized));
    };
    type Row = (Uuid, Uuid, i32, Vec<u8>, Vec<u8>);
    let row: Option<Row> = sqlx::query_as(
        "SELECT a.tenant_id, a.user_id, k.key_version, k.wrapped_dek, k.ciphertext
         FROM automations a JOIN automation_webhook_keys k ON k.id = a.id JOIN users u ON u.id = a.user_id
         WHERE a.id = $1 AND a.trigger = 'webhook' AND a.status = 'active' AND u.disabled_at IS NULL",
    )
    .bind(automation)
    .fetch_optional(pool)
    .await
    .map_err(db_err)?;
    let Some((tenant, user, version, wrapped_dek, ciphertext)) = row else {
        return Ok(Err(Rejected::Unauthorized));
    };
    let secret = env.open(
        tenant,
        automation,
        PURPOSE,
        &Sealed {
            key_version: version as u32,
            wrapped_dek,
            ciphertext,
        },
    )?;
    let key = hmac::Key::new(hmac::HMAC_SHA256, &secret);
    let mut msg = Vec::with_capacity(body.len() + 12);
    msg.extend_from_slice(ts.to_string().as_bytes());
    msg.push(b'.');
    msg.extend_from_slice(body);
    // Constant-time comparison.
    if hmac::verify(&key, &msg, &sig).is_err() {
        return Ok(Err(Rejected::Unauthorized));
    }

    let mut tx = pool.begin().await.map_err(db_err)?;
    let digest = Sha256::digest(&sig).to_vec();
    let fresh = sqlx::query(
        "INSERT INTO webhook_receipts (automation_id, digest, received_at) VALUES ($1, $2, $3) ON CONFLICT DO NOTHING",
    )
    .bind(automation)
    .bind(&digest)
    .bind(now)
    .execute(&mut *tx)
    .await
    .map_err(db_err)?;
    if fresh.rows_affected() == 0 {
        return Ok(Err(Rejected::Replayed));
    }
    sqlx::query("DELETE FROM webhook_receipts WHERE automation_id = $1 AND received_at < $2")
        .bind(automation)
        .bind(now - TOLERANCE * 2)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    let last_hour: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM automation_runs WHERE automation_id = $1 AND trigger = 'webhook' AND created_at > $2",
    )
    .bind(automation)
    .bind(now - Duration::hours(1))
    .fetch_one(&mut *tx)
    .await
    .map_err(db_err)?;
    if last_hour >= crate::MAX_RUNS_PER_HOUR {
        return Ok(Err(Rejected::RateLimited));
    }
    // JSON bodies are kept as JSON; anything else as text.
    let payload: Value = serde_json::from_slice(body)
        .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(body).chars().take(16_000).collect()));
    let id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO automation_runs (id, tenant_id, automation_id, user_id, trigger, scheduled_for, next_attempt_at, dedup_key, input)
         VALUES ($1, $2, $3, $4, 'webhook', $5, $5, $6, $7)",
    )
    .bind(id)
    .bind(tenant)
    .bind(automation)
    .bind(user)
    .bind(now)
    .bind(format!("webhook:{}", B64.encode(&digest)))
    .bind(json!({ "webhook": payload }))
    .execute(&mut *tx)
    .await
    .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    Ok(Ok(id))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signatures_are_hex_hmac_of_timestamp_and_body() {
        // RFC 4231-style sanity: same input, same output; any change, another signature.
        let a = sign("whsec_x", 1_800_000_000, b"{\"a\":1}");
        assert_eq!(a.len(), 64);
        assert_eq!(a, sign("whsec_x", 1_800_000_000, b"{\"a\":1}"));
        assert_ne!(a, sign("whsec_x", 1_800_000_001, b"{\"a\":1}"));
        assert_ne!(a, sign("whsec_y", 1_800_000_000, b"{\"a\":1}"));
        assert_eq!(unhex(&a).map(|v| v.len()), Some(32));
        assert_eq!(unhex("zz"), None);
    }
}
