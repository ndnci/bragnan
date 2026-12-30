//! Secret broker (V-003): lets the agent use a vault item without ever seeing it.
//!
//! The agent finds items by their clear metadata and receives an opaque **handle** (`vh_…`). A
//! handle is bound to one run, one tool and one site, expires (15 minutes by default, 1 hour at
//! most) and is revoked when the run ends. Only its SHA-256 is stored. The tool that needs the
//! secret resolves the handle just in time; every use is audited with the tool's name, and the
//! tool redacts the secret's values from anything it returns.

use aws_lc_rs::rand::{SecureRandom, SystemRandom};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use bragnan_core::error::{Error, ErrorKind};
use bragnan_core::ids::new_id;
use bragnan_db::{AuditEntry, Scope, Tx, audit, db_err, sqlx};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::crypto::Envelope;
use crate::items;
use crate::store::SecretKind;

pub const DEFAULT_TTL: Duration = Duration::minutes(15);
pub const MAX_TTL: Duration = Duration::hours(1);
const PREFIX: &str = "vh_";

/// What a handle may be used for.
#[derive(Debug, Clone)]
pub struct Grant<'a> {
    pub secret_id: Uuid,
    pub run_id: Uuid,
    /// The only tool that may resolve it.
    pub tool: &'a str,
    /// Host the secret may be sent to (lowercase); subdomains included.
    pub site: &'a str,
    pub ttl: Duration,
}

fn hash(handle: &str) -> Vec<u8> {
    Sha256::digest(handle.as_bytes()).to_vec()
}

fn normalize_host(h: &str) -> String {
    h.trim().trim_end_matches('.').to_ascii_lowercase()
}

/// What a live handle of this run was given for, to `tool`: the item and the site. Nothing is
/// revealed or counted as a use.
pub async fn granted(
    tx: &mut Tx,
    handle: &str,
    run_id: Uuid,
    tool: &str,
) -> Result<Option<(Uuid, String)>, Error> {
    sqlx::query_as(
        "SELECT secret_id, site FROM secret_grants
         WHERE handle_hash = $1 AND user_id = app_user() AND run_id = $2 AND tool = $3
           AND revoked_at IS NULL AND expires_at > now()",
    )
    .bind(hash(handle))
    .bind(run_id)
    .bind(tool)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)
}

/// `host` is `site` or one of its subdomains.
pub fn host_matches(site: &str, host: &str) -> bool {
    let (site, host) = (normalize_host(site), normalize_host(host));
    !site.is_empty() && (host == site || host.ends_with(&format!(".{site}")))
}

fn entry<'a>(scope: Scope, action: &'a str, id: Uuid, metadata: Value) -> AuditEntry<'a> {
    AuditEntry {
        tenant_id: Some(scope.tenant_id),
        actor_type: "agent",
        actor_id: Some(scope.user_id),
        target_type: Some("secret"),
        target_id: Some(id.to_string()),
        metadata,
        ..AuditEntry::new(action, "success")
    }
}

/// Issues a handle for an item the person can read. Provider keys and connector tokens are never
/// handed out; expired items neither.
pub async fn issue(tx: &mut Tx, scope: Scope, g: Grant<'_>) -> Result<Zeroizing<String>, Error> {
    let item = items::get(tx, g.secret_id).await?;
    if !SecretKind::parse(&item.meta.kind).is_some_and(items::user_managed) {
        return Err(Error::forbidden());
    }
    if item
        .meta
        .expires_at
        .is_some_and(|e| e <= OffsetDateTime::now_utc())
    {
        return Err(Error::new(ErrorKind::Conflict, "This secret has expired."));
    }
    let site = normalize_host(g.site);
    if site.is_empty() || site.len() > 253 || g.tool.is_empty() {
        return Err(Error::field("site", "invalid"));
    }
    let ttl = g.ttl.clamp(Duration::seconds(30), MAX_TTL);
    let mut raw = [0u8; 32];
    SystemRandom::new()
        .fill(&mut raw)
        .map_err(|_| Error::new(ErrorKind::Internal, "No randomness available."))?;
    let handle = Zeroizing::new(format!("{PREFIX}{}", B64.encode(raw)));
    sqlx::query(
        "INSERT INTO secret_grants (id, tenant_id, user_id, secret_id, run_id, tool, site, handle_hash, expires_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
    )
    .bind(new_id())
    .bind(scope.tenant_id)
    .bind(scope.user_id)
    .bind(g.secret_id)
    .bind(g.run_id)
    .bind(g.tool)
    .bind(&site)
    .bind(hash(&handle))
    .bind(OffsetDateTime::now_utc() + ttl)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    audit(
        tx,
        entry(
            scope,
            "vault.grant",
            g.secret_id,
            serde_json::json!({ "tool": g.tool, "site": site, "run_id": g.run_id }),
        ),
    )
    .await?;
    Ok(handle)
}

/// A resolved secret: its kind and decrypted fields. Values are wiped when dropped.
pub struct Resolved {
    pub id: Uuid,
    pub kind: SecretKind,
    fields: Map<String, Value>,
}

impl Resolved {
    /// The fields of an item just opened for a use the person set up (an API connection, ADR-0089).
    pub fn opened(id: Uuid, kind: SecretKind, plain: &str) -> Result<Self, Error> {
        let fields =
            serde_json::from_str(plain).map_err(|_| Error::new(ErrorKind::Internal, "Unreadable item."))?;
        Ok(Self { id, kind, fields })
    }

    pub fn field(&self, key: &str) -> Option<&str> {
        self.fields.get(key).and_then(Value::as_str)
    }

