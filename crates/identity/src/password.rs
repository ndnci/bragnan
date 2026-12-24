//! Password hashing with Argon2id (OWASP baseline parameters) and a minimal, NIST-aligned policy:
//! length-based, no composition rules, rejects passwords equal to or containing the email local part.

use std::sync::OnceLock;

use argon2::{
    Argon2,
    password_hash::{PasswordHasher, PasswordVerifier, phc::PasswordHash},
};
use bragnan_core::Error;

pub const MIN_LEN: usize = 12;
pub const MAX_LEN: usize = 1024;

pub fn check_policy(password: &str, email: &str) -> Result<(), Error> {
    let n = password.chars().count();
    if n < MIN_LEN {
        return Err(Error::field("password", "too_short"));
    }
    if n > MAX_LEN {
        return Err(Error::field("password", "too_long"));
    }
    let local = email.split('@').next().unwrap_or_default().to_lowercase();
    let lower = password.to_lowercase();
    if lower == email.to_lowercase() || (local.len() >= 4 && lower.contains(&local)) {
        return Err(Error::field("password", "contains_email"));
    }
    if password.chars().collect::<std::collections::HashSet<_>>().len() < 4 {
        return Err(Error::field("password", "too_repetitive"));
    }
    Ok(())
}

/// Hashes on a blocking thread (Argon2 is intentionally CPU and memory heavy).
pub async fn hash(password: String) -> Result<String, Error> {
    tokio::task::spawn_blocking(move || {
        Argon2::default()
            .hash_password(password.as_bytes())
            .map(|h| h.to_string())
            .map_err(|e| Error::internal(std::io::Error::other(e.to_string())))
    })
    .await
    .map_err(Error::internal)?
}

/// Verifies a password. When `stored` is `None` a dummy hash is verified so that unknown accounts
/// take the same time as known ones (prevents user enumeration by timing).
pub async fn verify(password: String, stored: Option<String>) -> bool {
    let known = stored.is_some();
    let target = stored.unwrap_or_else(|| dummy_hash().to_owned());
    let matched = tokio::task::spawn_blocking(move || {
        let Ok(parsed) = PasswordHash::new(&target) else {
            return false;
        };
        Argon2::default()
            .verify_password(password.as_bytes(), &parsed)
            .is_ok()
    })
    .await
    .unwrap_or(false);
    matched && known
}

/// Re-checks the signed-in person's password before a sensitive change (system path read of the
/// hash only). Takes the same time whether or not the account has a password.
pub async fn verify_user(
    db: &bragnan_db::Db,
    user_id: uuid::Uuid,
    password: String,
) -> Result<bool, bragnan_core::Error> {
    let stored: Option<String> = sqlx::query_scalar("SELECT password_hash FROM users WHERE id = $1")
        .bind(user_id)
        .fetch_optional(db.system())
        .await
        .map_err(bragnan_db::db_err)?
        .flatten();
    Ok(verify(password, stored).await)
}

/// How long after signing in an account without a password may choose its first one.
pub const FIRST_PASSWORD_WINDOW: time::Duration = time::Duration::minutes(10);

/// The outcome of [`set`], for the audit trail and the caller.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PasswordSet {
    /// The account had none (it was made by the sign-in provider).
    First,
    Changed,
}

