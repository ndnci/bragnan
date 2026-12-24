//! Device pairing (B-013) and the instance's identity.
//!
//! - The instance has an Ed25519 identity key, created on first use and sealed with the vault
//!   envelope in `instance_keys` (covered by key rotation). Its public key's SHA-256 is the
//!   instance **fingerprint**.
//! - `GET /.well-known/bragnan` serves a **discovery document** (URL, API base, protocol version,
//!   public key) and an Ed25519 signature over its exact bytes. A device pins the fingerprint when
//!   it pairs; if the instance later moves, the device accepts the new URL only when the document
//!   there is signed by the pinned key, so it is never sent silently to another server.
//! - A signed-in person creates a **pairing**: a one-time code (`bgp_…`, 10 minutes, hashed) shown
//!   as a QR code `bragnan://pair?url=…&code=…&fp=…`. The device checks the fingerprint, then
//!   trades the code once for its own device session (short access token + refresh token).

use aws_lc_rs::signature::{self, Ed25519KeyPair, KeyPair};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use bragnan_core::{Error, ErrorKind, redact::Secret, token};
use bragnan_db::{AuditEntry, Db, Scope, Tx, audit, db_err};
use bragnan_vault::{Envelope, Sealed};
use serde::Serialize;
use sha2::{Digest, Sha256};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::session::{self, IssuedSession, SessionKind, SessionMeta};

const IDENTITY_KEY: &str = "instance.identity";
/// AAD purpose shared by every `instance_keys` row (see `bragnan_vault::rewrap`).
const KEY_PURPOSE: &str = "instance.key";
pub const PROTOCOL: &str = "bragnan/1";
pub const PAIRING_TTL: Duration = Duration::minutes(10);
const CODE_PREFIX: &str = "bgp_";

/// The instance's signing key and its stable id.
pub struct Identity {
    pub instance_id: Uuid,
    key: Ed25519KeyPair,
}

impl Identity {
    pub fn public_key(&self) -> &[u8] {
        self.key.public_key().as_ref()
    }

    /// `SHA256:` + Base64url of the public key's SHA-256: what a device pins.
    pub fn fingerprint(&self) -> String {
        fingerprint_of(self.public_key())
    }

    pub fn sign(&self, message: &[u8]) -> Vec<u8> {
        self.key.sign(message).as_ref().to_vec()
    }
}

pub fn fingerprint_of(public_key: &[u8]) -> String {
    format!("SHA256:{}", B64.encode(Sha256::digest(public_key)))
}

