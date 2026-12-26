//! Opaque session tokens (only SHA-256 hashes stored), lookup, listing and per-device revocation.

use bragnan_core::access::{Capabilities, Capability};
use bragnan_core::{Error, redact::Secret, token};
use bragnan_db::{Db, Scope, Tx, db_err};
use serde::Serialize;
use time::OffsetDateTime;
use uuid::Uuid;

pub const SESSION_PREFIX: &str = "bgs_";
pub const REFRESH_PREFIX: &str = "bgr_";
/// Lifetime of a device access token; the refresh token gets a new one.
pub const ACCESS_TTL: time::Duration = time::Duration::minutes(15);

/// Session lifetimes: web cookies, and paired devices (renewed by each refresh, so it is how long a
/// device may stay unused before it has to sign in again).
#[derive(Debug, Clone, Copy)]
pub struct SessionTtls {
    pub web: time::Duration,
    pub device: time::Duration,
}

impl SessionTtls {
    pub fn for_kind(&self, kind: SessionKind) -> time::Duration {
        if kind == SessionKind::Web {
            self.web
        } else {
            self.device
        }
    }
}

impl From<time::Duration> for SessionTtls {
    /// The same lifetime for both (tests, bootstrap).
    fn from(d: time::Duration) -> Self {
        Self { web: d, device: d }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum SessionKind {
    Web,
    Mobile,
    Extension,
    Cli,
    /// The desktop app (ADR-0143): only by pairing, its window signs in as a browser does.
    Desktop,
    /// What follows the orders given to a person's computer (ADR-0144): it reaches those, and nothing of
    /// the person.
    Computer,
}

impl SessionKind {
    pub fn as_str(self) -> &'static str {
        match self {
            SessionKind::Web => "web",
            SessionKind::Mobile => "mobile",
            SessionKind::Extension => "extension",
            SessionKind::Cli => "cli",
            SessionKind::Desktop => "desktop",
            SessionKind::Computer => "computer",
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
    /// Web: the session token (cookie). Devices: a short-lived access token.
    pub token: Secret<String>,
    /// When `token` stops working.
    pub expires_at: OffsetDateTime,
    /// Devices only: single-use token to get the next access token.
    pub refresh_token: Option<Secret<String>>,
}

/// Authenticated identity attached to a request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AuthContext {
    pub tenant_id: Uuid,
    pub user_id: Uuid,
    pub session_id: Uuid,
    /// What their role lets them do (ADR-0096); nothing to run the instance for an API token.
    pub capabilities: Capabilities,
}

impl AuthContext {
    pub fn can(&self, c: Capability) -> bool {
        self.capabilities.has(c)
    }

    /// Refuses someone whose role does not have `c`.
    pub fn require(&self, c: Capability) -> Result<(), Error> {
        self.capabilities.require(c)
    }

    pub fn scope(&self) -> Scope {
        Scope {
            tenant_id: self.tenant_id,
            user_id: self.user_id,
        }
    }
}

/// Inserts a session inside an existing transaction (system or scoped as the same user). Device
/// sessions get a short access token and a refresh token; `ttl` is the session's lifetime.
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
    let now = OffsetDateTime::now_utc();
    let expires_at = now + ttl;
    let device = kind != SessionKind::Web;
    let access_expires_at = device.then(|| (now + ACCESS_TTL).min(expires_at));
    sqlx::query(
        "INSERT INTO sessions (id, tenant_id, user_id, token_hash, kind, device_name, user_agent, ip, expires_at,
                               access_expires_at)
         VALUES ($1, $2, $3, $4, $5::session_kind, $6, $7, $8::inet, $9, $10)",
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
    .bind(access_expires_at)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    let refresh_token = if device {
        Some(new_refresh_token(tx, id).await?)
    } else {
        None
    };
    Ok(IssuedSession {
        id,
        token: t.plaintext,
        expires_at: access_expires_at.unwrap_or(expires_at),
        refresh_token,
    })
}

async fn new_refresh_token(tx: &mut Tx, session_id: Uuid) -> Result<Secret<String>, Error> {
    let r = token::issue(REFRESH_PREFIX);
    sqlx::query("INSERT INTO session_refresh_tokens (id, session_id, token_hash) VALUES ($1, $2, $3)")
        .bind(bragnan_core::ids::new_id())
        .bind(session_id)
        .bind(&r.hash)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    Ok(r.plaintext)
}

fn refresh_refused() -> Error {
    Error::new(
        bragnan_core::ErrorKind::Unauthenticated,
        "This device has to sign in again.",
    )
}

/// Swaps a refresh token for a new access token and a new refresh token (system path). A refresh
/// token works once: presenting one that was already used means it was copied, so the whole device
/// session is revoked. Each refresh renews the session for `device_ttl`.
pub async fn refresh(
    db: &Db,
    refresh_plain: &str,
    device_ttl: time::Duration,
    meta: &SessionMeta,
) -> Result<IssuedSession, Error> {
    if !refresh_plain.starts_with(REFRESH_PREFIX) || refresh_plain.len() > 200 {
        return Err(refresh_refused());
    }
    let mut tx = db.system().begin().await.map_err(db_err)?;
    let row: Option<(Uuid, Option<OffsetDateTime>, Uuid, Uuid, Uuid, bool)> = sqlx::query_as(
        "SELECT r.id, r.used_at, s.id, s.tenant_id, s.user_id,
                s.revoked_at IS NULL AND s.expires_at > now() AND u.disabled_at IS NULL
         FROM session_refresh_tokens r
         JOIN sessions s ON s.id = r.session_id
         JOIN users u ON u.id = s.user_id
         WHERE r.token_hash = $1
         FOR UPDATE OF r, s",
    )
    .bind(token::hash_token(refresh_plain))
    .fetch_optional(&mut *tx)
    .await
    .map_err(db_err)?;
    let Some((refresh_id, used_at, session_id, tenant_id, user_id, live)) = row else {
        return Err(refresh_refused());
    };
    if used_at.is_some() {
        if live {
            sqlx::query("UPDATE sessions SET revoked_at = now() WHERE id = $1")
                .bind(session_id)
                .execute(&mut *tx)
                .await
                .map_err(db_err)?;
            bragnan_db::audit(
                &mut tx,
                bragnan_db::AuditEntry {
                    tenant_id: Some(tenant_id),
                    actor_type: "user",
                    actor_id: Some(user_id),
                    target_type: Some("session"),
                    target_id: Some(session_id.to_string()),
                    ip: meta.ip.clone(),
                    request_id: meta.request_id.clone(),
                    metadata: serde_json::json!({ "reason": "refresh_token_reused" }),
                    ..bragnan_db::AuditEntry::new("auth.session.revoked", "denied")
                },
            )
            .await?;
            tx.commit().await.map_err(db_err)?;
        }
        return Err(refresh_refused());
    }
    if !live {
        return Err(refresh_refused());
    }
    let now = OffsetDateTime::now_utc();
    let expires_at = now + device_ttl;
    let access_expires_at = (now + ACCESS_TTL).min(expires_at);
    let t = token::issue(SESSION_PREFIX);
    sqlx::query("UPDATE session_refresh_tokens SET used_at = now() WHERE id = $1")
        .bind(refresh_id)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    // Used tokens are kept only to recognise a replay; older ones are not needed.
    sqlx::query(
        "DELETE FROM session_refresh_tokens WHERE session_id = $1 AND used_at < now() - interval '30 days'",
    )
    .bind(session_id)
    .execute(&mut *tx)
    .await
    .map_err(db_err)?;
    sqlx::query(
        "UPDATE sessions SET token_hash = $2, access_expires_at = $3, expires_at = $4, last_seen_at = now(),
                             ip = COALESCE($5::inet, ip)
         WHERE id = $1",
    )
    .bind(session_id)
    .bind(&t.hash)
    .bind(access_expires_at)
    .bind(expires_at)
    .bind(meta.ip.as_deref())
    .execute(&mut *tx)
    .await
    .map_err(db_err)?;
    let refresh_token = new_refresh_token(&mut tx, session_id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(IssuedSession {
        id: session_id,
        token: t.plaintext,
        expires_at: access_expires_at,
        refresh_token: Some(refresh_token),
    })
}

/// Resolves a bearer/cookie token. System path: runs before any identity exists.
/// Also refreshes `last_seen_at` at most once per minute.
///
/// Never the session of a computer that follows orders (ADR-0144): what asks who the person is does not know
/// it, so that nothing is open to it by default. See [`authenticate_computer`].
pub async fn authenticate(db: &Db, token_plain: &str) -> Result<Option<AuthContext>, Error> {
    look_up(db, token_plain, false).await
}

/// The session of a computer that follows orders, and no other.
pub async fn authenticate_computer(db: &Db, token_plain: &str) -> Result<Option<AuthContext>, Error> {
    look_up(db, token_plain, true).await
}

async fn look_up(db: &Db, token_plain: &str, computer: bool) -> Result<Option<AuthContext>, Error> {
    if !token_plain.starts_with(SESSION_PREFIX) || token_plain.len() > 200 {
        return Ok(None);
    }
    let hash = token::hash_token(token_plain);
    let row: Option<(Uuid, Uuid, Uuid, Vec<String>)> = sqlx::query_as(
        "UPDATE sessions s SET last_seen_at = CASE WHEN s.last_seen_at < now() - interval '1 minute'
                                                   THEN now() ELSE s.last_seen_at END
         FROM users u JOIN roles r ON r.id = u.role_id
         WHERE s.token_hash = $1 AND (s.kind::text = 'computer') = $2
           AND s.revoked_at IS NULL AND s.expires_at > now()
           AND (s.access_expires_at IS NULL OR s.access_expires_at > now())
           AND u.id = s.user_id AND u.disabled_at IS NULL
           AND (s.device_session_id IS NULL OR EXISTS (
                SELECT 1 FROM sessions d WHERE d.id = s.device_session_id
                   AND d.revoked_at IS NULL AND d.expires_at > now()))
         RETURNING s.id, s.tenant_id, s.user_id, r.capabilities",
    )
    .bind(hash)
    .bind(computer)
    .fetch_optional(db.system())
    .await
    .map_err(db_err)?;
    Ok(
        row.map(|(session_id, tenant_id, user_id, capabilities)| AuthContext {
            tenant_id,
            user_id,
            session_id,
            capabilities: Capabilities::read(&capabilities),
        }),
    )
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
    /// The one that asks, or the device its window belongs to.
    pub current: bool,
}

/// The caller's devices and browsers, seen from their session `current`. The window of the desktop app is
/// not one more: it goes with its device.
pub async fn list(db: &Db, scope: Scope, current: Uuid) -> Result<Vec<SessionInfo>, Error> {
    let mut tx = db.scoped(scope).await?;
    let rows = sqlx::query_as::<_, SessionInfo>(
        "SELECT s.id, s.kind::text AS kind, s.device_name, s.user_agent, s.created_at, s.expires_at,
                greatest(s.last_seen_at, (SELECT max(w.last_seen_at) FROM sessions w
                                           WHERE w.device_session_id = s.id)) AS last_seen_at,
                s.id = $1 OR EXISTS (SELECT 1 FROM sessions w WHERE w.id = $1 AND w.device_session_id = s.id)
                    AS current
         FROM sessions s
         WHERE s.revoked_at IS NULL AND s.expires_at > now() AND s.device_session_id IS NULL
         ORDER BY last_seen_at DESC",
    )
    .bind(current)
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

/// Signs the caller out of the session they use. In the window of the desktop app, that is the whole app:
/// it would open the window again.
pub async fn sign_out(db: &Db, scope: Scope, session_id: Uuid) -> Result<(), Error> {
    let mut tx = db.scoped(scope).await?;
    let device: Option<Uuid> = sqlx::query_scalar("SELECT device_session_id FROM sessions WHERE id = $1")
        .bind(session_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(db_err)?
        .flatten();
    tx.commit().await.map_err(db_err)?;
    if let Some(device) = device {
        revoke(db, scope, device).await?;
    }
    revoke(db, scope, session_id).await.map(|_| ())
}

/// The web session of the window of the desktop app (ADR-0143), for the device session `device`. There is one
/// window: the session of an earlier one ends.
pub async fn for_window(
    db: &Db,
    scope: Scope,
    device: Uuid,
    ttl: time::Duration,
    meta: &SessionMeta,
) -> Result<IssuedSession, Error> {
    let mut tx = db.system().begin().await.map_err(db_err)?;
    // Held until the end: two windows asked at once are made one after the other.
    let desktop: Option<bool> = sqlx::query_scalar(
        "SELECT kind::text = 'desktop' FROM sessions WHERE id = $1 AND user_id = $2 AND revoked_at IS NULL FOR UPDATE",
    )
    .bind(device)
    .bind(scope.user_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(db_err)?;
    if desktop != Some(true) {
        return Err(Error::new(
            bragnan_core::ErrorKind::Forbidden,
            "Only the desktop app opens a window this way.",
        ));
    }
    // Not the one that follows orders on the same computer (ADR-0144).
    sqlx::query(
        "UPDATE sessions SET revoked_at = now()
          WHERE device_session_id = $1 AND kind::text = 'web' AND revoked_at IS NULL",
    )
    .bind(device)
    .execute(&mut *tx)
    .await
    .map_err(db_err)?;
    let issued = issue_in(
        &mut tx,
        scope.tenant_id,
        scope.user_id,
        SessionKind::Web,
        ttl,
        meta,
    )
    .await?;
    sqlx::query("UPDATE sessions SET device_session_id = $2 WHERE id = $1")
        .bind(issued.id)
        .bind(device)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    Ok(issued)
}

/// The session of a computer that follows orders (ADR-0144), asked for by the program of that computer that
/// is signed in with `device`: it ends with it, and is not one more device.
pub async fn for_computer(
    db: &Db,
    scope: Scope,
    device: Uuid,
    ttl: time::Duration,
    meta: &SessionMeta,
) -> Result<IssuedSession, Error> {
    let mut tx = db.system().begin().await.map_err(db_err)?;
    // Held until the end: a program signed out meanwhile leaves no computer behind.
    let program: Option<bool> = sqlx::query_scalar(
        "SELECT kind::text IN ('desktop', 'cli', 'extension') FROM sessions
          WHERE id = $1 AND user_id = $2 AND revoked_at IS NULL FOR UPDATE",
    )
    .bind(device)
    .bind(scope.user_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(db_err)?;
    if program != Some(true) {
        return Err(Error::new(
            bragnan_core::ErrorKind::Forbidden,
            "Only the desktop app, the terminal and the browser extension connect what they run on this way.",
        ));
    }
    // Connected again: the session it had is lost to it, and must not go on elsewhere.
    sqlx::query(
        "UPDATE sessions SET revoked_at = now()
          WHERE device_session_id = $1 AND kind::text = 'computer' AND revoked_at IS NULL",
    )
    .bind(device)
    .execute(&mut *tx)
    .await
    .map_err(db_err)?;
    let issued = issue_in(
        &mut tx,
        scope.tenant_id,
        scope.user_id,
        SessionKind::Computer,
        ttl,
        meta,
    )
    .await?;
    sqlx::query("UPDATE sessions SET device_session_id = $2 WHERE id = $1")
        .bind(issued.id)
        .bind(device)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    Ok(issued)
}

/// Revokes every session of the caller except `keep`.
pub async fn revoke_all_except(db: &Db, scope: Scope, keep: Option<Uuid>) -> Result<u64, Error> {
    let mut tx = db.scoped(scope).await?;
    let res = sqlx::query(
        "UPDATE sessions SET revoked_at = now() WHERE revoked_at IS NULL AND ($1::uuid IS NULL
            OR id <> $1 AND id IS DISTINCT FROM (SELECT device_session_id FROM sessions WHERE id = $1))",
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
