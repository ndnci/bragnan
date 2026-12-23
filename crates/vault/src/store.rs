//! Encrypted secret store. All functions run inside a tenant-scoped transaction (RLS enforced):
//! owners have full control, users a secret was shared with can only read and reveal it.
//! Every reveal is audited; plaintext is returned in a zeroizing buffer.

use bragnan_core::error::{Error, ErrorKind};
use bragnan_core::ids::new_id;
use bragnan_db::{AuditEntry, Scope, Tx, audit, db_err, sqlx};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use time::OffsetDateTime;
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::crypto::{Envelope, Sealed};

/// AAD purpose for secret field blobs.
const PURPOSE: &str = "secret.fields";
/// Upper bound for the encrypted JSON document of one secret.
pub const MAX_FIELDS_BYTES: usize = 64 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SecretKind {
    Login,
    ApiKey,
    Note,
    Totp,
    ProviderKey,
    ConnectorToken,
    /// A payment card (ADR-0054).
    Card,
}

impl SecretKind {
    pub fn as_str(self) -> &'static str {
        match self {
            SecretKind::Login => "login",
            SecretKind::ApiKey => "api_key",
            SecretKind::Note => "note",
            SecretKind::Totp => "totp",
            SecretKind::ProviderKey => "provider_key",
            SecretKind::ConnectorToken => "connector_token",
            SecretKind::Card => "card",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "login" => SecretKind::Login,
            "api_key" => SecretKind::ApiKey,
            "note" => SecretKind::Note,
            "totp" => SecretKind::Totp,
            "provider_key" => SecretKind::ProviderKey,
            "connector_token" => SecretKind::ConnectorToken,
            "card" => SecretKind::Card,
            _ => return None,
        })
    }
}

/// Input for a new secret. `fields` is the JSON object to encrypt (e.g. `{"api_key": "..."}`).
pub struct NewSecret {
    pub workspace_id: Uuid,
    pub kind: SecretKind,
    pub name: String,
    pub metadata: Value,
    pub tags: Vec<String>,
    pub fields: Zeroizing<String>,
    pub expires_at: Option<OffsetDateTime>,
    pub rotate_after: Option<OffsetDateTime>,
}

/// Everything about a secret except its encrypted content.
#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct SecretMeta {
    pub id: Uuid,
    pub workspace_id: Uuid,
    pub owner_user_id: Uuid,
    pub kind: String,
    pub name: String,
    pub metadata: Value,
    pub tags: Vec<String>,
    pub key_version: i32,
    #[serde(with = "time::serde::rfc3339::option")]
    pub expires_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub rotate_after: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub last_used_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    pub updated_at: OffsetDateTime,
}

const META_COLUMNS: &str = "id, workspace_id, owner_user_id, kind, name, metadata, tags, key_version,
     expires_at, rotate_after, last_used_at, created_at, updated_at";

fn validate_name(name: &str) -> Result<String, Error> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 200 {
        return Err(Error::field("name", "length"));
    }
    Ok(name.to_string())
}

fn validate_tags(tags: &[String]) -> Result<Vec<String>, Error> {
    if tags.len() > 20 {
        return Err(Error::field("tags", "too_many"));
    }
    let mut out = Vec::with_capacity(tags.len());
    for t in tags {
        let t = t.trim().to_lowercase();
        if t.is_empty() || t.chars().count() > 40 {
            return Err(Error::field("tags", "length"));
        }
        if !out.contains(&t) {
            out.push(t);
        }
    }
    Ok(out)
}

/// Metadata is stored in clear: refuse anything that looks like a credential.
fn validate_metadata(metadata: &Value) -> Result<(), Error> {
    if !metadata.is_object() {
        return Err(Error::field("metadata", "object_required"));
    }
    if serde_json::to_vec(metadata)
        .map(|v| v.len())
        .unwrap_or(usize::MAX)
        > 8 * 1024
    {
        return Err(Error::field("metadata", "too_large"));
    }
    if &bragnan_core::redact::redact_json(metadata) != metadata {
        return Err(Error::field("metadata", "contains_secret"));
    }
    Ok(())
}

fn validate_fields(fields: &str) -> Result<(), Error> {
    if fields.len() > MAX_FIELDS_BYTES {
        return Err(Error::field("fields", "too_large"));
    }
    match serde_json::from_str::<Value>(fields) {
        Ok(Value::Object(map)) if !map.is_empty() => Ok(()),
        _ => Err(Error::field("fields", "object_required")),
    }
}

