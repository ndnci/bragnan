//! Share links and signed URLs (S-003).
//!
//! - A share link lets anyone holding it download a file's current version until it expires, is
//!   revoked or reaches its download limit. Only the SHA-256 of its token is stored: the token is
//!   shown once.
//! - A signed URL is short-lived (minutes) and names one version of one file. It is issued only
//!   after an access check, so a browser can fetch the bytes without credentials (an `<img>`, a
//!   download started in a new tab). The HMAC key is an instance key sealed by the vault.

use aws_lc_rs::{
    hmac,
    rand::{SecureRandom, SystemRandom},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{Tx, db_err, sqlx};
use bragnan_vault::{Envelope, Sealed};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::Download;

const TOKEN_PREFIX: &str = "bfl_";
pub const MAX_LINK_DAYS: i64 = 90;

fn random(n: usize) -> Result<Zeroizing<Vec<u8>>, Error> {
    let mut raw = Zeroizing::new(vec![0u8; n]);
    SystemRandom::new()
        .fill(raw.as_mut())
        .map_err(|_| Error::new(ErrorKind::Internal, "random generation failed"))?;
    Ok(raw)
}

fn token_hash(token: &str) -> Vec<u8> {
    Sha256::digest(token.as_bytes()).to_vec()
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow, utoipa::ToSchema)]
#[schema(as = FileLink)]
pub struct Link {
    pub id: Uuid,
    pub file_id: Uuid,
    #[serde(with = "time::serde::rfc3339")]
    pub expires_at: OffsetDateTime,
    pub max_downloads: Option<i32>,
    pub downloads: i32,
    pub created_by: Option<Uuid>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339::option")]
    pub revoked_at: Option<OffsetDateTime>,
}

#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
#[schema(as = NewFileLink)]
pub struct NewLink {
    /// 1 to 2160 hours (90 days).
    pub expires_in_hours: i64,
    /// 1 to 10000; unlimited when absent.
    pub max_downloads: Option<i32>,
}

/// A created link and its token (shown once).
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
#[schema(as = CreatedFileLink)]
pub struct Created {
    pub link: Link,
    pub token: String,
}

const LINK_COLUMNS: &str =
    "id, file_id, expires_at, max_downloads, downloads, created_by, created_at, revoked_at";

pub async fn create(tx: &mut Tx, file: Uuid, n: &NewLink, now: OffsetDateTime) -> Result<Created, Error> {
    let f = crate::get(tx, file).await?;
    if !f.can_edit {
        return Err(Error::forbidden());
    }
    if f.deleted_at.is_some() || f.scan_status == crate::ScanStatus::Infected {
        return Err(Error::new(ErrorKind::Conflict, "This file cannot be shared."));
    }
    if !(1..=MAX_LINK_DAYS * 24).contains(&n.expires_in_hours) {
        return Err(Error::field("expires_in_hours", "out_of_range"));
    }
    if let Some(m) = n.max_downloads
        && !(1..=10_000).contains(&m)
    {
        return Err(Error::field("max_downloads", "out_of_range"));
    }
    let token = format!("{TOKEN_PREFIX}{}", B64.encode(random(32)?.as_slice()));
    let id = Uuid::now_v7();
    let link: Link = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "INSERT INTO file_links (id, tenant_id, file_id, token_hash, expires_at, max_downloads, created_by)
         VALUES ($1, app_tenant(), $2, $3, $4, $5, app_user()) RETURNING {LINK_COLUMNS}"
    )))
    .bind(id)
    .bind(file)
    .bind(token_hash(&token))
    .bind(now + Duration::hours(n.expires_in_hours))
    .bind(n.max_downloads)
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(Created { link, token })
}

pub async fn list(tx: &mut Tx, file: Uuid) -> Result<Vec<Link>, Error> {
    crate::get(tx, file).await?;
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {LINK_COLUMNS} FROM file_links WHERE file_id = $1 ORDER BY created_at DESC LIMIT 200"
    )))
    .bind(file)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

pub async fn revoke(tx: &mut Tx, link: Uuid) -> Result<(), Error> {
    let n = sqlx::query("UPDATE file_links SET revoked_at = now() WHERE id = $1 AND revoked_at IS NULL")
        .bind(link)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?
        .rows_affected();
    if n == 0 {
        let exists: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM file_links WHERE id = $1)")
            .bind(link)
            .fetch_one(&mut **tx)
            .await
            .map_err(db_err)?;
        if !exists {
            return Err(Error::not_found());
        }
    }
    Ok(())
}

/// Resolves a public token and counts the download. Unknown, expired, revoked and exhausted links
/// all answer "not found".
pub async fn resolve(pool: &PgPool, token: &str, now: OffsetDateTime) -> Result<Download, Error> {
    if !token.starts_with(TOKEN_PREFIX) || token.len() > 100 {
        return Err(Error::not_found());
    }
    let mut tx = pool.begin().await.map_err(db_err)?;
    let file: Option<Uuid> = sqlx::query_scalar(
        "UPDATE file_links l SET downloads = downloads + 1
         WHERE token_hash = $1 AND revoked_at IS NULL AND expires_at > $2
           AND (max_downloads IS NULL OR downloads < max_downloads)
           -- Whoever made it may still share this way (ADR-0096).
           AND EXISTS (SELECT 1 FROM users u JOIN roles r ON r.id = u.role_id
                        WHERE u.id = l.created_by AND 'share_links' = ANY (r.capabilities))
         RETURNING file_id",
    )
    .bind(token_hash(token))
    .bind(now)
    .fetch_optional(&mut *tx)
    .await
    .map_err(db_err)?;
    let file = file.ok_or_else(Error::not_found)?;
    let d = crate::download_system(&mut *tx, file, None).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(d)
}

