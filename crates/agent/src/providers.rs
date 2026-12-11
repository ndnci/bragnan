//! Configured model providers (table `model_providers`). Personal providers belong to one user;
//! shared ones (owner NULL) are managed by instance administrators and usable by everyone in the
//! tenant. API keys are envelope-encrypted; only a 4-character hint is ever shown again.

use bragnan_core::config::Mode;
use bragnan_core::error::{Error, ErrorKind};
use bragnan_core::ids::new_id;
use bragnan_db::{AuditEntry, Scope, Tx, audit, db_err, sqlx};
use bragnan_providers::{ModelInfo, ProviderConfig, ProviderKind};
use bragnan_vault::{Envelope, Sealed};
use serde::Serialize;
use serde_json::Value;
use time::OffsetDateTime;
use uuid::Uuid;
use zeroize::Zeroizing;

pub const KEY_PURPOSE: &str = "provider.key";

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct ProviderRow {
    pub id: Uuid,
    pub owner_user_id: Option<Uuid>,
    pub kind: String,
    pub label: String,
    pub base_url: Option<String>,
    pub allow_private: bool,
    pub key_hint: Option<String>,
    pub has_key: bool,
    pub default_model: Option<String>,
    pub enabled: bool,
    pub is_default: bool,
    pub models: Option<Value>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub models_fetched_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

const COLUMNS: &str =
    "id, owner_user_id, kind, label, base_url, allow_private, key_hint, ciphertext IS NOT NULL AS has_key,
     default_model, enabled, is_default, models, models_fetched_at, created_at";

#[derive(Debug, Default)]
pub struct NewProvider {
    pub kind: String,
    pub label: Option<String>,
    pub base_url: Option<String>,
    pub api_key: Option<Zeroizing<String>>,
    pub default_model: Option<String>,
    /// Shared with the whole instance (administrators only).
    pub shared: bool,
    /// Allow private/loopback destinations (administrators only, shared providers).
    pub allow_private: bool,
}

#[derive(Debug, Default)]
pub struct ProviderUpdate {
    pub label: Option<String>,
    pub base_url: Option<Option<String>>,
    pub api_key: Option<Zeroizing<String>>,
    pub default_model: Option<Option<String>>,
    pub enabled: Option<bool>,
    pub is_default: Option<bool>,
}

fn key_hint(key: &str) -> String {
    let chars: Vec<char> = key.trim().chars().collect();
    chars[chars.len().saturating_sub(4)..].iter().collect()
}

fn validate_key(key: &str) -> Result<(), Error> {
    let k = key.trim();
    if k.len() < 8 || k.len() > 512 || k.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err(Error::field("api_key", "invalid"));
    }
    Ok(())
}

fn validate_model(model: &str) -> Result<String, Error> {
    let m = model.trim();
    if m.is_empty() || m.len() > 200 || m.chars().any(char::is_control) {
        return Err(Error::field("default_model", "invalid"));
    }
    Ok(m.to_string())
}

fn parse_kind(kind: &str, mode: Mode) -> Result<ProviderKind, Error> {
    let k = ProviderKind::parse(kind).ok_or_else(|| Error::field("kind", "unsupported"))?;
    if k == ProviderKind::Fake && !mode.allows_fake_providers() {
        return Err(Error::field("kind", "unsupported"));
    }
    if k != ProviderKind::Fake
        && !bragnan_core::isolation::real_models_allowed(mode, bragnan_core::isolation::current())
    {
        return Err(Error::field("kind", "dev_vm_only"));
    }
    Ok(k)
}

fn validate_base_url(kind: ProviderKind, url: Option<&str>) -> Result<Option<String>, Error> {
    match url.map(str::trim).filter(|u| !u.is_empty()) {
        None if kind == ProviderKind::OpenaiCompatible => Err(Error::field("base_url", "required")),
        None => Ok(None),
        Some(_) if !kind.custom_base_url() => Err(Error::field("base_url", "not_allowed")),
        Some(u) => {
            let parsed = bragnan_net::validate_url(u).map_err(|_| Error::field("base_url", "invalid"))?;
            if parsed.query().is_some() {
                return Err(Error::field("base_url", "invalid"));
            }
            Ok(Some(parsed.to_string()))
        }
    }
}

async fn is_admin(tx: &mut Tx) -> Result<bool, Error> {
    sqlx::query_scalar("SELECT app_is_instance_admin()")
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)
}

fn audit_entry<'a>(scope: Scope, action: &'a str, id: Uuid, meta: Value) -> AuditEntry<'a> {
    AuditEntry {
        tenant_id: Some(scope.tenant_id),
        actor_type: "user",
        actor_id: Some(scope.user_id),
        target_type: Some("model_provider"),
        target_id: Some(id.to_string()),
        metadata: meta,
        ..AuditEntry::new(action, "success")
    }
}