/// Items read from a password manager (ADR-0048) change there, not in Bragnan; a virtual card
/// (ADR-0079) is made and closed by Bragnan alone.
async fn refuse_linked(tx: &mut Tx, id: Uuid) -> Result<(), Error> {
    let linked: Option<(bool, bool)> = sqlx::query_as(
        "SELECT source_id IS NOT NULL, EXISTS (SELECT 1 FROM issued_cards c WHERE c.secret_id = s.id)
           FROM secrets s WHERE s.id = $1",
    )
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?;
    match linked {
        Some((true, _)) => Err(Error::new(
            ErrorKind::Conflict,
            "This item comes from a password manager: change it there.",
        )),
        Some((_, true)) => Err(Error::new(
            ErrorKind::Conflict,
            "This virtual card closes by itself: close it from Payments.",
        )),
        _ => Ok(()),
    }
}

fn audit_entry<'a>(scope: Scope, action: &'a str, id: Uuid, metadata: Value) -> AuditEntry<'a> {
    AuditEntry {
        tenant_id: Some(scope.tenant_id),
        actor_type: "user",
        actor_id: Some(scope.user_id),
        target_type: Some("secret"),
        target_id: Some(id.to_string()),
        metadata,
        ..AuditEntry::new(action, "success")
    }
}

pub async fn create(tx: &mut Tx, env: &Envelope, scope: Scope, new: NewSecret) -> Result<SecretMeta, Error> {
    let name = validate_name(&new.name)?;
    let tags = validate_tags(&new.tags)?;
    validate_metadata(&new.metadata)?;
    validate_fields(&new.fields)?;
    let id = new_id();
    let sealed = env.seal(scope.tenant_id, id, PURPOSE, new.fields.as_bytes())?;
    let meta = sqlx::query_as::<_, SecretMeta>(sqlx::AssertSqlSafe(format!(
        "INSERT INTO secrets (id, tenant_id, workspace_id, owner_user_id, kind, name, metadata, tags,
                              key_version, wrapped_dek, ciphertext, expires_at, rotate_after)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13)
         RETURNING {META_COLUMNS}"
    )))
    .bind(id)
    .bind(scope.tenant_id)
    .bind(new.workspace_id)
    .bind(scope.user_id)
    .bind(new.kind.as_str())
    .bind(&name)
    .bind(&new.metadata)
    .bind(&tags)
    .bind(sealed.key_version as i32)
    .bind(&sealed.wrapped_dek)
    .bind(&sealed.ciphertext)
    .bind(new.expires_at)
    .bind(new.rotate_after)
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)?;
    audit(
        tx,
        audit_entry(
            scope,
            "vault.create",
            id,
            serde_json::json!({ "kind": new.kind.as_str(), "name": name }),
        ),
    )
    .await?;
    Ok(meta)
}

