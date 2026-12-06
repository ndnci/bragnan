//! Password login. Responses never reveal whether an account exists.

use bragnan_core::{Error, ErrorKind};
use bragnan_db::{AuditEntry, Db, audit, db_err};
use uuid::Uuid;

use crate::{
    password,
    session::{self, IssuedSession, SessionKind, SessionMeta},
};

#[derive(Debug)]
pub enum LoginOutcome {
    Success(IssuedSession),
    /// Password correct but a second factor is required (TOTP/passkey); no session issued yet.
    SecondFactorRequired {
        user_id: Uuid,
        /// Single-use token to send back with the code (see [`crate::mfa::complete_login`]).
        challenge: bragnan_core::redact::Secret<String>,
    },
}

pub fn invalid_credentials() -> Error {
    Error::new(ErrorKind::Unauthenticated, "Invalid email or password.")
}

pub async fn login(
    db: &Db,
    email: &str,
    password_plain: String,
    kind: SessionKind,
    ttl: time::Duration,
    meta: &SessionMeta,
) -> Result<LoginOutcome, Error> {
    let email = email.trim().to_lowercase();
    // System path: identity is unknown until the password is verified.
    let row: Option<(Uuid, Uuid, Option<String>, bool, bool)> = sqlx::query_as(
        "SELECT u.id, u.tenant_id, u.password_hash, u.disabled_at IS NOT NULL,
                EXISTS (SELECT 1 FROM user_totp t WHERE t.id = u.id AND t.confirmed_at IS NOT NULL)
         FROM users u WHERE u.email = $1",
    )
    .bind(&email)
    .fetch_optional(db.system())
    .await
    .map_err(db_err)?;

    let stored = row.as_ref().and_then(|r| r.2.clone());
    let ok = password::verify(password_plain, stored).await;

    let mut tx = db.system().begin().await.map_err(db_err)?;
    let Some((user_id, tenant_id, _, disabled, totp)) = row.filter(|_| ok) else {
        audit(
            &mut tx,
            AuditEntry {
                actor_type: "anonymous",
                ip: meta.ip.clone(),
                request_id: meta.request_id.clone(),
                ..AuditEntry::new("auth.login", "failure")
            },
        )
        .await?;
        tx.commit().await.map_err(db_err)?;
        return Err(invalid_credentials());
    };
    if disabled {
        audit(
            &mut tx,
            AuditEntry {
                tenant_id: Some(tenant_id),
                actor_type: "user",
                actor_id: Some(user_id),
                ip: meta.ip.clone(),
                ..AuditEntry::new("auth.login", "denied")
            },
        )
        .await?;
        tx.commit().await.map_err(db_err)?;
        return Err(invalid_credentials());
    }
    if totp {
        let challenge = crate::mfa::start_challenge(&mut tx, tenant_id, user_id, kind, meta).await?;
        audit(
            &mut tx,
            AuditEntry {
                tenant_id: Some(tenant_id),
                actor_type: "user",
                actor_id: Some(user_id),
                ip: meta.ip.clone(),
                request_id: meta.request_id.clone(),
                ..AuditEntry::new("auth.second_factor_requested", "success")
            },
        )
        .await?;
        tx.commit().await.map_err(db_err)?;
        return Ok(LoginOutcome::SecondFactorRequired { user_id, challenge });
    }
    let issued = session::issue_in(&mut tx, tenant_id, user_id, kind, ttl, meta).await?;
    audit(
        &mut tx,
        AuditEntry {
            tenant_id: Some(tenant_id),
            actor_type: "user",
            actor_id: Some(user_id),
            target_type: Some("session"),
            target_id: Some(issued.id.to_string()),
            ip: meta.ip.clone(),
            request_id: meta.request_id.clone(),
            metadata: serde_json::json!({ "kind": kind.as_str() }),
            ..AuditEntry::new("auth.login", "success")
        },
    )
    .await?;
    tx.commit().await.map_err(db_err)?;
    Ok(LoginOutcome::Success(issued))
}
