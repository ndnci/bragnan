//! Passkeys (B-010, ADR-0017): WebAuthn credentials that sign people in without a password.
//!
//! The relying party is the instance's public URL: its host is the RP ID and its origin is the only
//! origin accepted. Registration asks for no attestation (`"none"`): any authenticator the person
//! chooses is accepted, and only its public key is kept. Both ceremonies require user
//! verification (PIN or biometrics), so a passkey sign-in counts as two factors and skips the
//! authenticator-app step. Challenges are single use and expire after 5 minutes.
//!
//! Signatures are checked with aws-lc-rs: ES256 (ECDSA P-256, DER signatures), EdDSA (Ed25519)
//! and RS256 (RSASSA-PKCS1-v1_5).

use aws_lc_rs::digest::{SHA256, digest};
use aws_lc_rs::signature::{
    ECDSA_P256_SHA256_ASN1, ED25519, RSA_PKCS1_2048_8192_SHA256, RsaPublicKeyComponents, UnparsedPublicKey,
};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use bragnan_core::{Error, ErrorKind, token};
use bragnan_db::{AuditEntry, Db, Scope, Tx, audit, db_err};
use ciborium::Value as Cbor;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::session::{self, IssuedSession, SessionKind, SessionMeta};

const CEREMONY_TTL: time::Duration = time::Duration::minutes(5);
const MAX_PASSKEYS: i64 = 20;
const ES256: i64 = -7;
const EDDSA: i64 = -8;
const RS256: i64 = -257;

const FLAG_UP: u8 = 0x01;
const FLAG_UV: u8 = 0x04;
const FLAG_BE: u8 = 0x08;
const FLAG_AT: u8 = 0x40;

/// The relying party: this instance, as people reach it.
#[derive(Debug, Clone)]
pub struct RelyingParty {
    pub id: String,
    pub origin: String,
    pub name: String,
}

impl RelyingParty {
    pub fn from_public_url(public_url: &str) -> Result<Self, Error> {
        let url = url::Url::parse(public_url)
            .map_err(|_| Error::new(ErrorKind::Internal, "The public URL is not valid."))?;
        let id = url
            .host_str()
            .ok_or_else(|| Error::new(ErrorKind::Internal, "The public URL has no host."))?
            .to_owned();
        Ok(Self {
            id,
            origin: url.origin().ascii_serialization(),
            name: "Bragnan".into(),
        })
    }
}

/// What the browser sends back after `navigator.credentials.create()` (Base64url fields).
#[derive(Debug, Deserialize)]
pub struct RegistrationResponse {
    pub id: String,
    pub client_data_json: String,
    pub attestation_object: String,
    #[serde(default)]
    pub transports: Vec<String>,
}

/// What the browser sends back after `navigator.credentials.get()` (Base64url fields).
#[derive(Debug, Deserialize)]
pub struct AssertionResponse {
    pub id: String,
    pub client_data_json: String,
    pub authenticator_data: String,
    pub signature: String,
    pub user_handle: Option<String>,
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct Passkey {
    pub id: Uuid,
    pub name: String,
    pub backup_eligible: bool,
    pub created_at: OffsetDateTime,
    pub last_used_at: Option<OffsetDateTime>,
}

fn rejected() -> Error {
    Error::new(ErrorKind::Unauthenticated, "This passkey could not be used.")
}

fn not_saved() -> Error {
    Error::new(
        ErrorKind::BadRequest,
        "The passkey could not be saved. Try again.",
    )
}

fn b64(s: &str) -> Option<Vec<u8>> {
    URL_SAFE_NO_PAD.decode(s.trim_end_matches('=')).ok()
}

async fn new_challenge(
    db: &Db,
    purpose: &str,
    owner: Option<Scope>,
    kind: SessionKind,
) -> Result<String, Error> {
    let challenge = URL_SAFE_NO_PAD.encode(token::random_bytes::<32>());
    let mut tx = db.system().begin().await.map_err(db_err)?;
    sqlx::query("DELETE FROM webauthn_challenges WHERE expires_at < now() - interval '1 hour'")
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    sqlx::query(
        "INSERT INTO webauthn_challenges (id, challenge_hash, purpose, tenant_id, user_id, session_kind, expires_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7)",
    )
    .bind(bragnan_core::ids::new_id())
    .bind(token::hash_token(&challenge))
    .bind(purpose)
    .bind(owner.map(|s| s.tenant_id))
    .bind(owner.map(|s| s.user_id))
    .bind(kind.as_str())
    .bind(OffsetDateTime::now_utc() + CEREMONY_TTL)
    .execute(&mut *tx)
    .await
    .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    Ok(challenge)
}

/// Consumes the ceremony named in the client data; returns its owner (registration) and kind.
async fn consume(
    tx: &mut Tx,
    challenge: &str,
    purpose: &str,
) -> Result<Option<(Option<Uuid>, String)>, Error> {
    sqlx::query_as(
        "UPDATE webauthn_challenges SET consumed_at = now()
         WHERE challenge_hash = $1 AND purpose = $2 AND consumed_at IS NULL AND expires_at > now()
         RETURNING user_id, session_kind",
    )
    .bind(token::hash_token(challenge))
    .bind(purpose)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)
}

