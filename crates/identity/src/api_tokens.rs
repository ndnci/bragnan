//! API tokens (C-004): personal bearer tokens (`bgk_…`) for scripts and other programs.
//!
//! - Shown once; only the SHA-256 is stored, with a short hint to recognise it.
//! - `read` tokens only make safe requests (GET/HEAD); `full` tokens can change things.
//! - Every token expires (at most a year) and can be revoked. A token never carries instance
//!   administrator rights, and the API refuses it for account security, the vault and
//!   administration (see `bragnan-api`'s authentication).

use bragnan_core::access::Capabilities;
use bragnan_core::{Error, ErrorKind, redact::Secret, token};
use bragnan_db::{AuditEntry, Db, Scope, Tx, audit, db_err};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::session::{AuthContext, SessionMeta};

pub const PREFIX: &str = "bgk_";
pub const MAX_DAYS: i64 = 366;
pub const MAX_TOKENS: i64 = 50;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Access {
    /// Reading only: GET and HEAD requests.
    Read,
    /// Reading and changing, like the person in the web app (except security and the vault).
    Full,
}

impl Access {
    fn as_str(self) -> &'static str {
        match self {
            Access::Read => "read",
            Access::Full => "full",
        }
    }
    fn parse(s: &str) -> Self {
        if s == "full" { Access::Full } else { Access::Read }
    }
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct ApiToken {
    pub id: Uuid,
    pub name: String,
    pub hint: String,
    pub access: String,
    pub expires_at: OffsetDateTime,
    pub last_used_at: Option<OffsetDateTime>,
    pub created_at: OffsetDateTime,
}

impl ApiToken {
    pub fn access(&self) -> Access {
        Access::parse(&self.access)
    }
}

/// Creates a token; returns it with the plaintext, which is never stored.
pub async fn create(
    tx: &mut Tx,
    scope: Scope,
    name: &str,
    access: Access,
    days: i64,
    meta: &SessionMeta,
) -> Result<(ApiToken, Secret<String>), Error> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 120 {
        return Err(Error::field("name", "invalid"));
    }
    if !(1..=MAX_DAYS).contains(&days) {
        return Err(Error::field("expires_in_days", "out_of_range"));
    }
    let (count,): (i64,) = sqlx::query_as(
        "SELECT count(*) FROM api_tokens WHERE user_id = $1 AND revoked_at IS NULL AND expires_at > now()",
    )
    .bind(scope.user_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)?;
    if count >= MAX_TOKENS {
        return Err(Error::new(
            ErrorKind::Conflict,
            "You already have the most API tokens allowed.",
        ));
    }
    let issued = token::issue(PREFIX);
    let hint: String = issued.plaintext.expose()[PREFIX.len()..]
        .chars()
        .take(6)
        .collect();
    let row: ApiToken = sqlx::query_as(
        "INSERT INTO api_tokens (id, tenant_id, user_id, name, token_hash, hint, access, expires_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, now() + make_interval(days => $8))
         RETURNING id, name, hint, access, expires_at, last_used_at, created_at",
    )
    .bind(Uuid::now_v7())
    .bind(scope.tenant_id)
    .bind(scope.user_id)
    .bind(name)
    .bind(&issued.hash)
    .bind(&hint)
    .bind(access.as_str())
    .bind(i32::try_from(days).unwrap_or(1))
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)?;
    audit(
        tx,
        AuditEntry {
            tenant_id: Some(scope.tenant_id),
            actor_type: "user",
            actor_id: Some(scope.user_id),
            target_type: Some("api_token"),
            target_id: Some(row.id.to_string()),
            ip: meta.ip.clone(),
            request_id: meta.request_id.clone(),
            metadata: serde_json::json!({ "access": access.as_str(), "days": days }),
            ..AuditEntry::new("auth.api_token.created", "success")
        },
    )
    .await?;
    Ok((row, issued.plaintext))
}

/// The caller's tokens that still work.
pub async fn list(tx: &mut Tx, scope: Scope) -> Result<Vec<ApiToken>, Error> {
    sqlx::query_as(
        "SELECT id, name, hint, access, expires_at, last_used_at, created_at FROM api_tokens
         WHERE user_id = $1 AND revoked_at IS NULL AND expires_at > now() ORDER BY created_at DESC",
    )
    .bind(scope.user_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

pub async fn revoke(tx: &mut Tx, scope: Scope, id: Uuid) -> Result<(), Error> {
    let n = sqlx::query("UPDATE api_tokens SET revoked_at = now() WHERE id = $1 AND revoked_at IS NULL")
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?
        .rows_affected();
    if n == 0 {
        return Err(Error::not_found());
    }
    audit(
        tx,
        AuditEntry {
            tenant_id: Some(scope.tenant_id),
            actor_type: "user",
            actor_id: Some(scope.user_id),
            target_type: Some("api_token"),
            target_id: Some(id.to_string()),
            ..AuditEntry::new("auth.api_token.revoked", "success")
        },
    )
    .await
}

/// Resolves a bearer token. System path: runs before any identity exists. Updates `last_used_at`
/// at most once a minute.
pub async fn authenticate(db: &Db, plain: &str) -> Result<Option<(AuthContext, Access)>, Error> {
    if !plain.starts_with(PREFIX) || plain.len() > 200 {
        return Ok(None);
    }
    let row: Option<(Uuid, Uuid, Uuid, String, Vec<String>)> = sqlx::query_as(
        "UPDATE api_tokens t SET last_used_at = CASE
             WHEN t.last_used_at IS NULL OR t.last_used_at < now() - interval '1 minute' THEN now()
             ELSE t.last_used_at END
         FROM users u JOIN roles r ON r.id = u.role_id
         WHERE t.token_hash = $1 AND t.revoked_at IS NULL AND t.expires_at > now()
           AND u.id = t.user_id AND u.disabled_at IS NULL AND 'api' = ANY (r.capabilities)
         RETURNING t.id, t.tenant_id, t.user_id, t.access, r.capabilities",
    )
    .bind(token::hash_token(plain))
    .fetch_optional(db.system())
    .await
    .map_err(db_err)?;
    Ok(row.map(|(id, tenant_id, user_id, access, capabilities)| {
        (
            AuthContext {
                tenant_id,
                user_id,
                // Not a session: signing out or listing sessions never matches it.
                session_id: id,
                // A token uses Bragnan as the person does; it never runs the instance.
                capabilities: Capabilities::read(&capabilities).without_administration(),
            },
            Access::parse(&access),
        )
    }))
}

/// Default lifetime offered by clients.
pub const DEFAULT_DAYS: i64 = 90;
