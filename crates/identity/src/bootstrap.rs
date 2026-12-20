//! First-run bootstrap: a one-time, expiring token lets the operator create the first administrator.
//! There is never a default username/password pair.

use bragnan_core::{Error, ErrorKind, redact::Secret, token};
use bragnan_db::{AuditEntry, Db, audit, db_err};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::{
    password,
    session::{self, IssuedSession, SessionKind, SessionMeta},
    validate,
};

pub const BOOTSTRAP_PREFIX: &str = "bgb_";

#[derive(Debug)]
pub enum BootstrapState {
    /// At least one user exists; bootstrap is closed forever.
    Initialized,
    /// A fresh token was issued; show it to the operator once.
    Issued {
        token: Secret<String>,
        expires_at: OffsetDateTime,
    },
    /// A valid token already exists (its plaintext is not recoverable; rotate to get a new one).
    Pending { expires_at: OffsetDateTime },
}

pub async fn is_initialized(db: &Db) -> Result<bool, Error> {
    sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM users)")
        .fetch_one(db.system())
        .await
        .map_err(db_err)
}

/// Issues a token if the instance is not initialized and no valid token exists.
pub async fn ensure_token(db: &Db, ttl: time::Duration) -> Result<BootstrapState, Error> {
    if is_initialized(db).await? {
        return Ok(BootstrapState::Initialized);
    }
    let pending: Option<OffsetDateTime> = sqlx::query_scalar(
        "SELECT max(expires_at) FROM bootstrap_tokens WHERE used_at IS NULL AND expires_at > now()",
    )
    .fetch_one(db.system())
    .await
    .map_err(db_err)?;
    if let Some(expires_at) = pending {
        return Ok(BootstrapState::Pending { expires_at });
    }
    rotate(db, ttl).await
}

/// The first administrator, as typed on the server (`bragnan admin create`, the installer).
#[derive(Debug, Clone)]
pub struct FirstAdmin {
    pub email: String,
    pub password: String,
    pub display_name: String,
    pub locale: String,
    pub timezone: String,
}

/// Creates the first administrator without a setup link, for someone at the server's console:
/// the input is checked first, then a token is issued and consumed in one go. A setup link
/// handed out earlier stops working only once the input has passed the checks. Fails with
/// `Conflict` when the instance is already set up.
pub async fn create_first_admin(
    db: &Db,
    admin: FirstAdmin,
    ttl: time::Duration,
    session_ttl: time::Duration,
) -> Result<BootstrapOutcome, Error> {
    let email = validate::email(&admin.email)?;
    validate::display_name(&admin.display_name)?;
    validate::locale(&admin.locale)?;
    validate::timezone(&admin.timezone)?;
    password::check_policy(&admin.password, &email)?;
    let token = match rotate(db, ttl).await? {
        BootstrapState::Issued { token, .. } => token,
        BootstrapState::Initialized | BootstrapState::Pending { .. } => {
            return Err(Error::new(
                ErrorKind::Conflict,
                "This instance is already set up: sign in, or ask an administrator for an invitation.",
            ));
        }
    };
    complete(
        db,
        BootstrapInput {
            token: token.expose().clone(),
            email: admin.email,
            password: admin.password,
            display_name: admin.display_name,
            locale: admin.locale,
            timezone: admin.timezone,
        },
        session_ttl,
        &SessionMeta::default(),
    )
    .await
}

/// Invalidates existing tokens and issues a new one (CLI: `bragnan admin bootstrap-token`).
pub async fn rotate(db: &Db, ttl: time::Duration) -> Result<BootstrapState, Error> {
    if is_initialized(db).await? {
        return Ok(BootstrapState::Initialized);
    }
    let t = token::issue(BOOTSTRAP_PREFIX);
    let expires_at = OffsetDateTime::now_utc() + ttl;
    let mut tx = db.system().begin().await.map_err(db_err)?;
    sqlx::query(
        "UPDATE bootstrap_tokens SET expires_at = now() WHERE used_at IS NULL AND expires_at > now()",
    )
    .execute(&mut *tx)
    .await
    .map_err(db_err)?;
    sqlx::query("INSERT INTO bootstrap_tokens (id, token_hash, expires_at) VALUES ($1, $2, $3)")
        .bind(bragnan_core::ids::new_id())
        .bind(&t.hash)
        .bind(expires_at)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    audit(&mut tx, AuditEntry::new("bootstrap.token_issued", "success")).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(BootstrapState::Issued {
        token: t.plaintext,
        expires_at,
    })
}

#[derive(Debug, Clone)]
pub struct BootstrapInput {
    pub token: String,
    pub email: String,
    pub password: String,
    pub display_name: String,
    pub locale: String,
    pub timezone: String,
}

#[derive(Debug)]
pub struct BootstrapOutcome {
    pub tenant_id: Uuid,
    pub user_id: Uuid,
    pub workspace_id: Uuid,
    pub agent_id: Uuid,
    pub session: IssuedSession,
}