/// Checks `clientDataJSON` and returns the challenge it carries.
fn client_data(rp: &RelyingParty, raw: &[u8], kind: &str) -> Option<String> {
    #[derive(Deserialize)]
    struct ClientData {
        #[serde(rename = "type")]
        type_: String,
        challenge: String,
        origin: String,
        #[serde(rename = "crossOrigin", default)]
        cross_origin: bool,
    }
    let c: ClientData = serde_json::from_slice(raw).ok()?;
    (c.type_ == kind && c.origin == rp.origin && !c.cross_origin).then_some(c.challenge)
}

struct AuthData<'a> {
    flags: u8,
    sign_count: u32,
    /// Attested credential data (registration only): credential id and COSE key bytes.
    credential: Option<(&'a [u8], &'a [u8])>,
}

fn parse_auth_data<'a>(rp: &RelyingParty, data: &'a [u8]) -> Option<AuthData<'a>> {
    if data.len() < 37 || data[..32] != *digest(&SHA256, rp.id.as_bytes()).as_ref() {
        return None;
    }
    let flags = data[32];
    // Both ceremonies require the person to be present and verified.
    if flags & FLAG_UP == 0 || flags & FLAG_UV == 0 {
        return None;
    }
    let sign_count = u32::from_be_bytes([data[33], data[34], data[35], data[36]]);
    let credential = if flags & FLAG_AT != 0 {
        let rest = data.get(37 + 16..)?; // skip the AAGUID
        let len = u16::from_be_bytes([*rest.first()?, *rest.get(1)?]) as usize;
        let id = rest.get(2..2 + len)?;
        let key_start = rest.get(2 + len..)?;
        let mut cursor = key_start;
        let _: Cbor = ciborium::from_reader(&mut cursor).ok()?;
        let key = &key_start[..key_start.len() - cursor.len()];
        Some((id, key))
    } else {
        None
    };
    Some(AuthData {
        flags,
        sign_count,
        credential,
    })
}

fn cose_get(map: &[(Cbor, Cbor)], label: i64) -> Option<&Cbor> {
    map.iter()
        .find(|(k, _)| k.as_integer().and_then(|i| i64::try_from(i).ok()) == Some(label))
        .map(|(_, v)| v)
}

fn cose_int(map: &[(Cbor, Cbor)], label: i64) -> Option<i64> {
    cose_get(map, label)?
        .as_integer()
        .and_then(|i| i64::try_from(i).ok())
}

fn cose_bytes(map: &[(Cbor, Cbor)], label: i64) -> Option<Vec<u8>> {
    cose_get(map, label)?.as_bytes().cloned()
}