pub async fn create(
    tx: &mut Tx,
    env: &Envelope,
    scope: Scope,
    mode: Mode,
    new: NewProvider,
) -> Result<ProviderRow, Error> {
    let kind = parse_kind(&new.kind, mode)?;
    let base_url = validate_base_url(kind, new.base_url.as_deref())?;
    if (new.shared || new.allow_private) && !is_admin(tx).await? {
        return Err(Error::forbidden());
    }
    if new.allow_private && !new.shared {
        return Err(Error::field("allow_private", "shared_only"));
    }
    // Ollama's default endpoint is local: it only works when an administrator allows private targets.
    if kind == ProviderKind::Ollama && !new.allow_private && base_url.is_none() {
        return Err(Error::field("base_url", "local_requires_admin"));
    }
    let key = new.api_key.filter(|k| !k.trim().is_empty());
    match &key {
        Some(k) => validate_key(k)?,
        None if kind.requires_key() => return Err(Error::field("api_key", "required")),
        None => {}
    }
    let label = new
        .label
        .map(|l| l.trim().to_string())
        .filter(|l| !l.is_empty())
        .unwrap_or_else(|| kind.label().to_string());
    if label.chars().count() > 80 {
        return Err(Error::field("label", "too_long"));
    }
    let default_model = new.default_model.as_deref().map(validate_model).transpose()?;
    let id = new_id();
    let sealed: Option<Sealed> = key
        .as_ref()
        .map(|k| env.seal(scope.tenant_id, id, KEY_PURPOSE, k.trim().as_bytes()))
        .transpose()?;
    let owner = if new.shared { None } else { Some(scope.user_id) };
    // The first provider a user (or the instance) configures becomes the default.
    let has_default: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM model_providers WHERE is_default AND owner_user_id IS NOT DISTINCT FROM $1)",
    )
    .bind(owner)
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)?;
    let row = sqlx::query_as::<_, ProviderRow>(sqlx::AssertSqlSafe(format!(
        "INSERT INTO model_providers (id, tenant_id, owner_user_id, kind, label, base_url, allow_private,
             key_version, wrapped_dek, ciphertext, key_hint, default_model, is_default, created_by)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14) RETURNING {COLUMNS}"
    )))
    .bind(id)
    .bind(scope.tenant_id)
    .bind(owner)
    .bind(kind.as_str())
    .bind(&label)
    .bind(base_url)
    .bind(new.allow_private)
    .bind(sealed.as_ref().map(|s| s.key_version as i32))
    .bind(sealed.as_ref().map(|s| s.wrapped_dek.clone()))
    .bind(sealed.as_ref().map(|s| s.ciphertext.clone()))
    .bind(key.as_deref().map(|k| key_hint(k)))
    .bind(default_model)
    .bind(!has_default)
    .bind(scope.user_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)?;
    audit(
        tx,
        audit_entry(
            scope,
            "provider.create",
            id,
            serde_json::json!({ "kind": kind.as_str(), "shared": new.shared }),
        ),
    )
    .await?;
    Ok(row)
}

pub async fn list(tx: &mut Tx) -> Result<Vec<ProviderRow>, Error> {
    sqlx::query_as::<_, ProviderRow>(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM model_providers ORDER BY owner_user_id IS NULL, is_default DESC, created_at"
    )))
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

pub async fn get(tx: &mut Tx, id: Uuid) -> Result<ProviderRow, Error> {
    sqlx::query_as::<_, ProviderRow>(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM model_providers WHERE id = $1"
    )))
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?
    .ok_or_else(Error::not_found)
}

/// Updates a provider the caller may edit (own, or shared when administrator — enforced by RLS).
pub async fn update(
    tx: &mut Tx,
    env: &Envelope,
    scope: Scope,
    id: Uuid,
    up: ProviderUpdate,
) -> Result<ProviderRow, Error> {
    let current = get(tx, id).await?;
    let kind = ProviderKind::parse(&current.kind).ok_or_else(Error::not_found)?;
    let label = up.label.map(|l| l.trim().to_string());
    if label
        .as_deref()
        .is_some_and(|l| l.is_empty() || l.chars().count() > 80)
    {
        return Err(Error::field("label", "length"));
    }
    let base_url = up
        .base_url
        .map(|u| validate_base_url(kind, u.as_deref()))
        .transpose()?;
    let default_model = up
        .default_model
        .map(|m| m.as_deref().map(validate_model).transpose())
        .transpose()?;
    let sealed = match &up.api_key {
        Some(k) => {
            validate_key(k)?;
            Some(env.seal(scope.tenant_id, id, KEY_PURPOSE, k.trim().as_bytes())?)
        }
        None => None,
    };
    if up.is_default == Some(true) {
        sqlx::query("UPDATE model_providers SET is_default = false WHERE is_default AND owner_user_id IS NOT DISTINCT FROM $1 AND id <> $2")
            .bind(current.owner_user_id)
            .bind(id)
            .execute(&mut **tx)
            .await
            .map_err(db_err)?;
    }
    let row = sqlx::query_as::<_, ProviderRow>(sqlx::AssertSqlSafe(format!(
        "UPDATE model_providers SET
            label = coalesce($2, label),
            base_url = CASE WHEN $3 THEN $4 ELSE base_url END,
            default_model = CASE WHEN $5 THEN $6 ELSE default_model END,
            enabled = coalesce($7, enabled),
            is_default = coalesce($8, is_default),
            key_version = coalesce($9, key_version),
            wrapped_dek = coalesce($10, wrapped_dek),
            ciphertext = coalesce($11, ciphertext),
            key_hint = coalesce($12, key_hint),
            updated_at = now()
         WHERE id = $1 RETURNING {COLUMNS}"
    )))
    .bind(id)
    .bind(label)
    .bind(base_url.is_some())
    .bind(base_url.flatten())
    .bind(default_model.is_some())
    .bind(default_model.flatten())
    .bind(up.enabled)
    .bind(up.is_default)
    .bind(sealed.as_ref().map(|s| s.key_version as i32))
    .bind(sealed.as_ref().map(|s| s.wrapped_dek.clone()))
    .bind(sealed.as_ref().map(|s| s.ciphertext.clone()))
    .bind(up.api_key.as_deref().map(|k| key_hint(k)))
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?
    .ok_or_else(Error::forbidden)?;
    audit(
        tx,
        audit_entry(
            scope,
            "provider.update",
            id,
            serde_json::json!({ "key_changed": up.api_key.is_some() }),
        ),
    )
    .await?;
    Ok(row)
}

