//! Two-step sign-in (B-008): TOTP enrolment and verification, recovery codes and login challenges.
//!
//! - The TOTP seed is envelope-encrypted in `user_totp` (purpose `user.totp`, record id = user id)
//!   and covered by key rotation. Enrolment is pending until a first code confirms it.
//! - A code is accepted within one 30-second step either side, and never twice (`last_step`).
//! - Ten recovery codes (50 bits each) are shown once; only their SHA-256 is stored and each works
//!   once.
//! - After a correct password the login answers with a challenge token (5 minutes, 5 attempts);
//!   the session is issued only once the second factor is given against it.

use bragnan_core::redact::Secret;
use bragnan_core::{Error, ErrorKind, token};
use bragnan_db::{AuditEntry, Db, Scope, Tx, audit, db_err};
use bragnan_vault::Envelope;
use bragnan_vault::crypto::Sealed;
use bragnan_vault::totp::Totp;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::session::{self, IssuedSession, SessionKind, SessionMeta};

const PURPOSE: &str = "user.totp";
pub const RECOVERY_CODES: usize = 10;
pub const CHALLENGE_TTL: Duration = Duration::minutes(5);
pub const MAX_ATTEMPTS: i32 = 5;
const PERIOD: u64 = 30;
const CHALLENGE_PREFIX: &str = "bgc_";

const B32: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";

fn base32(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(5) * 8);
    let (mut buffer, mut bits) = (0u32, 0u32);
    for &b in bytes {
        buffer = (buffer << 8) | u32::from(b);
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            out.push(B32[((buffer >> bits) & 31) as usize] as char);
        }
        buffer &= (1 << bits) - 1;
    }
    if bits > 0 {
        out.push(B32[((buffer << (5 - bits)) & 31) as usize] as char);
    }
    out
}

fn now_unix() -> u64 {
    OffsetDateTime::now_utc().unix_timestamp().max(0) as u64
}

fn entry<'a>(scope: Scope, action: &'a str, outcome: &'a str) -> AuditEntry<'a> {
    AuditEntry {
        tenant_id: Some(scope.tenant_id),
        actor_type: "user",
        actor_id: Some(scope.user_id),
        target_type: Some("user"),
        target_id: Some(scope.user_id.to_string()),
        ..AuditEntry::new(action, outcome)
    }
}

fn wrong_code() -> Error {
    Error::field("code", "incorrect")
}

/// Two-step sign-in state for the settings screen.
#[derive(Debug, Clone, serde::Serialize)]
pub struct Status {
    pub enabled: bool,
    pub enabled_at: Option<OffsetDateTime>,
    pub recovery_codes_left: i64,
}

pub async fn status(tx: &mut Tx, scope: Scope) -> Result<Status, Error> {
    let enabled_at: Option<OffsetDateTime> =
        sqlx::query_scalar("SELECT confirmed_at FROM user_totp WHERE id = $1")
            .bind(scope.user_id)
            .fetch_optional(&mut **tx)
            .await
            .map_err(db_err)?
            .flatten();
    let left: i64 =
        sqlx::query_scalar("SELECT count(*) FROM user_recovery_codes WHERE user_id = $1 AND used_at IS NULL")
            .bind(scope.user_id)
            .fetch_one(&mut **tx)
            .await
            .map_err(db_err)?;
    Ok(Status {
        enabled: enabled_at.is_some(),
        enabled_at,
        recovery_codes_left: left,
    })
}

/// A new seed to add to an authenticator app. Shown once; wiped when dropped.
pub struct Setup {
    /// Base32, for typing by hand.
    pub secret: Zeroizing<String>,
    /// `otpauth://totp/...`, for the QR code.
    pub uri: Zeroizing<String>,
}

fn uri_escape(s: &str) -> String {
    url::form_urlencoded::byte_serialize(s.as_bytes())
        .collect::<String>()
        .replace('+', "%20")
}

