//! Password managers connected to the vault (ADR-0048): 1Password Connect first.
//!
//! A source is read-only and limited to the vaults the person chose (a vault made for Bragnan,
//! never the whole account). Bragnan keeps, for each of their items, only what it shows and
//! searches: the name, the site, the kind and whether it has a one-time code. Values are read from
//! the password manager each time something uses them (the agent's broker, a person revealing
//! one), never stored, and every read is audited. When the password manager does not answer, the
//! item cannot be used: there is no copy to fall back on.
//!
//! The access token is a vault item of kind `connector_token`: encrypted like any secret, rewrapped
//! with the master key, never handed to the agent.

use std::sync::RwLock;

use bragnan_core::error::{Error, ErrorKind};
use bragnan_core::ids::new_id;
use bragnan_db::{AuditEntry, Scope, Tx, audit, db_err, sqlx};
use futures_util::{StreamExt, TryStreamExt};
use serde::Serialize;
use serde_json::{Map, Value};
use time::OffsetDateTime;
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::crypto::Envelope;
use crate::items;
use crate::live::{self, MAX_ITEM, TIMEOUT};
use crate::store::{self, NewSecret, SecretKind};
use crate::transfer::{self, Candidate, MAX_ITEMS};
use crate::wipe;

/// AAD purpose of an item's sealed reference (the same as other items: the row's content).
const PURPOSE: &str = "secret.fields";
const KIND: &str = "1password_connect";
/// Items read at the same time while listing a source.
const PARALLEL: usize = 8;
/// Vaults one source may read.
pub const MAX_VAULTS: usize = 20;

static PRIVATE: RwLock<Vec<String>> = RwLock::new(Vec::new());

/// Origins on private networks an administrator allowed (`BRAGNAN_VAULT_IMPORT_PRIVATE`), set at
/// startup by the API and the worker from their configuration. Without them, only public
/// addresses are reached.
pub fn allow_private_origins(origins: Vec<String>) {
    if let Ok(mut p) = PRIVATE.write() {
        *p = origins;
    }
}

fn private_origins() -> Vec<String> {
    PRIVATE.read().map(|p| p.clone()).unwrap_or_default()
}

fn unreachable() -> Error {
    Error::new(
        ErrorKind::Unavailable,
        "The password manager this item comes from did not answer.",
    )
}

// ── Reading a source ────────────────────────────────────────────────────────

/// Where a source is and how to sign in to it.
pub struct Connection<'a> {
    pub url: &'a str,
    pub token: &'a str,
}

struct Client {
    http: bragnan_net::reqwest::Client,
    base: bragnan_net::Url,
}

impl Client {
    async fn new(c: &Connection<'_>) -> Result<Self, Error> {
        let (base, policy) = live::endpoint(c.url, &private_origins())?;
        let http = bragnan_net::client_for(&base, policy, TIMEOUT)
            .await
            .map_err(live::net_error)?;
        Ok(Self { http, base })
    }

    async fn get(&self, path: &str, token: &str, max: usize) -> Result<Value, Error> {
        let url = self.base.join(path).map_err(|_| Error::field("url", "invalid"))?;
        let body = live::get(&self.http, url, Some(token), max).await?;
        live::json(&body)
    }
}

/// A vault of the password manager, to choose the ones Bragnan reads.
#[derive(Debug, Clone, Serialize)]
pub struct RemoteVault {
    pub id: String,
    pub name: String,
}

/// The vaults the token can read.
pub async fn vaults(c: &Connection<'_>) -> Result<Vec<RemoteVault>, Error> {
    let client = Client::new(c).await?;
    let list = client.get("v1/vaults", c.token, transfer::MAX_FILE).await?;
    list.as_array()
        .into_iter()
        .flatten()
        .map(|v| {
            Ok(RemoteVault {
                id: live::safe_id(v)?,
                name: v
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .chars()
                    .take(100)
                    .collect(),
            })
        })
        .collect()
}

/// What Bragnan keeps of a source's item: never a value.
#[derive(Debug, Clone, PartialEq)]
pub struct Listed {
    /// `vault_id/item_id`.
    pub reference: String,
    pub kind: SecretKind,
    pub name: String,
    pub url: Option<String>,
    pub two_factor: bool,
    /// A card's brand and last four digits (ADR-0054).
    pub card: Option<Value>,
    /// The names of the fields it has besides those of its kind (ADR-0273).
    pub extra: Option<Value>,
    pub tags: Vec<String>,
}