pub async fn delete(tx: &mut Tx, scope: Scope, id: Uuid) -> Result<(), Error> {
    get(tx, id).await?;
    let n = sqlx::query("DELETE FROM model_providers WHERE id = $1")
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?
        .rows_affected();
    if n == 0 {
        return Err(Error::forbidden());
    }
    audit(
        tx,
        audit_entry(scope, "provider.delete", id, serde_json::json!({})),
    )
    .await?;
    Ok(())
}

/// (key_version, wrapped_dek, ciphertext), all NULL when no key is stored.
type SealedKey = (Option<i32>, Option<Vec<u8>>, Option<Vec<u8>>);

/// Decrypts the provider's settings into an adapter configuration.
pub async fn config(
    tx: &mut Tx,
    env: &Envelope,
    scope: Scope,
    id: Uuid,
) -> Result<(ProviderRow, ProviderConfig), Error> {
    let row = get(tx, id).await?;
    let kind = ProviderKind::parse(&row.kind).ok_or_else(Error::not_found)?;
    let sealed: Option<SealedKey> =
        sqlx::query_as("SELECT key_version, wrapped_dek, ciphertext FROM model_providers WHERE id = $1")
            .bind(id)
            .fetch_optional(&mut **tx)
            .await
            .map_err(db_err)?;
    let api_key = match sealed {
        Some((Some(v), Some(dek), Some(ct))) => {
            let plain = env.open(
                scope.tenant_id,
                id,
                KEY_PURPOSE,
                &Sealed {
                    key_version: v as u32,
                    wrapped_dek: dek,
                    ciphertext: ct,
                },
            )?;
            Some(Zeroizing::new(String::from_utf8(plain.to_vec()).map_err(
                |_| Error::new(ErrorKind::Internal, "The provider key could not be decrypted."),
            )?))
        }
        _ => None,
    };
    let cfg = ProviderConfig {
        kind,
        base_url: row.base_url.clone(),
        api_key,
        allow_private: row.allow_private,
    };
    Ok((row, cfg))
}

/// Stores a fetched model list (connectivity test result).
pub async fn store_models(tx: &mut Tx, id: Uuid, models: &[ModelInfo]) -> Result<(), Error> {
    sqlx::query("UPDATE model_providers SET models = $2, models_fetched_at = now() WHERE id = $1")
        .bind(id)
        .bind(serde_json::to_value(models).map_err(Error::internal)?)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    Ok(())
}

/// Picks the provider for a run: the user's default personal provider, else the shared default,
/// else any enabled one. Never silently falls back to a provider the user did not configure.
pub async fn resolve(tx: &mut Tx) -> Result<Option<ProviderRow>, Error> {
    sqlx::query_as::<_, ProviderRow>(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM model_providers WHERE enabled
         ORDER BY owner_user_id IS NULL, is_default DESC, created_at LIMIT 1"
    )))
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hints_and_validation() {
        assert_eq!(key_hint("sk-abcdefgh1234"), "1234");
        assert_eq!(key_hint("ab"), "ab");
        assert!(validate_key("short").is_err());
        assert!(validate_key("has space inside").is_err());
        assert!(validate_key("sk-proj-0123456789").is_ok());
        assert!(validate_base_url(ProviderKind::Openai, Some("https://evil.test")).is_err());
        assert!(validate_base_url(ProviderKind::OpenaiCompatible, None).is_err());
        assert!(
            validate_base_url(ProviderKind::OpenaiCompatible, Some("https://llm.example.com/v1")).is_ok()
        );
        assert!(parse_kind("fake", Mode::Production).is_err());
        assert!(parse_kind("fake", Mode::Demo).is_ok());
    }
}