/// Starts (or restarts) enrolment with a fresh seed. Refused while two-step sign-in is on.
pub async fn begin_setup(
    tx: &mut Tx,
    env: &Envelope,
    scope: Scope,
    issuer: &str,
    account: &str,
) -> Result<Setup, Error> {
    if status(tx, scope).await?.enabled {
        return Err(Error::new(
            ErrorKind::Conflict,
            "Two-step sign-in is already on. Turn it off first to use a new authenticator.",
        ));
    }
    let seed = Zeroizing::new(token::random_bytes::<20>());
    let secret = Zeroizing::new(base32(seed.as_ref()));
    let sealed = env.seal(scope.tenant_id, scope.user_id, PURPOSE, secret.as_bytes())?;
    sqlx::query(
        "INSERT INTO user_totp (id, tenant_id, key_version, wrapped_dek, ciphertext)
         VALUES ($1, $2, $3, $4, $5)
         ON CONFLICT (id) DO UPDATE SET key_version = $3, wrapped_dek = $4, ciphertext = $5,
             confirmed_at = NULL, last_step = 0, created_at = now()",
    )
    .bind(scope.user_id)
    .bind(scope.tenant_id)
    .bind(sealed.key_version as i32)
    .bind(&sealed.wrapped_dek)
    .bind(&sealed.ciphertext)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    let label = format!("{}:{}", uri_escape(issuer), uri_escape(account));
    let uri = Zeroizing::new(format!(
        "otpauth://totp/{label}?secret={}&issuer={}&algorithm=SHA1&digits=6&period={PERIOD}",
        secret.as_str(),
        uri_escape(issuer)
    ));
    Ok(Setup { secret, uri })
}

/// Checks a 6-digit code against the person's seed (pending seeds only when `pending`), within
/// one step either side, and records the step so the same code never works twice.
async fn check_code(
    tx: &mut Tx,
    env: &Envelope,
    tenant: Uuid,
    user: Uuid,
    code: &str,
    pending: bool,
) -> Result<bool, Error> {
    let code: String = code.chars().filter(|c| !c.is_whitespace()).collect();
    if code.len() != 6 || !code.bytes().all(|b| b.is_ascii_digit()) {
        return Ok(false);
    }
    let row: Option<(i32, Vec<u8>, Vec<u8>, i64)> = sqlx::query_as(
        "SELECT key_version, wrapped_dek, ciphertext, last_step FROM user_totp
         WHERE id = $1 AND (confirmed_at IS NULL) = $2 FOR UPDATE",
    )
    .bind(user)
    .bind(pending)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?;
    let Some((version, wrapped_dek, ciphertext, last_step)) = row else {
        return Ok(false);
    };
    let plain = env.open(
        tenant,
        user,
        PURPOSE,
        &Sealed {
            key_version: version as u32,
            wrapped_dek,
            ciphertext,
        },
    )?;
    let secret = Zeroizing::new(String::from_utf8_lossy(&plain).into_owned());
    let totp = Totp::parse(&secret)?;
    let now = now_unix() / PERIOD;
    let mut matched = None;
    for step in [now.saturating_sub(1), now, now + 1] {
        let (expected, _) = totp.code_at(step * PERIOD);
        if token::ct_eq(expected.as_bytes(), code.as_bytes()) && step as i64 > last_step {
            matched = Some(step);
        }
    }
    let Some(step) = matched else {
        return Ok(false);
    };
    sqlx::query("UPDATE user_totp SET last_step = $2 WHERE id = $1")
        .bind(user)
        .bind(step as i64)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    Ok(true)
}

fn normalize_recovery(code: &str) -> String {
    code.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

/// Uses a recovery code: true if it existed and was unused.
async fn use_recovery(tx: &mut Tx, user: Uuid, code: &str) -> Result<bool, Error> {
    let normalized = normalize_recovery(code);
    if normalized.len() != 10 {
        return Ok(false);
    }
    let used = sqlx::query(
        "UPDATE user_recovery_codes SET used_at = now()
         WHERE user_id = $1 AND code_hash = $2 AND used_at IS NULL",
    )
    .bind(user)
    .bind(token::hash_token(&normalized))
    .execute(&mut **tx)
    .await
    .map_err(db_err)?
    .rows_affected();
    Ok(used == 1)
}

/// Replaces every recovery code with ten new ones, returned once (`xxxxx-xxxxx`).
async fn new_recovery_codes(tx: &mut Tx, scope: Scope) -> Result<Vec<Secret<String>>, Error> {
    sqlx::query("DELETE FROM user_recovery_codes WHERE user_id = $1")
        .bind(scope.user_id)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    let mut codes = Vec::with_capacity(RECOVERY_CODES);
    for _ in 0..RECOVERY_CODES {
        let raw = Zeroizing::new(base32(&token::random_bytes::<7>())[..10].to_ascii_lowercase());
        sqlx::query(
            "INSERT INTO user_recovery_codes (id, tenant_id, user_id, code_hash) VALUES ($1, $2, $3, $4)",
        )
        .bind(bragnan_core::ids::new_id())
        .bind(scope.tenant_id)
        .bind(scope.user_id)
        .bind(token::hash_token(&raw))
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
        codes.push(Secret::new(format!("{}-{}", &raw[..5], &raw[5..])));
    }
    Ok(codes)
}

/// Confirms enrolment with a first code; turns two-step sign-in on and returns recovery codes.
pub async fn confirm_setup(
    tx: &mut Tx,
    env: &Envelope,
    scope: Scope,
    code: &str,
) -> Result<Vec<Secret<String>>, Error> {
    if !check_code(tx, env, scope.tenant_id, scope.user_id, code, true).await? {
        return Err(wrong_code());
    }
    sqlx::query("UPDATE user_totp SET confirmed_at = now() WHERE id = $1")
        .bind(scope.user_id)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    let codes = new_recovery_codes(tx, scope).await?;
    audit(tx, entry(scope, "auth.mfa.enabled", "success")).await?;
    Ok(codes)
}

/// A code from the authenticator, or a recovery code.
#[derive(Debug, Clone)]
pub enum Factor {
    Code(String),
    Recovery(String),
}

impl Factor {
    fn label(&self) -> &'static str {
        match self {
            Factor::Code(_) => "totp",
            Factor::Recovery(_) => "recovery_code",
        }
    }
}