/// A supported COSE public key: its algorithm, after checking the parameters make sense.
fn cose_algorithm(key: &[u8]) -> Option<i64> {
    let value: Cbor = ciborium::from_reader(key).ok()?;
    let map = value.as_map()?;
    let alg = cose_int(map, 3)?;
    let ok = match alg {
        ES256 => {
            cose_int(map, 1) == Some(2)
                && cose_int(map, -1) == Some(1)
                && cose_bytes(map, -2).is_some_and(|x| x.len() == 32)
                && cose_bytes(map, -3).is_some_and(|y| y.len() == 32)
        }
        EDDSA => {
            cose_int(map, 1) == Some(1)
                && cose_int(map, -1) == Some(6)
                && cose_bytes(map, -2).is_some_and(|x| x.len() == 32)
        }
        RS256 => {
            cose_int(map, 1) == Some(3)
                && cose_bytes(map, -1).is_some_and(|n| n.len() >= 256)
                && cose_bytes(map, -2).is_some()
        }
        _ => false,
    };
    ok.then_some(alg)
}

fn verify_signature(key: &[u8], alg: i64, message: &[u8], signature: &[u8]) -> bool {
    let Ok(value) = ciborium::from_reader::<Cbor, _>(key) else {
        return false;
    };
    let Some(map) = value.as_map() else {
        return false;
    };
    match alg {
        ES256 => {
            let (Some(x), Some(y)) = (cose_bytes(map, -2), cose_bytes(map, -3)) else {
                return false;
            };
            let mut point = vec![0x04];
            point.extend(x);
            point.extend(y);
            UnparsedPublicKey::new(&ECDSA_P256_SHA256_ASN1, point)
                .verify(message, signature)
                .is_ok()
        }
        EDDSA => cose_bytes(map, -2).is_some_and(|x| {
            UnparsedPublicKey::new(&ED25519, x)
                .verify(message, signature)
                .is_ok()
        }),
        RS256 => {
            let (Some(n), Some(e)) = (cose_bytes(map, -1), cose_bytes(map, -2)) else {
                return false;
            };
            RsaPublicKeyComponents { n, e }
                .verify(&RSA_PKCS1_2048_8192_SHA256, message, signature)
                .is_ok()
        }
        _ => false,
    }
}

/// Options for `navigator.credentials.create()` (binary values in Base64url).
pub async fn registration_options(
    db: &Db,
    rp: &RelyingParty,
    scope: Scope,
    email: &str,
    display_name: &str,
) -> Result<Value, Error> {
    let existing: Vec<Vec<u8>> =
        sqlx::query_scalar("SELECT credential_id FROM user_passkeys WHERE user_id = $1")
            .bind(scope.user_id)
            .fetch_all(db.system())
            .await
            .map_err(db_err)?;
    if existing.len() as i64 >= MAX_PASSKEYS {
        return Err(Error::new(
            ErrorKind::Conflict,
            "You already have the most passkeys allowed.",
        ));
    }
    let challenge = new_challenge(db, "register", Some(scope), SessionKind::Web).await?;
    Ok(json!({
        "challenge": challenge,
        "rp": { "id": rp.id, "name": rp.name },
        "user": {
            "id": URL_SAFE_NO_PAD.encode(scope.user_id.as_bytes()),
            "name": email,
            "displayName": display_name,
        },
        "pubKeyCredParams": [
            { "type": "public-key", "alg": ES256 },
            { "type": "public-key", "alg": EDDSA },
            { "type": "public-key", "alg": RS256 },
        ],
        "timeout": 300_000,
        "attestation": "none",
        "authenticatorSelection": { "residentKey": "required", "requireResidentKey": true, "userVerification": "required" },
        "excludeCredentials": existing.iter().map(|id| json!({ "type": "public-key", "id": URL_SAFE_NO_PAD.encode(id) })).collect::<Vec<_>>(),
    }))
}