fn listed(reference: String, c: &Candidate) -> Listed {
    let key = match c.kind {
        SecretKind::Login => "totp",
        SecretKind::Totp => "secret",
        _ => "",
    };
    let two_factor = c
        .fields
        .get(key)
        .and_then(Value::as_str)
        .is_some_and(|s| !s.trim().is_empty());
    Listed {
        reference,
        kind: c.kind,
        name: c.name.clone(),
        url: c.url.clone(),
        two_factor,
        card: (c.kind == SecretKind::Card)
            .then(|| crate::cards::summary(&c.fields))
            .flatten(),
        extra: crate::extra::names(&c.fields),
        tags: c.tags.clone(),
    }
}

/// Every item of the chosen vaults that the vault keeps (logins, API credentials, notes). Each item
/// is read whole to know what it is, then only its description is kept.
pub async fn list(c: &Connection<'_>, vault_ids: &[String]) -> Result<Vec<Listed>, Error> {
    let client = Client::new(c).await?;
    let names: Vec<RemoteVault> = vaults(c).await?;
    let mut out = Vec::new();
    for vault in vault_ids {
        let Some(name) = names.iter().find(|v| &v.id == vault).map(|v| v.name.clone()) else {
            // A vault the token no longer reads: its items go away with this sync.
            continue;
        };
        let summaries = client
            .get(&format!("v1/vaults/{vault}/items"), c.token, transfer::MAX_FILE)
            .await?;
        let ids: Vec<String> = summaries
            .as_array()
            .into_iter()
            .flatten()
            .map(live::safe_id)
            .collect::<Result<_, _>>()?;
        if out.len() + ids.len() > MAX_ITEMS {
            return Err(Error::field("url", "too_many"));
        }
        let found: Vec<Option<Listed>> = futures_util::stream::iter(ids)
            .map(|id| {
                let (client, name) = (&client, &name);
                async move {
                    let mut item = client
                        .get(&format!("v1/vaults/{vault}/items/{id}"), c.token, MAX_ITEM)
                        .await?;
                    let found = transfer::one_password_connect_item(name, &item)
                        .map(|cand| listed(format!("{vault}/{id}"), &cand));
                    wipe(&mut item);
                    Ok::<_, Error>(found)
                }
            })
            .buffer_unordered(PARALLEL)
            .try_collect()
            .await?;
        out.extend(found.into_iter().flatten());
    }
    out.sort_by(|a, b| a.reference.cmp(&b.reference));
    Ok(out)
}

/// The values of one item, read now.
pub async fn fetch(c: &Connection<'_>, reference: &str) -> Result<Candidate, Error> {
    let (vault, id) = split(reference).ok_or_else(Error::not_found)?;
    let client = Client::new(c).await?;
    let mut item = client
        .get(&format!("v1/vaults/{vault}/items/{id}"), c.token, MAX_ITEM)
        .await?;
    let found = transfer::one_password_connect_item("", &item);
    wipe(&mut item);
    found.ok_or_else(Error::not_found)
}

/// `vault_id/item_id`, both plain identifiers (they go into request paths).
fn split(reference: &str) -> Option<(&str, &str)> {
    let (vault, id) = reference.split_once('/')?;
    let plain =
        |s: &str| !s.is_empty() && s.len() <= 64 && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
    (plain(vault) && plain(id)).then_some((vault, id))
}

// ── Sources in the database ─────────────────────────────────────────────────

/// A connected password manager, as listed (never its token).
#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct VaultSource {
    pub id: Uuid,
    pub workspace_id: Uuid,
    pub kind: String,
    pub name: String,
    pub url: String,
    pub vault_ids: Vec<String>,
    pub items: i32,
    #[serde(with = "time::serde::rfc3339::option")]
    pub synced_at: Option<OffsetDateTime>,
    pub error: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    #[serde(skip)]
    pub token_secret_id: Uuid,
}

const COLUMNS: &str =
    "id, workspace_id, kind, name, url, vault_ids, items, synced_at, error, created_at, token_secret_id";