async fn check_factor(
    tx: &mut Tx,
    env: &Envelope,
    tenant: Uuid,
    user: Uuid,
    factor: &Factor,
) -> Result<bool, Error> {
    match factor {
        Factor::Code(c) => check_code(tx, env, tenant, user, c, false).await,
        Factor::Recovery(c) => use_recovery(tx, user, c).await,
    }
}

/// New recovery codes, after proving the second factor.
pub async fn regenerate_recovery_codes(
    tx: &mut Tx,
    env: &Envelope,
    scope: Scope,
    factor: &Factor,
) -> Result<Vec<Secret<String>>, Error> {
    if !status(tx, scope).await?.enabled {
        return Err(Error::new(ErrorKind::Conflict, "Two-step sign-in is off."));
    }
    if !check_factor(tx, env, scope.tenant_id, scope.user_id, factor).await? {
        return Err(wrong_code());
    }
    let codes = new_recovery_codes(tx, scope).await?;
    audit(tx, entry(scope, "auth.mfa.recovery_codes", "success")).await?;
    Ok(codes)
}

/// Turns two-step sign-in off, after proving the second factor. Also drops a pending setup.
pub async fn disable(tx: &mut Tx, env: &Envelope, scope: Scope, factor: &Factor) -> Result<(), Error> {
    if status(tx, scope).await?.enabled
        && !check_factor(tx, env, scope.tenant_id, scope.user_id, factor).await?
    {
        return Err(wrong_code());
    }
    sqlx::query("DELETE FROM user_totp WHERE id = $1")
        .bind(scope.user_id)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    sqlx::query("DELETE FROM user_recovery_codes WHERE user_id = $1")
        .bind(scope.user_id)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    audit(tx, entry(scope, "auth.mfa.disabled", "success")).await?;
    Ok(())
}

/// Operator recovery (CLI, system path): turns two-step sign-in off for an account whose owner lost
/// both the authenticator and the recovery codes. Returns false when the account has none.
pub async fn admin_reset(db: &Db, email: &str) -> Result<bool, Error> {
    let mut tx = db.system().begin().await.map_err(db_err)?;
    let row: Option<(Uuid, Uuid)> = sqlx::query_as("SELECT id, tenant_id FROM users WHERE email = $1")
        .bind(email.trim().to_lowercase())
        .fetch_optional(&mut *tx)
        .await
        .map_err(db_err)?;
    let Some((user, tenant)) = row else {
        return Err(Error::not_found());
    };
    let removed = sqlx::query("DELETE FROM user_totp WHERE id = $1")
        .bind(user)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?
        .rows_affected();
    sqlx::query("DELETE FROM user_recovery_codes WHERE user_id = $1")
        .bind(user)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    sqlx::query("DELETE FROM login_challenges WHERE user_id = $1")
        .bind(user)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    if removed > 0 {
        audit(
            &mut tx,
            AuditEntry {
                tenant_id: Some(tenant),
                actor_type: "system",
                target_type: Some("user"),
                target_id: Some(user.to_string()),
                metadata: serde_json::json!({ "via": "cli" }),
                ..AuditEntry::new("auth.mfa.reset", "success")
            },
        )
        .await?;
    }
    tx.commit().await.map_err(db_err)?;
    Ok(removed > 0)
}