/// Secrets the caller owns or that were shared with them, optionally filtered by kind.
pub async fn list(tx: &mut Tx, kind: Option<SecretKind>) -> Result<Vec<SecretMeta>, Error> {
    sqlx::query_as::<_, SecretMeta>(sqlx::AssertSqlSafe(format!(
        "SELECT {META_COLUMNS} FROM secrets WHERE ($1::text IS NULL OR kind = $1) ORDER BY name, created_at"
    )))
    .bind(kind.map(SecretKind::as_str))
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

pub async fn get(tx: &mut Tx, id: Uuid) -> Result<SecretMeta, Error> {
    sqlx::query_as::<_, SecretMeta>(sqlx::AssertSqlSafe(format!(
        "SELECT {META_COLUMNS} FROM secrets WHERE id = $1"
    )))
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?
    .ok_or_else(Error::not_found)
}

/// Decrypts a secret's fields. `reason` is recorded in the audit log (e.g. "user.reveal",
/// "provider.call"). Expired secrets are refused.
/// An item read from a password manager has no values here: [`crate::sources::reveal`] reads them.
/// (key_version, wrapped_dek, ciphertext, expires_at, linked)
type SealedRow = (i32, Vec<u8>, Vec<u8>, Option<OffsetDateTime>, bool);

pub async fn reveal(
    tx: &mut Tx,
    env: &Envelope,
    scope: Scope,
    id: Uuid,
    reason: &str,
) -> Result<Zeroizing<String>, Error> {
    let row: Option<SealedRow> =
        sqlx::query_as("SELECT key_version, wrapped_dek, ciphertext, expires_at, source_id IS NOT NULL FROM secrets WHERE id = $1")
            .bind(id)
            .fetch_optional(&mut **tx)
            .await
            .map_err(db_err)?;
    let (version, wrapped_dek, ciphertext, expires_at, linked) = row.ok_or_else(Error::not_found)?;
    if linked {
        return Err(Error::new(
            ErrorKind::Conflict,
            "This item is read from its password manager.",
        ));
    }
    if expires_at.is_some_and(|e| e <= OffsetDateTime::now_utc()) {
        return Err(Error::new(ErrorKind::Conflict, "This secret has expired."));
    }
    let sealed = Sealed {
        key_version: version as u32,
        wrapped_dek,
        ciphertext,
    };
    let plain = env.open(scope.tenant_id, id, PURPOSE, &sealed)?;
    let text = Zeroizing::new(
        String::from_utf8(plain.to_vec())
            .map_err(|_| Error::new(ErrorKind::Internal, "The secret could not be decrypted."))?,
    );
    // Shared readers cannot update the row (RLS): last_used_at is tracked for owners only.
    sqlx::query("UPDATE secrets SET last_used_at = now() WHERE id = $1")
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    audit(
        tx,
        audit_entry(scope, "vault.reveal", id, serde_json::json!({ "reason": reason })),
    )
    .await?;
    Ok(text)
}

/// An item of this kind that the caller owns and that holds exactly these values, to use it rather than
/// make another: the same key twice in a vault is one to forget when it changes. For a login, only at the
/// same site (`url`, as its metadata has it): people use a password in several places. Nothing of the
/// items read leaves this function.
pub async fn same_as(
    tx: &mut Tx,
    env: &Envelope,
    scope: Scope,
    kind: SecretKind,
    fields: &Map<String, Value>,
    url: Option<&str>,
) -> Result<Option<Uuid>, Error> {
    type Row = (Uuid, i32, Vec<u8>, Vec<u8>);
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT id, key_version, wrapped_dek, ciphertext FROM secrets
         WHERE owner_user_id = $1 AND kind = $2 AND source_id IS NULL
           AND (expires_at IS NULL OR expires_at > now())
           AND (kind <> 'login' OR metadata->>'url' = $3)
         ORDER BY created_at LIMIT 200",
    )
    .bind(scope.user_id)
    .bind(kind.as_str())
    .bind(url)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    let wanted = fields.iter().filter(|(k, _)| *k != "notes");
    for (id, version, wrapped_dek, ciphertext) in rows {
        let sealed = Sealed {
            key_version: version as u32,
            wrapped_dek,
            ciphertext,
        };
        // One that cannot be opened is not the one looked for.
        let Ok(plain) = env.open(scope.tenant_id, id, PURPOSE, &sealed) else {
            continue;
        };
        let held: Map<String, Value> = serde_json::from_slice(&plain).unwrap_or_default();
        if wanted.clone().all(|(k, v)| held.get(k) == Some(v)) {
            return Ok(Some(id));
        }
    }
    Ok(None)
}