pub async fn list_sources(tx: &mut Tx) -> Result<Vec<VaultSource>, Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM vault_sources ORDER BY lower(name), created_at"
    )))
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

pub async fn get_source(tx: &mut Tx, id: Uuid) -> Result<VaultSource, Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM vault_sources WHERE id = $1"
    )))
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?
    .ok_or_else(Error::not_found)
}

pub struct NewSource {
    pub workspace_id: Uuid,
    pub name: String,
    pub url: String,
    pub token: Zeroizing<String>,
    pub vault_ids: Vec<String>,
}

fn entry<'a>(scope: Scope, action: &'a str, id: Uuid, metadata: Value) -> AuditEntry<'a> {
    AuditEntry {
        tenant_id: Some(scope.tenant_id),
        actor_type: "user",
        actor_id: Some(scope.user_id),
        target_type: Some("vault_source"),
        target_id: Some(id.to_string()),
        metadata,
        ..AuditEntry::new(action, "success")
    }
}

/// Saves a source and its token. The caller checked that the token reads those vaults.
pub async fn create(tx: &mut Tx, env: &Envelope, scope: Scope, new: NewSource) -> Result<VaultSource, Error> {
    let name = new.name.trim().to_owned();
    if name.is_empty() || name.chars().count() > 100 {
        return Err(Error::field("name", "length"));
    }
    if new.vault_ids.is_empty() || new.vault_ids.len() > MAX_VAULTS {
        return Err(Error::field("vault_ids", "length"));
    }
    if new.vault_ids.iter().any(|v| split(&format!("{v}/x")).is_none()) {
        return Err(Error::field("vault_ids", "invalid"));
    }
    // The address as it will be read again, so that what was checked is what is saved.
    let (url, _) = live::endpoint(&new.url, &private_origins())?;
    let token = new.token.trim();
    if token.is_empty() || token.len() > 8 * 1024 {
        return Err(Error::field("token", "required"));
    }
    let fields = Zeroizing::new(serde_json::json!({ "token": token }).to_string());
    let secret = store::create(
        tx,
        env,
        scope,
        NewSecret {
            workspace_id: new.workspace_id,
            kind: SecretKind::ConnectorToken,
            name: format!("1Password Connect: {name}").chars().take(200).collect(),
            metadata: serde_json::json!({ "source": KIND }),
            tags: vec![],
            fields,
            expires_at: None,
            rotate_after: None,
        },
    )
    .await?;
    let id = new_id();
    let source: VaultSource = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "INSERT INTO vault_sources (id, tenant_id, workspace_id, owner_user_id, kind, name, url, vault_ids, token_secret_id)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9) RETURNING {COLUMNS}"
    )))
    .bind(id)
    .bind(scope.tenant_id)
    .bind(new.workspace_id)
    .bind(scope.user_id)
    .bind(KIND)
    .bind(&name)
    .bind(url.as_str())
    .bind(&new.vault_ids)
    .bind(secret.id)
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)?;
    audit(
        tx,
        entry(
            scope,
            "vault.source_connect",
            id,
            serde_json::json!({ "kind": KIND, "vaults": new.vault_ids.len() }),
        ),
    )
    .await?;
    Ok(source)
}

/// Removes a source, its token and the items read from it.
pub async fn delete(tx: &mut Tx, scope: Scope, id: Uuid) -> Result<(), Error> {
    let source = get_source(tx, id).await?;
    // The token's deletion removes the source, which removes its items.
    store::delete(tx, scope, source.token_secret_id).await?;
    audit(
        tx,
        entry(scope, "vault.source_disconnect", id, serde_json::json!({})),
    )
    .await?;
    Ok(())
}

/// The source's token, for one read.
pub async fn token(
    tx: &mut Tx,
    env: &Envelope,
    scope: Scope,
    source: &VaultSource,
) -> Result<Zeroizing<String>, Error> {
    let plain = store::reveal(tx, env, scope, source.token_secret_id, "vault_source.read").await?;
    let fields: Value =
        serde_json::from_str(&plain).map_err(|_| Error::new(ErrorKind::Internal, "Unreadable token."))?;
    let token = Zeroizing::new(
        fields
            .get("token")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
    );
    let mut fields = fields;
    wipe(&mut fields);
    Ok(token)
}

