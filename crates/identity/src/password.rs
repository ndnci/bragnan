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