// ── Signed URLs ─────────────────────────────────────────────────────────────

const SIGNING_KEY: &str = "files.url_signing";
const SIGNING_PURPOSE: &str = "files.url_signing";
pub const SIGNED_URL_TTL: Duration = Duration::minutes(5);

/// Signs and checks short-lived download URLs.
#[derive(Clone)]
pub struct UrlSigner {
    key: hmac::Key,
}

impl std::fmt::Debug for UrlSigner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("UrlSigner(..)")
    }
}

impl UrlSigner {
    pub fn from_secret(secret: &[u8]) -> Self {
        Self {
            key: hmac::Key::new(hmac::HMAC_SHA256, secret),
        }
    }

    /// Loads the instance signing key, creating it on first use.
    pub async fn load(pool: &PgPool, env: &Envelope) -> Result<Self, Error> {
        type KeyRow = (Uuid, i32, Vec<u8>, Vec<u8>);
        let select = || {
            sqlx::query_as::<_, KeyRow>(
                "SELECT id, key_version, wrapped_dek, ciphertext FROM instance_keys WHERE name = $1",
            )
            .bind(SIGNING_KEY)
            .fetch_optional(pool)
        };
        if select().await.map_err(db_err)?.is_none() {
            let secret = random(32)?;
            let id = Uuid::new_v4();
            let sealed = env.seal(Uuid::nil(), id, SIGNING_PURPOSE, &secret)?;
            sqlx::query(
                "INSERT INTO instance_keys (id, name, key_version, wrapped_dek, ciphertext)
                 VALUES ($1, $2, $3, $4, $5) ON CONFLICT (name) DO NOTHING",
            )
            .bind(id)
            .bind(SIGNING_KEY)
            .bind(sealed.key_version as i32)
            .bind(&sealed.wrapped_dek)
            .bind(&sealed.ciphertext)
            .execute(pool)
            .await
            .map_err(db_err)?;
        }
        let (id, version, wrapped_dek, ciphertext) = select()
            .await
            .map_err(db_err)?
            .ok_or_else(|| Error::new(ErrorKind::Internal, "missing URL signing key"))?;
        let secret = env.open(
            Uuid::nil(),
            id,
            SIGNING_PURPOSE,
            &Sealed {
                key_version: version as u32,
                wrapped_dek,
                ciphertext,
            },
        )?;
        Ok(Self::from_secret(&secret))
    }

    /// Signs a few words for a purpose of its own: what is signed for one is worth nothing for another.
    pub fn sign_words(&self, purpose: &str, words: &str) -> String {
        B64.encode(hmac::sign(&self.key, format!("{purpose}|{words}").as_bytes()).as_ref())
    }

    pub fn signed_words(&self, purpose: &str, words: &str, sig: &str) -> bool {
        B64.decode(sig)
            .is_ok_and(|sig| hmac::verify(&self.key, format!("{purpose}|{words}").as_bytes(), &sig).is_ok())
    }

    fn message(file: Uuid, version: i32, expires: i64, attachment: bool) -> String {
        format!("{file}.{version}.{expires}.{}", u8::from(attachment))
    }

    /// The query string for `GET /api/v1/files/signed/{file}`: `v=…&exp=…&dl=…&sig=…`.
    pub fn sign(&self, file: Uuid, version: i32, attachment: bool, now: OffsetDateTime) -> String {
        let exp = (now + SIGNED_URL_TTL).unix_timestamp();
        let sig = hmac::sign(
            &self.key,
            Self::message(file, version, exp, attachment).as_bytes(),
        );
        format!(
            "v={version}&exp={exp}&dl={}&sig={}",
            u8::from(attachment),
            B64.encode(sig.as_ref())
        )
    }

    /// Constant-time check of a signature that has not expired.
    pub fn verify(
        &self,
        file: Uuid,
        version: i32,
        expires: i64,
        attachment: bool,
        sig: &str,
        now: OffsetDateTime,
    ) -> bool {
        if expires < now.unix_timestamp() || expires > (now + SIGNED_URL_TTL).unix_timestamp() + 60 {
            return false;
        }
        let Ok(sig) = B64.decode(sig) else { return false };
        hmac::verify(
            &self.key,
            Self::message(file, version, expires, attachment).as_bytes(),
            &sig,
        )
        .is_ok()
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn signed_urls_verify_once_and_expire() {
        let s = UrlSigner::from_secret(b"0123456789abcdef0123456789abcdef");
        let now = OffsetDateTime::from_unix_timestamp(1_800_000_000).unwrap();
        let file = Uuid::now_v7();
        let q = s.sign(file, 2, true, now);
        let get = |k: &str| {
            q.split('&')
                .find_map(|p| p.strip_prefix(&format!("{k}=")))
                .unwrap()
                .to_owned()
        };
        let exp: i64 = get("exp").parse().unwrap();
        let sig = get("sig");
        assert!(s.verify(file, 2, exp, true, &sig, now));
        // Another version, file, disposition or an expired time: refused.
        assert!(!s.verify(file, 1, exp, true, &sig, now));
        assert!(!s.verify(Uuid::now_v7(), 2, exp, true, &sig, now));
        assert!(!s.verify(file, 2, exp, false, &sig, now));
        assert!(!s.verify(file, 2, exp, true, &sig, now + Duration::minutes(6)));
        // An expiry pushed far ahead is refused even with a valid MAC.
        let far = (now + Duration::days(1)).unix_timestamp();
        let forged =
            B64.encode(hmac::sign(&s.key, UrlSigner::message(file, 2, far, true).as_bytes()).as_ref());
        assert!(!s.verify(file, 2, far, true, &forged, now));
        // Another key: refused.
        assert!(!UrlSigner::from_secret(b"another").verify(file, 2, exp, true, &sig, now));
    }
}