/// Records what a sync found: new items are added, changed ones updated, the others removed.
pub async fn apply(
    tx: &mut Tx,
    env: &Envelope,
    scope: Scope,
    source: &VaultSource,
    found: &[Listed],
) -> Result<usize, Error> {
    let mut kept: Vec<String> = Vec::with_capacity(found.len());
    for item in found {
        let mut metadata = items::metadata(item.url.as_deref(), item.two_factor)
            .unwrap_or_else(|_| Value::Object(Map::new()));
        if let Value::Object(m) = &mut metadata {
            for (key, shown) in [("card", &item.card), (crate::extra::KEY, &item.extra)] {
                if let Some(shown) = shown {
                    m.insert(key.into(), shown.clone());
                }
            }
        }
        let name: String = item.name.trim().chars().take(200).collect();
        let name = if name.is_empty() { "Item".to_owned() } else { name };
        let tags: Vec<String> = item
            .tags
            .iter()
            .map(|t| t.trim().to_lowercase())
            .filter(|t| !t.is_empty() && t.chars().count() <= 40)
            .take(20)
            .collect();
        let updated = sqlx::query(
            "UPDATE secrets SET kind = $3, name = $4, metadata = $5, tags = $6, updated_at = now()
             WHERE source_id = $1 AND source_ref = $2
               AND (kind, name, metadata, tags) IS DISTINCT FROM ($3, $4, $5, $6)",
        )
        .bind(source.id)
        .bind(&item.reference)
        .bind(item.kind.as_str())
        .bind(&name)
        .bind(&metadata)
        .bind(&tags)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?
        .rows_affected();
        let exists: bool = updated > 0
            || sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM secrets WHERE source_id = $1 AND source_ref = $2)",
            )
            .bind(source.id)
            .bind(&item.reference)
            .fetch_one(&mut **tx)
            .await
            .map_err(db_err)?;
        if !exists {
            let id = new_id();
            // The sealed content is only the reference: values stay in the password manager.
            let reference = serde_json::json!({ "source_ref": item.reference }).to_string();
            let sealed = env.seal(scope.tenant_id, id, PURPOSE, reference.as_bytes())?;
            sqlx::query(
                "INSERT INTO secrets (id, tenant_id, workspace_id, owner_user_id, kind, name, metadata, tags,
                                      key_version, wrapped_dek, ciphertext, source_id, source_ref)
                 VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13)",
            )
            .bind(id)
            .bind(scope.tenant_id)
            .bind(source.workspace_id)
            .bind(scope.user_id)
            .bind(item.kind.as_str())
            .bind(&name)
            .bind(&metadata)
            .bind(&tags)
            .bind(sealed.key_version as i32)
            .bind(&sealed.wrapped_dek)
            .bind(&sealed.ciphertext)
            .bind(source.id)
            .bind(&item.reference)
            .execute(&mut **tx)
            .await
            .map_err(db_err)?;
        }
        kept.push(item.reference.clone());
    }
    sqlx::query("DELETE FROM secrets WHERE source_id = $1 AND NOT (source_ref = ANY ($2))")
        .bind(source.id)
        .bind(&kept)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    sqlx::query("UPDATE vault_sources SET items = $2, synced_at = now(), error = NULL WHERE id = $1")
        .bind(source.id)
        .bind(kept.len() as i32)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    Ok(kept.len())
}

/// Records that a sync failed, with the error's code (`unreachable`, `unauthorized`...).
pub async fn failed(tx: &mut Tx, source: Uuid, error: &Error) -> Result<(), Error> {
    let code = error
        .fields
        .first()
        .map(|f| f.code.clone())
        .unwrap_or_else(|| "unreachable".to_owned());
    sqlx::query("UPDATE vault_sources SET error = $2 WHERE id = $1")
        .bind(source)
        .bind(code)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    Ok(())
}