/// Sets the caller's password and signs their other sessions out.
///
/// An account that has a password must give it (`current`). An account without one (made by the
/// sign-in provider) has nothing to give: its first password is accepted only from a session
/// opened in the last [`FIRST_PASSWORD_WINDOW`], so that a browser left open, or a stolen session,
/// cannot quietly add a way to sign in. Runs on the system path: request transactions cannot
/// write the security columns of `users`.
pub async fn set(
    db: &bragnan_db::Db,
    ctx: &crate::AuthContext,
    current: Option<String>,
    new: String,
    meta: &crate::SessionMeta,
) -> Result<PasswordSet, Error> {
    use bragnan_core::ErrorKind;
    use bragnan_db::{AuditEntry, audit, db_err};

    let row: Option<(String, Option<String>, time::OffsetDateTime)> = sqlx::query_as(
        "SELECT u.email::text, u.password_hash, s.created_at FROM users u
         JOIN sessions s ON s.user_id = u.id
         WHERE u.id = $1 AND s.id = $2 AND s.revoked_at IS NULL",
    )
    .bind(ctx.user_id)
    .bind(ctx.session_id)
    .fetch_optional(db.system())
    .await
    .map_err(db_err)?;
    // API tokens have no session row; they are refused before this point as well.
    let (email, stored, session_started) = row.ok_or_else(Error::forbidden)?;
    let entry = |action: &'static str, outcome: &'static str, reason: &str| AuditEntry {
        tenant_id: Some(ctx.tenant_id),
        actor_type: "user",
        actor_id: Some(ctx.user_id),
        ip: meta.ip.clone(),
        request_id: meta.request_id.clone(),
        metadata: if reason.is_empty() {
            serde_json::json!({})
        } else {
            serde_json::json!({ "reason": reason })
        },
        ..AuditEntry::new(action, outcome)
    };
    let outcome = if stored.is_some() {
        PasswordSet::Changed
    } else {
        PasswordSet::First
    };
    let action = match outcome {
        PasswordSet::First => "auth.password.set",
        PasswordSet::Changed => "auth.password.change",
    };
    let refusal = match (outcome, current) {
        (PasswordSet::Changed, None) => {
            Some((Error::field("current_password", "required"), "no_password_given"))
        }
        (PasswordSet::Changed, Some(given)) => (!verify(given, stored).await)
            .then(|| (Error::field("current_password", "incorrect"), "wrong_password")),
        (PasswordSet::First, _) => {
            (time::OffsetDateTime::now_utc() - session_started > FIRST_PASSWORD_WINDOW).then(|| {
                (
                    Error::new(
                        ErrorKind::Forbidden,
                        "Sign in again, then choose your password within ten minutes.",
                    ),
                    "stale_session",
                )
            })
        }
    };
    if let Some((error, reason)) = refusal {
        let mut tx = db.system().begin().await.map_err(db_err)?;
        audit(&mut tx, entry(action, "denied", reason)).await?;
        tx.commit().await.map_err(db_err)?;
        return Err(error);
    }
    check_policy(&new, &email)?;
    let hashed = hash(new).await?;
    let mut tx = db.system().begin().await.map_err(db_err)?;
    sqlx::query("UPDATE users SET password_hash = $2, updated_at = now() WHERE id = $1")
        .bind(ctx.user_id)
        .bind(&hashed)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    // Whoever else holds a session (another browser, a paired device) signs in again.
    sqlx::query(
        "UPDATE sessions SET revoked_at = now() WHERE user_id = $1 AND id <> $2 AND revoked_at IS NULL
            AND id IS DISTINCT FROM (SELECT device_session_id FROM sessions WHERE id = $2)",
    )
    .bind(ctx.user_id)
    .bind(ctx.session_id)
    .execute(&mut *tx)
    .await
    .map_err(db_err)?;
    audit(&mut tx, entry(action, "success", "")).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(outcome)
}

fn dummy_hash() -> &'static str {
    static DUMMY: OnceLock<String> = OnceLock::new();
    DUMMY.get_or_init(|| {
        Argon2::default()
            .hash_password(b"bragnan-dummy-password-for-timing")
            .map(|h| h.to_string())
            .unwrap_or_default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn policy() {
        assert!(check_policy("short", "a@b.c").is_err());
        assert!(check_policy("aaaaaaaaaaaaaaaa", "a@b.c").is_err());
        assert!(check_policy("my alice123 secret", "alice123@x.org").is_err());
        assert!(check_policy("correct horse battery", "alice@x.org").is_ok());
    }

    #[tokio::test]
    async fn hash_and_verify() {
        let h = hash("correct horse battery".into()).await.expect("hash");
        assert!(h.starts_with("$argon2id$"));
        assert!(verify("correct horse battery".into(), Some(h.clone())).await);
        assert!(!verify("wrong horse battery".into(), Some(h)).await);
        assert!(
            !verify("bragnan-dummy-password-for-timing".into(), None).await,
            "dummy never authenticates"
        );
    }
}