/// Saves the passkey the browser created for the signed-in person.
pub async fn register(
    db: &Db,
    rp: &RelyingParty,
    scope: Scope,
    response: &RegistrationResponse,
    name: Option<&str>,
) -> Result<Passkey, Error> {
    let raw_client = b64(&response.client_data_json).ok_or_else(not_saved)?;
    let challenge = client_data(rp, &raw_client, "webauthn.create").ok_or_else(not_saved)?;
    let attestation = b64(&response.attestation_object).ok_or_else(not_saved)?;
    let object: Cbor = ciborium::from_reader(attestation.as_slice()).map_err(|_| not_saved())?;
    let auth_data = object
        .as_map()
        .and_then(|m| m.iter().find(|(k, _)| k.as_text() == Some("authData")))
        .and_then(|(_, v)| v.as_bytes())
        .ok_or_else(not_saved)?;
    let parsed = parse_auth_data(rp, auth_data).ok_or_else(not_saved)?;
    let (credential_id, key) = parsed.credential.ok_or_else(not_saved)?;
    if b64(&response.id).as_deref() != Some(credential_id) {
        return Err(not_saved());
    }
    let algorithm = cose_algorithm(key).ok_or_else(not_saved)?;
    let name = name
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .map(|n| n.chars().take(120).collect::<String>())
        .unwrap_or_else(|| "Passkey".into());
    let transports: Vec<String> = response
        .transports
        .iter()
        .filter(|t| {
            matches!(
                t.as_str(),
                "usb" | "nfc" | "ble" | "internal" | "hybrid" | "smart-card"
            )
        })
        .cloned()
        .collect();

    let mut tx = db.system().begin().await.map_err(db_err)?;
    let Some((Some(owner), _)) = consume(&mut tx, &challenge, "register").await? else {
        return Err(not_saved());
    };
    if owner != scope.user_id {
        return Err(not_saved());
    }
    let id = bragnan_core::ids::new_id();
    let row: Passkey = sqlx::query_as(
        "INSERT INTO user_passkeys (id, tenant_id, user_id, credential_id, public_key, algorithm, sign_count,
                                    transports, name, backup_eligible)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)
         RETURNING id, name, backup_eligible, created_at, last_used_at",
    )
    .bind(id)
    .bind(scope.tenant_id)
    .bind(scope.user_id)
    .bind(credential_id)
    .bind(key)
    .bind(algorithm as i32)
    .bind(i64::from(parsed.sign_count))
    .bind(&transports)
    .bind(&name)
    .bind(parsed.flags & FLAG_BE != 0)
    .fetch_one(&mut *tx)
    .await
    .map_err(db_err)?;
    audit(
        &mut tx,
        AuditEntry {
            tenant_id: Some(scope.tenant_id),
            actor_type: "user",
            actor_id: Some(scope.user_id),
            target_type: Some("passkey"),
            target_id: Some(id.to_string()),
            metadata: json!({ "algorithm": algorithm, "synced": parsed.flags & FLAG_BE != 0 }),
            ..AuditEntry::new("auth.passkey.added", "success")
        },
    )
    .await?;
    tx.commit().await.map_err(db_err)?;
    Ok(row)
}

/// Options for `navigator.credentials.get()`: any passkey of this instance (discoverable).
pub async fn login_options(db: &Db, rp: &RelyingParty, kind: SessionKind) -> Result<Value, Error> {
    let challenge = new_challenge(db, "login", None, kind).await?;
    Ok(json!({
        "challenge": challenge,
        "rpId": rp.id,
        "timeout": 300_000,
        "userVerification": "required",
        "allowCredentials": [],
    }))
}

type PasskeyRow = (Uuid, Uuid, Uuid, Vec<u8>, i32, i64, bool);

