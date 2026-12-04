//! Opaque session tokens (only SHA-256 hashes stored), lookup, listing and per-device revocation.

use bragnan_core::{Error, redact::Secret, token};
use bragnan_db::{Db, Scope, Tx, db_err};
use serde::Serialize;
use time::OffsetDateTime;
use uuid::Uuid;

pub const SESSION_PREFIX: &str = "bgs_";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum SessionKind {
    Web,
    Mobile,
    Extension,
    Cli,
}

impl SessionKind {
    pub fn as_str(self) -> &'static str {
        match self {
            SessionKind::Web => "web",
            SessionKind::Mobile => "mobile",
            SessionKind::Extension => "extension",
            SessionKind::Cli => "cli",
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct SessionMeta {
    pub device_name: Option<String>,
    pub user_agent: Option<String>,
    pub ip: Option<String>,
    pub request_id: Option<String>,
}

#[derive(Debug)]
pub struct IssuedSession {
    pub id: Uuid,
    pub token: Secret<String>,
    pub expires_at: OffsetDateTime,
}

/// Authenticated identity attached to a request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AuthContext {
    pub tenant_id: Uuid,
    pub user_id: Uuid,
    pub session_id: Uuid,
    pub is_instance_admin: bool,
}

impl AuthContext {
    pub fn scope(&self) -> Scope {
        Scope {
            tenant_id: self.tenant_id,
            user_id: self.user_id,
        }
    }
}

/// Inserts a session inside an existing transaction (system or scoped as the same user).
pub async fn issue_in(
    tx: &mut Tx,
    tenant_id: Uuid,
    user_id: Uuid,
    kind: SessionKind,
    ttl: time::Duration,
    meta: &SessionMeta,
) -> Result<IssuedSession, Error> {
    let t = token::issue(SESSION_PREFIX);
    let id = bragnan_core::ids::new_id();
    let expires_at = OffsetDateTime::now_utc() + ttl;
    sqlx::query(
        "INSERT INTO sessions (id, tenant_id, user_id, token_hash, kind, device_name, user_agent, ip, expires_at)
         VALUES ($1, $2, $3, $4, $5::session_kind, $6, $7, $8::inet, $9)",
    )
    .bind(id)
    .bind(tenant_id)
    .bind(user_id)
    .bind(&t.hash)
    .bind(kind.as_str())
    .bind(meta.device_name.as_deref().map(|s| truncate(s, 120)))
    .bind(meta.user_agent.as_deref().map(|s| truncate(s, 400)))
    .bind(meta.ip.as_deref())
    .bind(expires_at)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(IssuedSession {
        id,
        token: t.plaintext,
        expires_at,
    })
}

/// Resolves a bearer/cookie token. System path: runs before any identity exists.
/// Also refreshes `last_seen_at` at most once per minute.
pub async fn authenticate(db: &Db, token_plain: &str) -> Result<Option<AuthContext>, Error> {
    if !token_plain.starts_with(SESSION_PREFIX) || token_plain.len() > 200 {
        return Ok(None);
    }
    let hash = token::hash_token(token_plain);
    let row: Option<(Uuid, Uuid, Uuid, bool)> = sqlx::query_as(
        "UPDATE sessions s SET last_seen_at = CASE WHEN s.last_seen_at < now() - interval '1 minute'
                                                   THEN now() ELSE s.last_seen_at END
         FROM users u
         WHERE s.token_hash = $1 AND s.revoked_at IS NULL AND s.expires_at > now()
           AND u.id = s.user_id AND u.disabled_at IS NULL
         RETURNING s.id, s.tenant_id, s.user_id, u.is_instance_admin",
    )
    .bind(hash)
    .fetch_optional(db.system())
    .await
    .map_err(db_err)?;
    Ok(row.map(
        |(session_id, tenant_id, user_id, is_instance_admin)| AuthContext {
            tenant_id,
            user_id,
            session_id,
            is_instance_admin,
        },
    ))
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct SessionInfo {
    pub id: Uuid,
    pub kind: String,
    pub device_name: Option<String>,
    pub user_agent: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    pub last_seen_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    pub expires_at: OffsetDateTime,
}

pub async fn list(db: &Db, scope: Scope) -> Result<Vec<SessionInfo>, Error> {
    let mut tx = db.scoped(scope).await?;
    let rows = sqlx::query_as::<_, SessionInfo>(
        "SELECT id, kind::text AS kind, device_name, user_agent, created_at, last_seen_at, expires_at
         FROM sessions WHERE revoked_at IS NULL AND expires_at > now() ORDER BY last_seen_at DESC",
    )
    .fetch_all(&mut *tx)
    .await
    .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    Ok(rows)
}

/// Revokes one of the caller's sessions. RLS guarantees users cannot revoke others' sessions.
pub async fn revoke(db: &Db, scope: Scope, session_id: Uuid) -> Result<bool, Error> {
    let mut tx = db.scoped(scope).await?;
    let res = sqlx::query("UPDATE sessions SET revoked_at = now() WHERE id = $1 AND revoked_at IS NULL")
        .bind(session_id)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    bragnan_db::audit(
        &mut tx,
        bragnan_db::AuditEntry {
            tenant_id: Some(scope.tenant_id),
            actor_type: "user",
            actor_id: Some(scope.user_id),
            target_type: Some("session"),
            target_id: Some(session_id.to_string()),
            ..bragnan_db::AuditEntry::new(
                "session.revoke",
                if res.rows_affected() == 1 {
                    "success"
                } else {
                    "failure"
                },
            )
        },
    )
    .await?;
    tx.commit().await.map_err(db_err)?;
    Ok(res.rows_affected() == 1)
}

/// Revokes every session of the caller except `keep`.
pub async fn revoke_all_except(db: &Db, scope: Scope, keep: Option<Uuid>) -> Result<u64, Error> {
    let mut tx = db.scoped(scope).await?;
    let res = sqlx::query(
        "UPDATE sessions SET revoked_at = now() WHERE revoked_at IS NULL AND ($1::uuid IS NULL OR id <> $1)",
    )
    .bind(keep)
    .execute(&mut *tx)
    .await
    .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    Ok(res.rows_affected())
}

fn truncate(s: &str, max: usize) -> String {
    s.chars().take(max).collect()
}