/// Loads the identity key, creating it on first use (system path; concurrent first uses converge).
pub async fn identity(db: &Db, env: &Envelope) -> Result<Identity, Error> {
    type KeyRow = (Uuid, i32, Vec<u8>, Vec<u8>);
    let pool = db.system();
    let select = || {
        sqlx::query_as::<_, KeyRow>(
            "SELECT id, key_version, wrapped_dek, ciphertext FROM instance_keys WHERE name = $1",
        )
        .bind(IDENTITY_KEY)
        .fetch_optional(pool)
    };
    if select().await.map_err(db_err)?.is_none() {
        let rng = aws_lc_rs::rand::SystemRandom::new();
        let pkcs8 = Ed25519KeyPair::generate_pkcs8(&rng)
            .map_err(|_| Error::new(ErrorKind::Internal, "Could not create the instance key."))?;
        let pkcs8 = Zeroizing::new(pkcs8.as_ref().to_vec());
        let public = Ed25519KeyPair::from_pkcs8(&pkcs8)
            .map_err(|_| Error::new(ErrorKind::Internal, "Invalid instance key."))?
            .public_key()
            .as_ref()
            .to_vec();
        let id = Uuid::new_v4();
        let sealed = env.seal(Uuid::nil(), id, KEY_PURPOSE, &pkcs8)?;
        sqlx::query(
            "INSERT INTO instance_keys (id, name, public, key_version, wrapped_dek, ciphertext)
             VALUES ($1, $2, $3, $4, $5, $6) ON CONFLICT (name) DO NOTHING",
        )
        .bind(id)
        .bind(IDENTITY_KEY)
        .bind(public)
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
        .ok_or_else(|| Error::new(ErrorKind::Internal, "Missing instance key."))?;
    let pkcs8 = env.open(
        Uuid::nil(),
        id,
        KEY_PURPOSE,
        &Sealed {
            key_version: version as u32,
            wrapped_dek,
            ciphertext,
        },
    )?;
    let key = Ed25519KeyPair::from_pkcs8(&pkcs8)
        .map_err(|_| Error::new(ErrorKind::Internal, "Invalid instance key."))?;
    Ok(Identity { instance_id: id, key })
}

/// What a device learns about the instance before trusting it.
#[derive(Debug, Clone, Serialize)]
pub struct Discovery {
    pub protocol: &'static str,
    pub instance_id: Uuid,
    /// Public URL of the web app.
    pub url: String,
    /// Base of the HTTP API.
    pub api: String,
    /// Ed25519 public key, Base64url.
    pub public_key: String,
    pub fingerprint: String,
    #[serde(with = "time::serde::rfc3339")]
    pub issued_at: OffsetDateTime,
}

/// The discovery document as the exact JSON string the signature covers, and the Ed25519
/// signature in Base64url.
pub struct SignedDiscovery {
    pub document: String,
    pub signature: String,
}

pub fn discovery(id: &Identity, public_url: &str) -> Result<SignedDiscovery, Error> {
    let url = public_url.trim_end_matches('/').to_owned();
    let doc = Discovery {
        protocol: PROTOCOL,
        instance_id: id.instance_id,
        api: format!("{url}/api/v1"),
        url,
        public_key: B64.encode(id.public_key()),
        fingerprint: id.fingerprint(),
        issued_at: OffsetDateTime::now_utc(),
    };
    let document = serde_json::to_string(&doc).map_err(|_| Error::new(ErrorKind::Internal, "encode"))?;
    let signature = B64.encode(id.sign(document.as_bytes()));
    Ok(SignedDiscovery { document, signature })
}

/// Checks a discovery document against a pinned fingerprint (what a device does; used in tests and
/// by the Rust CLI client).
pub fn verify_discovery(
    document: &str,
    signature_b64: &str,
    pinned_fingerprint: &str,
) -> Result<Discovery, Error> {
    let refused = || {
        Error::new(
            ErrorKind::Forbidden,
            "This server could not prove it is the paired instance.",
        )
    };
    #[derive(serde::Deserialize)]
    struct Doc {
        protocol: String,
        instance_id: Uuid,
        url: String,
        api: String,
        public_key: String,
        fingerprint: String,
        #[serde(with = "time::serde::rfc3339")]
        issued_at: OffsetDateTime,
    }
    let doc: Doc = serde_json::from_str(document).map_err(|_| refused())?;
    let public = B64.decode(&doc.public_key).map_err(|_| refused())?;
    if doc.protocol != PROTOCOL
        || fingerprint_of(&public) != pinned_fingerprint
        || doc.fingerprint != pinned_fingerprint
    {
        return Err(refused());
    }
    let sig = B64.decode(signature_b64).map_err(|_| refused())?;
    signature::UnparsedPublicKey::new(&signature::ED25519, &public)
        .verify(document.as_bytes(), &sig)
        .map_err(|_| refused())?;
    Ok(Discovery {
        protocol: PROTOCOL,
        instance_id: doc.instance_id,
        url: doc.url,
        api: doc.api,
        public_key: doc.public_key,
        fingerprint: doc.fingerprint,
        issued_at: doc.issued_at,
    })
}

/// A pairing as listed in Settings (never its code).
#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct Pairing {
    pub id: Uuid,
    pub kind: String,
    pub label: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    pub expires_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339::option")]
    pub consumed_at: Option<OffsetDateTime>,
    pub session_id: Option<Uuid>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

pub struct NewPairing {
    pub pairing: Pairing,
    pub code: Secret<String>,
    /// `bragnan://pair?url=…&code=…&fp=…`
    pub link: Secret<String>,
    pub fingerprint: String,
}

fn encode(s: &str) -> String {
    url::form_urlencoded::byte_serialize(s.as_bytes()).collect()
}

/// Creates a one-time pairing for a new device of the signed-in person.
pub async fn create(
    tx: &mut Tx,
    scope: Scope,
    identity: &Identity,
    public_url: &str,
    kind: SessionKind,
    label: Option<&str>,
    challenge: Option<&str>,
) -> Result<NewPairing, Error> {
    if kind == SessionKind::Web {
        return Err(Error::field("kind", "invalid"));
    }
    let label = label.map(str::trim).filter(|l| !l.is_empty());
    if label.is_some_and(|l| l.chars().count() > 120) {
        return Err(Error::field("label", "too_long"));
    }
    let challenge = challenge.map(read_challenge).transpose()?;
    // Pending codes are few: a person cannot pile them up.
    let pending: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM device_pairings WHERE user_id = $1 AND consumed_at IS NULL AND expires_at > now()",
    )
    .bind(scope.user_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)?;
    if pending >= 5 {
        return Err(Error::new(
            ErrorKind::Conflict,
            "Too many pairing codes are waiting. Cancel one or let them expire.",
        ));
    }
    let issued = token::issue(CODE_PREFIX);
    let pairing: Pairing = sqlx::query_as(
        "INSERT INTO device_pairings (id, tenant_id, user_id, code_hash, kind, label, expires_at, challenge)
         VALUES ($1, $2, $3, $4, $5::session_kind, $6, $7, $8)
         RETURNING id, kind::text AS kind, label, expires_at, consumed_at, session_id, created_at",
    )
    .bind(bragnan_core::ids::new_id())
    .bind(scope.tenant_id)
    .bind(scope.user_id)
    .bind(&issued.hash)
    .bind(kind.as_str())
    .bind(label)
    .bind(OffsetDateTime::now_utc() + PAIRING_TTL)
    .bind(challenge)
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)?;
    audit(
        tx,
        AuditEntry {
            tenant_id: Some(scope.tenant_id),
            actor_type: "user",
            actor_id: Some(scope.user_id),
            target_type: Some("pairing"),
            target_id: Some(pairing.id.to_string()),
            metadata: serde_json::json!({ "kind": kind.as_str() }),
            ..AuditEntry::new("auth.pairing.created", "success")
        },
    )
    .await?;
    let fingerprint = identity.fingerprint();
    let link = Secret::new(format!(
        "bragnan://pair?url={}&code={}&fp={}",
        encode(public_url.trim_end_matches('/')),
        encode(issued.plaintext.expose()),
        encode(&fingerprint)
    ));
    Ok(NewPairing {
        pairing,
        code: issued.plaintext,
        link,
        fingerprint,
    })
}