/// Signs in with a passkey (system path).
pub async fn login(
    db: &Db,
    rp: &RelyingParty,
    response: &AssertionResponse,
    ttls: session::SessionTtls,
    meta: &SessionMeta,
) -> Result<(IssuedSession, SessionKind), Error> {
    let credential_id = b64(&response.id).ok_or_else(rejected)?;
    let raw_client = b64(&response.client_data_json).ok_or_else(rejected)?;
    let auth_data = b64(&response.authenticator_data).ok_or_else(rejected)?;
    let signature = b64(&response.signature).ok_or_else(rejected)?;
    let challenge = client_data(rp, &raw_client, "webauthn.get").ok_or_else(rejected)?;

    let mut tx = db.system().begin().await.map_err(db_err)?;
    // The challenge is spent whatever happens next.
    let Some((_, kind)) = consume(&mut tx, &challenge, "login").await? else {
        tx.commit().await.map_err(db_err)?;
        return Err(rejected());
    };
    let kind = match kind.as_str() {
        "mobile" => SessionKind::Mobile,
        "extension" => SessionKind::Extension,
        "cli" => SessionKind::Cli,
        _ => SessionKind::Web,
    };
    let row: Option<PasskeyRow> = sqlx::query_as(
        "SELECT p.id, p.tenant_id, p.user_id, p.public_key, p.algorithm, p.sign_count, u.disabled_at IS NOT NULL
         FROM user_passkeys p JOIN users u ON u.id = p.user_id WHERE p.credential_id = $1 FOR UPDATE OF p",
    )
    .bind(&credential_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(db_err)?;
    let fail = |tx: Tx, tenant: Option<Uuid>, user: Option<Uuid>, reason: &'static str| async move {
        let mut tx = tx;
        audit(
            &mut tx,
            AuditEntry {
                tenant_id: tenant,
                actor_type: if user.is_some() { "user" } else { "anonymous" },
                actor_id: user,
                ip: meta.ip.clone(),
                request_id: meta.request_id.clone(),
                metadata: json!({ "reason": reason }),
                ..AuditEntry::new(
                    "auth.passkey.login",
                    if user.is_some() { "denied" } else { "failure" },
                )
            },
        )
        .await?;
        tx.commit().await.map_err(db_err)?;
        Err::<(IssuedSession, SessionKind), Error>(rejected())
    };
    let Some((passkey_id, tenant, user, key, alg, stored_count, disabled)) = row else {
        return fail(tx, None, None, "unknown_credential").await;
    };
    let Some(parsed) = parse_auth_data(rp, &auth_data) else {
        return fail(tx, Some(tenant), Some(user), "authenticator_data").await;
    };
    let mut message = auth_data.clone();
    message.extend_from_slice(digest(&SHA256, &raw_client).as_ref());
    if !verify_signature(&key, i64::from(alg), &message, &signature) {
        return fail(tx, Some(tenant), Some(user), "signature").await;
    }
    if let Some(handle) = &response.user_handle
        && b64(handle).as_deref() != Some(user.as_bytes().as_slice())
    {
        return fail(tx, Some(tenant), Some(user), "user_handle").await;
    }
    // A counter that does not move forward means the key may have been copied.
    let count = i64::from(parsed.sign_count);
    if (count != 0 || stored_count != 0) && count <= stored_count {
        return fail(tx, Some(tenant), Some(user), "sign_count").await;
    }
    if disabled {
        return fail(tx, Some(tenant), Some(user), "disabled").await;
    }
    sqlx::query("UPDATE user_passkeys SET sign_count = $2, last_used_at = now() WHERE id = $1")
        .bind(passkey_id)
        .bind(count)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    let issued = session::issue_in(&mut tx, tenant, user, kind, ttls.for_kind(kind), meta).await?;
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
            metadata: json!({ "passkey": passkey_id, "kind": kind.as_str() }),
            ..AuditEntry::new("auth.passkey.login", "success")
        },
    )
    .await?;
    tx.commit().await.map_err(db_err)?;
    Ok((issued, kind))
}

pub async fn list(tx: &mut Tx, scope: Scope) -> Result<Vec<Passkey>, Error> {
    sqlx::query_as(
        "SELECT id, name, backup_eligible, created_at, last_used_at FROM user_passkeys
         WHERE user_id = $1 ORDER BY created_at",
    )
    .bind(scope.user_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

pub async fn remove(tx: &mut Tx, scope: Scope, id: Uuid) -> Result<(), Error> {
    let n = sqlx::query("DELETE FROM user_passkeys WHERE id = $1")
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
            target_type: Some("passkey"),
            target_id: Some(id.to_string()),
            ..AuditEntry::new("auth.passkey.removed", "success")
        },
    )
    .await
}