/// Replaces the encrypted fields (owner only).
pub async fn replace_fields(
    tx: &mut Tx,
    env: &Envelope,
    scope: Scope,
    id: Uuid,
    fields: Zeroizing<String>,
) -> Result<SecretMeta, Error> {
    validate_fields(&fields)?;
    refuse_linked(tx, id).await?;
    let sealed = env.seal(scope.tenant_id, id, PURPOSE, fields.as_bytes())?;
    let meta = sqlx::query_as::<_, SecretMeta>(sqlx::AssertSqlSafe(format!(
        "UPDATE secrets SET key_version = $2, wrapped_dek = $3, ciphertext = $4, updated_at = now()
         WHERE id = $1 AND owner_user_id = $5 RETURNING {META_COLUMNS}"
    )))
    .bind(id)
    .bind(sealed.key_version as i32)
    .bind(&sealed.wrapped_dek)
    .bind(&sealed.ciphertext)
    .bind(scope.user_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?
    .ok_or_else(Error::not_found)?;
    audit(
        tx,
        audit_entry(scope, "vault.update_fields", id, serde_json::json!({})),
    )
    .await?;
    Ok(meta)
}

/// Metadata changes (owner only). `None` keeps the current value.
#[derive(Debug, Default)]
pub struct MetaUpdate {
    pub name: Option<String>,
    pub tags: Option<Vec<String>>,
    pub metadata: Option<Value>,
    pub expires_at: Option<Option<OffsetDateTime>>,
    pub rotate_after: Option<Option<OffsetDateTime>>,
}

pub async fn update_meta(tx: &mut Tx, scope: Scope, id: Uuid, up: MetaUpdate) -> Result<SecretMeta, Error> {
    let name = up.name.as_deref().map(validate_name).transpose()?;
    let tags = up.tags.as_deref().map(validate_tags).transpose()?;
    if let Some(m) = &up.metadata {
        validate_metadata(m)?;
    }
    refuse_linked(tx, id).await?;
    let meta = sqlx::query_as::<_, SecretMeta>(sqlx::AssertSqlSafe(format!(
        "UPDATE secrets SET
            name = coalesce($2, name),
            tags = coalesce($3, tags),
            metadata = coalesce($4, metadata),
            expires_at = CASE WHEN $5 THEN $6 ELSE expires_at END,
            rotate_after = CASE WHEN $7 THEN $8 ELSE rotate_after END,
            updated_at = now()
         WHERE id = $1 AND owner_user_id = $9 RETURNING {META_COLUMNS}"
    )))
    .bind(id)
    .bind(name)
    .bind(tags)
    .bind(up.metadata)
    .bind(up.expires_at.is_some())
    .bind(up.expires_at.flatten())
    .bind(up.rotate_after.is_some())
    .bind(up.rotate_after.flatten())
    .bind(scope.user_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?
    .ok_or_else(Error::not_found)?;
    audit(tx, audit_entry(scope, "vault.update", id, serde_json::json!({}))).await?;
    Ok(meta)
}

pub async fn delete(tx: &mut Tx, scope: Scope, id: Uuid) -> Result<(), Error> {
    refuse_linked(tx, id).await?;
    let n = sqlx::query("DELETE FROM secrets WHERE id = $1 AND owner_user_id = $2")
        .bind(id)
        .bind(scope.user_id)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?
        .rows_affected();
    if n == 0 {
        return Err(Error::not_found());
    }
    audit(tx, audit_entry(scope, "vault.delete", id, serde_json::json!({}))).await?;
    Ok(())
}

/// Shares a secret (read/reveal) with another member of the secret's workspace.
pub async fn share(tx: &mut Tx, scope: Scope, id: Uuid, user_id: Uuid) -> Result<(), Error> {
    if user_id == scope.user_id {
        return Err(Error::field("user_id", "self"));
    }
    // Others could not read it: the password manager's token is the owner's.
    refuse_linked(tx, id).await?;
    let member: Option<(bool,)> = sqlx::query_as(
        "SELECT true FROM secrets s JOIN memberships m ON m.workspace_id = s.workspace_id
         WHERE s.id = $1 AND s.owner_user_id = $2 AND m.user_id = $3",
    )
    .bind(id)
    .bind(scope.user_id)
    .bind(user_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?;
    if member.is_none() {
        return Err(Error::not_found());
    }
    sqlx::query(
        "INSERT INTO secret_shares (secret_id, tenant_id, user_id, granted_by) VALUES ($1, $2, $3, $4)
         ON CONFLICT DO NOTHING",
    )
    .bind(id)
    .bind(scope.tenant_id)
    .bind(user_id)
    .bind(scope.user_id)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    audit(
        tx,
        audit_entry(
            scope,
            "vault.share",
            id,
            serde_json::json!({ "user_id": user_id }),
        ),
    )
    .await?;
    Ok(())
}

pub async fn unshare(tx: &mut Tx, scope: Scope, id: Uuid, user_id: Uuid) -> Result<(), Error> {
    sqlx::query("DELETE FROM secret_shares WHERE secret_id = $1 AND user_id = $2 AND granted_by = $3")
        .bind(id)
        .bind(user_id)
        .bind(scope.user_id)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    audit(
        tx,
        audit_entry(
            scope,
            "vault.unshare",
            id,
            serde_json::json!({ "user_id": user_id }),
        ),
    )
    .await?;
    Ok(())
}