/// Creates a login challenge after a correct password (system path).
pub async fn start_challenge(
    tx: &mut Tx,
    tenant: Uuid,
    user: Uuid,
    kind: SessionKind,
    meta: &SessionMeta,
) -> Result<Secret<String>, Error> {
    let issued = token::issue(CHALLENGE_PREFIX);
    sqlx::query("DELETE FROM login_challenges WHERE expires_at < now()")
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    sqlx::query(
        "INSERT INTO login_challenges (id, tenant_id, user_id, token_hash, session_kind, device_name, expires_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7)",
    )
    .bind(bragnan_core::ids::new_id())
    .bind(tenant)
    .bind(user)
    .bind(&issued.hash)
    .bind(kind.as_str())
    .bind(meta.device_name.as_deref())
    .bind(OffsetDateTime::now_utc() + CHALLENGE_TTL)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(issued.plaintext)
}

fn challenge_refused() -> Error {
    Error::new(
        ErrorKind::Unauthenticated,
        "This sign-in has expired. Enter your email and password again.",
    )
}

/// Completes a login: checks the factor against the challenge and issues the session.
pub async fn complete_login(
    db: &Db,
    env: &Envelope,
    challenge: &str,
    factor: &Factor,
    ttls: session::SessionTtls,
    meta: &SessionMeta,
) -> Result<(IssuedSession, SessionKind), Error> {
    if !challenge.starts_with(CHALLENGE_PREFIX) || challenge.len() > 100 {
        return Err(challenge_refused());
    }
    let mut tx = db.system().begin().await.map_err(db_err)?;
    let row: Option<(Uuid, Uuid, Uuid, String, i32, bool)> = sqlx::query_as(
        "SELECT c.id, c.tenant_id, c.user_id, c.session_kind, c.attempts, u.disabled_at IS NOT NULL
         FROM login_challenges c JOIN users u ON u.id = c.user_id
         WHERE c.token_hash = $1 AND c.consumed_at IS NULL AND c.expires_at > now()
         FOR UPDATE OF c",
    )
    .bind(token::hash_token(challenge))
    .fetch_optional(&mut *tx)
    .await
    .map_err(db_err)?;
    let Some((id, tenant, user, kind, attempts, disabled)) = row else {
        return Err(challenge_refused());
    };
    if disabled || attempts >= MAX_ATTEMPTS {
        return Err(challenge_refused());
    }
    let ok = check_factor(&mut tx, env, tenant, user, factor).await?;
    let scope = Scope {
        tenant_id: tenant,
        user_id: user,
    };
    if !ok {
        sqlx::query("UPDATE login_challenges SET attempts = attempts + 1 WHERE id = $1")
            .bind(id)
            .execute(&mut *tx)
            .await
            .map_err(db_err)?;
        audit(
            &mut tx,
            AuditEntry {
                ip: meta.ip.clone(),
                request_id: meta.request_id.clone(),
                metadata: serde_json::json!({ "factor": factor.label() }),
                ..entry(scope, "auth.second_factor", "failure")
            },
        )
        .await?;
        tx.commit().await.map_err(db_err)?;
        return Err(wrong_code());
    }
    sqlx::query("UPDATE login_challenges SET consumed_at = now() WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    let kind = match kind.as_str() {
        "mobile" => SessionKind::Mobile,
        "extension" => SessionKind::Extension,
        "cli" => SessionKind::Cli,
        _ => SessionKind::Web,
    };
    let issued = session::issue_in(&mut tx, tenant, user, kind, ttls.for_kind(kind), meta).await?;
    audit(
        &mut tx,
        AuditEntry {
            target_type: Some("session"),
            target_id: Some(issued.id.to_string()),
            ip: meta.ip.clone(),
            request_id: meta.request_id.clone(),
            metadata: serde_json::json!({ "kind": kind.as_str(), "second_factor": factor.label() }),
            ..entry(scope, "auth.login", "success")
        },
    )
    .await?;
    tx.commit().await.map_err(db_err)?;
    Ok((issued, kind))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn base32_matches_rfc4648() {
        assert_eq!(base32(b""), "");
        assert_eq!(base32(b"f"), "MY");
        assert_eq!(base32(b"foobar"), "MZXW6YTBOI");
        assert_eq!(
            base32(b"12345678901234567890"),
            "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ"
        );
    }

    #[test]
    fn recovery_codes_normalize() {
        assert_eq!(normalize_recovery(" AbCde-fGhij "), "abcdefghij");
    }
}