/// Reads a source again and records what it holds now. The token is read in its own short
/// transaction so that none stays open while the password manager answers.
pub async fn sync(db: &bragnan_db::Db, env: &Envelope, scope: Scope, id: Uuid) -> Result<VaultSource, Error> {
    let mut tx = db.scoped(scope).await?;
    let source = get_source(&mut tx, id).await?;
    let token = token(&mut tx, env, scope, &source).await?;
    tx.commit().await.map_err(db_err)?;
    let read = list(
        &Connection {
            url: &source.url,
            token: &token,
        },
        &source.vault_ids,
    )
    .await;
    let mut tx = db.scoped(scope).await?;
    match read {
        Ok(found) => {
            apply(&mut tx, env, scope, &source, &found).await?;
        }
        Err(e) => failed(&mut tx, source.id, &e).await?,
    }
    let source = get_source(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(source)
}

// ── Values ──────────────────────────────────────────────────────────────────

/// The decrypted fields of an item, as JSON: from the vault for an item saved in Bragnan, from its
/// password manager, read now, for one that comes from a source; from its card issuer for a virtual
/// card. `reason` is audited.
pub async fn reveal(
    tx: &mut Tx,
    env: &Envelope,
    scope: Scope,
    id: Uuid,
    reason: &str,
) -> Result<Zeroizing<String>, Error> {
    // A virtual card's number is read from its issuer, never kept (ADR-0079).
    if let Some(issued) = crate::issued::reveal(tx, env, scope, id, reason).await? {
        return Ok(issued);
    }
    let row: Option<(Option<Uuid>, Option<String>)> =
        sqlx::query_as("SELECT source_id, source_ref FROM secrets WHERE id = $1")
            .bind(id)
            .fetch_optional(&mut **tx)
            .await
            .map_err(db_err)?;
    let (Some(source_id), Some(reference)) = row.ok_or_else(Error::not_found)? else {
        return store::reveal(tx, env, scope, id, reason).await;
    };
    let source = get_source(tx, source_id).await?;
    let token = token(tx, env, scope, &source).await?;
    let item = fetch(
        &Connection {
            url: &source.url,
            token: &token,
        },
        &reference,
    )
    .await
    .map_err(|e| {
        if e.kind == ErrorKind::NotFound {
            e
        } else {
            unreachable()
        }
    })?;
    sqlx::query("UPDATE secrets SET last_used_at = now() WHERE id = $1")
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    audit(
        tx,
        AuditEntry {
            tenant_id: Some(scope.tenant_id),
            actor_type: "user",
            actor_id: Some(scope.user_id),
            target_type: Some("secret"),
            target_id: Some(id.to_string()),
            metadata: serde_json::json!({ "reason": reason, "source": source.id }),
            ..AuditEntry::new("vault.reveal", "success")
        },
    )
    .await?;
    Ok(Zeroizing::new(Value::Object(item.fields.clone()).to_string()))
}

/// Whether an item comes from a source (read-only in Bragnan).
pub async fn is_linked(tx: &mut Tx, id: Uuid) -> Result<bool, Error> {
    let source: Option<Option<Uuid>> = sqlx::query_scalar("SELECT source_id FROM secrets WHERE id = $1")
        .bind(id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db_err)?;
    Ok(source.ok_or_else(Error::not_found)?.is_some())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn references_are_two_plain_ids() {
        assert_eq!(split("abc/def-1"), Some(("abc", "def-1")));
        for bad in ["abc", "/x", "x/", "a/b/c", "a/../b", "a?/b", "a/b c"] {
            assert_eq!(split(bad), None, "{bad}");
        }
    }

    #[test]
    fn a_listed_item_keeps_no_value() {
        let item = serde_json::json!({
            "id": "i1", "title": "Bank", "category": "LOGIN",
            "urls": [{ "href": "https://bank.example/login", "primary": true }],
            "fields": [
                { "id": "u", "purpose": "USERNAME", "value": "alex" },
                { "id": "p", "purpose": "PASSWORD", "value": "s3cret-pass" },
                { "id": "o", "type": "OTP", "value": "otpauth://totp/Bank?secret=JBSWY3DPEHPK3PXP" }
            ]
        });
        let Some(cand) = transfer::one_password_connect_item("Bragnan", &item) else {
            panic!("a login is kept");
        };
        let l = listed("v1/i1".into(), &cand);
        assert_eq!(l.kind, SecretKind::Login);
        assert_eq!(l.name, "Bank");
        assert!(l.two_factor);
        let shown = format!("{l:?}");
        assert!(
            !shown.contains("s3cret") && !shown.contains("alex") && !shown.contains("JBSWY"),
            "{shown}"
        );
    }
}