/// Recent pairings of the signed-in person (pending and used in the last day).
pub async fn list(tx: &mut Tx, scope: Scope) -> Result<Vec<Pairing>, Error> {
    sqlx::query_as(
        "SELECT id, kind::text AS kind, label, expires_at, consumed_at, session_id, created_at
         FROM device_pairings
         WHERE user_id = $1 AND (expires_at > now() OR consumed_at > now() - interval '1 day')
         ORDER BY created_at DESC LIMIT 20",
    )
    .bind(scope.user_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

pub async fn get(tx: &mut Tx, scope: Scope, id: Uuid) -> Result<Pairing, Error> {
    sqlx::query_as(
        "SELECT id, kind::text AS kind, label, expires_at, consumed_at, session_id, created_at
         FROM device_pairings WHERE id = $1 AND user_id = $2",
    )
    .bind(id)
    .bind(scope.user_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?
    .ok_or_else(Error::not_found)
}

/// Cancels a pending pairing (its code stops working).
pub async fn cancel(tx: &mut Tx, scope: Scope, id: Uuid) -> Result<bool, Error> {
    Ok(
        sqlx::query("DELETE FROM device_pairings WHERE id = $1 AND user_id = $2 AND consumed_at IS NULL")
            .bind(id)
            .bind(scope.user_id)
            .execute(&mut **tx)
            .await
            .map_err(db_err)?
            .rows_affected()
            == 1,
    )
}

fn code_refused() -> Error {
    Error::new(
        ErrorKind::Unauthenticated,
        "This pairing code is not valid any more. Create a new one in My Bragnan → Devices.",
    )
}

/// The SHA-256 of the secret of the program that asks for the pairing, in base64url: its code is then of no
/// use to a program that only saw the link go by.
fn read_challenge(text: &str) -> Result<Vec<u8>, Error> {
    B64.decode(text)
        .ok()
        .filter(|hash| hash.len() == 32)
        .ok_or_else(|| Error::field("challenge", "invalid"))
}

/// The device side: trades a pairing code, once, for a device session (system path). `verifier`: the secret
/// of the program that asked for it, when it gave its hash.
pub async fn redeem(
    db: &Db,
    code: &str,
    verifier: Option<&str>,
    device_name: Option<&str>,
    device_ttl: Duration,
    meta: &SessionMeta,
) -> Result<(IssuedSession, SessionKind), Error> {
    let code = code.trim();
    if !code.starts_with(CODE_PREFIX) || code.len() > 100 {
        return Err(code_refused());
    }
    let mut tx = db.system().begin().await.map_err(db_err)?;
    let row: Option<(Uuid, Uuid, Uuid, String, Option<String>)> = sqlx::query_as(
        "UPDATE device_pairings p SET consumed_at = now()
         FROM users u
         WHERE p.code_hash = $1 AND p.consumed_at IS NULL AND p.expires_at > now()
           AND (p.challenge IS NULL OR p.challenge = $2)
           AND u.id = p.user_id AND u.disabled_at IS NULL
         RETURNING p.id, p.tenant_id, p.user_id, p.kind::text, p.label",
    )
    .bind(token::hash_token(code))
    .bind(verifier.filter(|v| v.len() <= 200).map(token::hash_token))
    .fetch_optional(&mut *tx)
    .await
    .map_err(db_err)?;
    let Some((pairing_id, tenant, user, kind, label)) = row else {
        return Err(code_refused());
    };
    let kind = match kind.as_str() {
        "mobile" => SessionKind::Mobile,
        "extension" => SessionKind::Extension,
        "desktop" => SessionKind::Desktop,
        "computer" => SessionKind::Computer,
        _ => SessionKind::Cli,
    };
    let name = device_name
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .map(str::to_owned)
        .or(label);
    let meta = SessionMeta {
        device_name: name,
        ..meta.clone()
    };
    let issued = session::issue_in(&mut tx, tenant, user, kind, device_ttl, &meta).await?;
    sqlx::query("UPDATE device_pairings SET session_id = $2 WHERE id = $1")
        .bind(pairing_id)
        .bind(issued.id)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    audit(
        &mut tx,
        AuditEntry {
            tenant_id: Some(tenant),
            actor_type: "user",
            actor_id: Some(user),
            target_type: Some("session"),
            target_id: Some(issued.id.to_string()),
            ip: meta.ip.clone(),
            request_id: meta.request_id.clone(),
            metadata: serde_json::json!({ "kind": kind.as_str(), "pairing_id": pairing_id }),
            ..AuditEntry::new("auth.pairing.redeemed", "success")
        },
    )
    .await?;
    tx.commit().await.map_err(db_err)?;
    Ok((issued, kind))
}