/// Consumes the token and creates the tenant, the administrator, their personal workspace and agent.
pub async fn complete(
    db: &Db,
    input: BootstrapInput,
    session_ttl: time::Duration,
    meta: &SessionMeta,
) -> Result<BootstrapOutcome, Error> {
    let email = validate::email(&input.email)?;
    let display_name = validate::display_name(&input.display_name)?;
    let locale = validate::locale(&input.locale)?;
    let timezone = validate::timezone(&input.timezone)?;
    password::check_policy(&input.password, &email)?;
    let password_hash = password::hash(input.password).await?;

    let invalid = || {
        Error::new(
            ErrorKind::Unauthenticated,
            "The setup link is invalid or has expired.",
        )
    };
    if !input.token.starts_with(BOOTSTRAP_PREFIX) {
        return Err(invalid());
    }
    let hash = token::hash_token(&input.token);

    let mut tx = db.system().begin().await.map_err(db_err)?;
    // Serialize concurrent bootstrap attempts.
    lock(&mut tx).await?;
    let token_id: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM bootstrap_tokens WHERE token_hash = $1 AND used_at IS NULL AND expires_at > now() FOR UPDATE",
    )
    .bind(&hash)
    .fetch_optional(&mut *tx)
    .await
    .map_err(db_err)?;
    let Some(token_id) = token_id else {
        audit(&mut tx, AuditEntry::new("bootstrap.complete", "denied")).await?;
        tx.commit().await.map_err(db_err)?;
        return Err(invalid());
    };
    let initialized: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM users)")
        .fetch_one(&mut *tx)
        .await
        .map_err(db_err)?;
    if initialized {
        return Err(Error::new(
            ErrorKind::Conflict,
            "This instance is already set up.",
        ));
    }

    let FirstAdminIds {
        tenant_id,
        user_id,
        workspace_id,
        agent_id,
    } = insert_first_admin(
        &mut tx,
        &email,
        &display_name,
        &locale,
        &timezone,
        Some(&password_hash),
    )
    .await?;
    sqlx::query("UPDATE bootstrap_tokens SET used_at = now() WHERE id = $1")
        .bind(token_id)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    let session = session::issue_in(&mut tx, tenant_id, user_id, SessionKind::Web, session_ttl, meta).await?;
    audit(
        &mut tx,
        AuditEntry {
            tenant_id: Some(tenant_id),
            actor_type: "user",
            actor_id: Some(user_id),
            ip: meta.ip.clone(),
            request_id: meta.request_id.clone(),
            ..AuditEntry::new("bootstrap.complete", "success")
        },
    )
    .await?;
    tx.commit().await.map_err(db_err)?;
    Ok(BootstrapOutcome {
        tenant_id,
        user_id,
        workspace_id,
        agent_id,
        session,
    })
}

pub struct FirstAdminIds {
    pub tenant_id: Uuid,
    pub user_id: Uuid,
    pub workspace_id: Uuid,
    pub agent_id: Uuid,
}

/// Takes the lock that serializes everything that creates the first administrator, until the
/// transaction ends.
pub async fn lock(tx: &mut bragnan_db::Tx) -> Result<(), Error> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext('bragnan.bootstrap'))")
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    Ok(())
}

/// Creates the tenant, its first administrator (its owner, ADR-0096), their personal workspace and agent. The caller
/// holds [`lock`], has checked that no user exists, and passes values that are already validated.
/// `password_hash` is `None` for an administrator who signs in with the provider only.
pub async fn insert_first_admin(
    tx: &mut bragnan_db::Tx,
    email: &str,
    display_name: &str,
    locale: &str,
    timezone: &str,
    password_hash: Option<&str>,
) -> Result<FirstAdminIds, Error> {
    let ids = FirstAdminIds {
        tenant_id: bragnan_core::ids::new_id(),
        user_id: bragnan_core::ids::new_id(),
        workspace_id: bragnan_core::ids::new_id(),
        agent_id: bragnan_core::ids::new_id(),
    };
    sqlx::query("INSERT INTO tenants (id, name) VALUES ($1, $2)")
        .bind(ids.tenant_id)
        .bind(format!("{display_name}'s instance"))
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    sqlx::query(
        "INSERT INTO users (id, tenant_id, email, display_name, locale, timezone, password_hash, role_id)
         VALUES ($1, $2, $3, $4, $5, $6, $7, provided_role($2, 'owner'))",
    )
    .bind(ids.user_id)
    .bind(ids.tenant_id)
    .bind(email)
    .bind(display_name)
    .bind(locale)
    .bind(timezone)
    .bind(password_hash)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    create_personal_space(tx, ids.tenant_id, ids.user_id, ids.workspace_id, ids.agent_id).await?;
    Ok(ids)
}

/// Creates the personal workspace, owner membership and personal agent for a new user.
pub async fn create_personal_space(
    tx: &mut bragnan_db::Tx,
    tenant_id: Uuid,
    user_id: Uuid,
    workspace_id: Uuid,
    agent_id: Uuid,
) -> Result<(), Error> {
    sqlx::query(
        "INSERT INTO workspaces (id, tenant_id, kind, name, created_by) VALUES ($1, $2, 'personal', $4, $3)",
    )
    .bind(workspace_id)
    .bind(tenant_id)
    .bind(user_id)
    .bind(crate::workspace::PERSONAL_NAME)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    sqlx::query(
        "INSERT INTO memberships (tenant_id, workspace_id, user_id, role) VALUES ($1, $2, $3, 'owner')",
    )
    .bind(tenant_id)
    .bind(workspace_id)
    .bind(user_id)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    sqlx::query("INSERT INTO agents (id, tenant_id, workspace_id, owner_user_id) VALUES ($1, $2, $3, $4)")
        .bind(agent_id)
        .bind(tenant_id)
        .bind(workspace_id)
        .bind(user_id)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    Ok(())
}