    /// The value of a card's field to fill in a checkout (ADR-0054), when this is a card.
    pub fn card_value(&self, field: &str) -> Option<Zeroizing<String>> {
        (self.kind == SecretKind::Card)
            .then(|| crate::cards::fill(&self.fields, field))
            .flatten()
    }

    /// What a field the person named holds (ADR-0273): `which` is its id, or its name.
    pub fn extra(&self, which: &str) -> Option<&str> {
        crate::extra::value(&self.fields, which)
    }

    /// Every value of the secret, longest first, to redact from what a tool returns.
    pub fn values(&self) -> Vec<&str> {
        let mut v: Vec<&str> = self
            .fields
            .iter()
            .filter(|(k, _)| k.as_str() != "notes")
            .filter_map(|(_, v)| v.as_str())
            .chain(crate::extra::pairs(&self.fields).map(|(_, v)| v))
            .filter(|s| s.len() >= 4)
            .collect();
        v.sort_by_key(|s| std::cmp::Reverse(s.len()));
        v
    }
}

impl Drop for Resolved {
    fn drop(&mut self) {
        self.fields.values_mut().for_each(crate::wipe);
    }
}

/// The item behind a handle of `run_id`, without releasing anything: for the assistant's own
/// pending logins (`created`), which check the rest. Same answer for any refusal.
pub async fn secret_of(tx: &mut Tx, handle: &str, run_id: Uuid) -> Result<Uuid, Error> {
    let refused = || {
        Error::new(
            ErrorKind::Forbidden,
            "This credential handle cannot be used here.",
        )
    };
    if !handle.starts_with(PREFIX) || handle.len() > 100 {
        return Err(refused());
    }
    let id: Option<Uuid> = sqlx::query_scalar(
        "SELECT secret_id FROM secret_grants WHERE handle_hash = $1 AND user_id = app_user()
           AND run_id = $2 AND revoked_at IS NULL AND expires_at > now()",
    )
    .bind(hash(handle))
    .bind(run_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?;
    id.ok_or_else(refused)
}

/// Resolves a handle for `tool` sending to `host` within `run_id`. Any mismatch, an expired or
/// revoked handle, or an unknown one gives the same answer.
pub async fn resolve(
    tx: &mut Tx,
    env: &Envelope,
    scope: Scope,
    handle: &str,
    run_id: Uuid,
    tool: &str,
    host: &str,
) -> Result<Resolved, Error> {
    let refused = || {
        Error::new(
            ErrorKind::Forbidden,
            "This credential handle cannot be used here.",
        )
    };
    if !handle.starts_with(PREFIX) || handle.len() > 100 {
        return Err(refused());
    }
    let row: Option<(Uuid, Uuid, String, String)> = sqlx::query_as(
        "SELECT g.id, g.secret_id, g.tool, g.site FROM secret_grants g
         WHERE g.handle_hash = $1 AND g.user_id = app_user() AND g.run_id = $2
           AND g.revoked_at IS NULL AND g.expires_at > now()",
    )
    .bind(hash(handle))
    .bind(run_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?;
    let Some((grant_id, secret_id, granted_tool, site)) = row else {
        return Err(refused());
    };
    if granted_tool != tool || !host_matches(&site, host) {
        return Err(refused());
    }
    let item = items::get(tx, secret_id).await?;
    let kind = SecretKind::parse(&item.meta.kind)
        .filter(|k| items::user_managed(*k))
        .ok_or_else(refused)?;
    // Read from its password manager now when the item comes from one (ADR-0048).
    let plain = crate::sources::reveal(tx, env, scope, secret_id, &format!("broker:{tool}")).await?;
    let resolved = Resolved::opened(secret_id, kind, &plain)?;
    sqlx::query("UPDATE secret_grants SET used_at = now(), uses = uses + 1 WHERE id = $1")
        .bind(grant_id)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    Ok(resolved)
}

/// Revokes every handle of a run (called when it ends).
pub async fn revoke_run(tx: &mut Tx, run_id: Uuid) -> Result<u64, Error> {
    Ok(
        sqlx::query("UPDATE secret_grants SET revoked_at = now() WHERE run_id = $1 AND revoked_at IS NULL")
            .bind(run_id)
            .execute(&mut **tx)
            .await
            .map_err(db_err)?
            .rows_affected(),
    )
}

/// Replaces every occurrence of the given values (and their Base64 forms) with `[secret]`.
pub fn redact(text: &str, values: &[&str]) -> String {
    let mut out = text.to_owned();
    for v in values {
        if v.len() < 4 {
            continue;
        }
        for form in [
            (*v).to_owned(),
            base64::engine::general_purpose::STANDARD.encode(v),
            B64.encode(v),
        ] {
            if out.contains(&form) {
                out = out.replace(&form, "[secret]");
            }
        }
    }
    out
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn sites_match_hosts_and_subdomains_only() {
        assert!(host_matches("example.test", "example.test"));
        assert!(host_matches("Example.test.", "api.example.test"));
        assert!(!host_matches("example.test", "evilexample.test"));
        assert!(!host_matches("example.test", "example.test.evil.test"));
        assert!(!host_matches("", "example.test"));
    }

    #[test]
    fn redaction_covers_plain_and_base64_forms() {
        let b = base64::engine::general_purpose::STANDARD.encode("ada:s3cret-pass");
        let text = format!("token s3cret-pass and basic {b} and abc");
        let out = redact(&text, &["ada:s3cret-pass", "s3cret-pass", "abc"]);
        assert_eq!(out, "token [secret] and basic [secret] and abc");
    }
}
