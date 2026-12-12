// Sample two-step keys in tests. cspell:ignore jbsw ehpk
//! Logins the assistant saves while signing up (ADR-0042): saved as pending by the request that
//! made them, then confirmed when the sign-up worked or removed when it did not. Only that request
//! may confirm or remove one, or add the two-step key the site shows; once it ends, a login still
//! pending is the person's to keep or delete.

use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{AuditEntry, Scope, Tx, audit, db_err, sqlx};
use serde_json::{Map, Value, json};
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::crypto::Envelope;
use crate::items;
use crate::store::{self, SecretKind};
use crate::totp::Totp;

/// Metadata of a login saved during a sign-up that is not confirmed yet.
pub fn mark_pending(metadata: &mut Value, run_id: Uuid) {
    metadata["pending"] = json!(true);
    metadata["pending_run"] = json!(run_id.to_string());
}

/// Whether an item's metadata says it awaits confirmation.
pub fn is_pending(metadata: &Value) -> bool {
    metadata.get("pending").and_then(Value::as_bool).unwrap_or(false)
}

fn refused() -> Error {
    Error::new(
        ErrorKind::Forbidden,
        "Only a login this request saved, and has not confirmed yet, can be changed here.",
    )
}

/// The item, when `run_id` saved it and it is still pending.
async fn own_pending(tx: &mut Tx, id: Uuid, run_id: Uuid) -> Result<(), Error> {
    let found: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM secrets WHERE id = $1 AND owner_user_id = app_user()
           AND (metadata->>'pending')::boolean AND metadata->>'pending_run' = $2",
    )
    .bind(id)
    .bind(run_id.to_string())
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?;
    found.map(|_| ()).ok_or_else(refused)
}

fn entry<'a>(scope: Scope, action: &'a str, id: Uuid) -> AuditEntry<'a> {
    AuditEntry {
        tenant_id: Some(scope.tenant_id),
        actor_type: "user",
        actor_id: Some(scope.user_id),
        target_type: Some("secret"),
        target_id: Some(id.to_string()),
        metadata: json!({ "by": "assistant" }),
        ..AuditEntry::new(action, "success")
    }
}

/// The sign-up worked: the login is kept as an ordinary item.
pub async fn confirm(tx: &mut Tx, scope: Scope, id: Uuid, run_id: Uuid) -> Result<(), Error> {
    own_pending(tx, id, run_id).await?;
    sqlx::query(
        "UPDATE secrets SET metadata = metadata - 'pending' - 'pending_run', updated_at = now()
         WHERE id = $1 AND owner_user_id = $2",
    )
    .bind(id)
    .bind(scope.user_id)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    audit(tx, entry(scope, "vault.confirm", id)).await?;
    Ok(())
}

/// The sign-up did not happen: the login is removed.
pub async fn discard(tx: &mut Tx, scope: Scope, id: Uuid, run_id: Uuid) -> Result<(), Error> {
    own_pending(tx, id, run_id).await?;
    store::delete(tx, scope, id).await
}

/// The written-out key, as the vault keeps it: an `otpauth://` address as it is, a base32 key
/// without its spaces or dashes and in capitals.
fn normalized(key: &str) -> Zeroizing<String> {
    let key = key.trim();
    if key.len() >= 10 && key[..10].eq_ignore_ascii_case("otpauth://") {
        return Zeroizing::new(key.to_owned());
    }
    Zeroizing::new(
        key.chars()
            .filter(|c| !matches!(c, ' ' | '-'))
            .map(|c| c.to_ascii_uppercase())
            .collect(),
    )
}

/// Adds the two-step key a sign-up page showed to the login being created.
pub async fn add_two_factor(
    tx: &mut Tx,
    env: &Envelope,
    scope: Scope,
    id: Uuid,
    run_id: Uuid,
    key: &str,
) -> Result<(), Error> {
    own_pending(tx, id, run_id).await?;
    let key = normalized(key);
    Totp::parse(&key)
        .map_err(|_| Error::new(ErrorKind::BadRequest, "The page's key is not a two-step key."))?;
    let current = store::reveal(tx, env, scope, id, "assistant.two_factor").await?;
    let mut fields: Map<String, Value> =
        serde_json::from_str(&current).map_err(|_| Error::new(ErrorKind::Internal, "Unreadable item."))?;
    fields.insert("totp".into(), Value::String(key.to_string()));
    let checked = items::check_fields(SecretKind::Login, &Value::Object(fields))?;
    let sealed = serde_json::to_string(&checked)
        .map(Zeroizing::new)
        .map_err(|_| Error::new(ErrorKind::Internal, "Could not save the key."))?;
    let mut checked = checked;
    for v in checked.values_mut() {
        if let Value::String(s) = v {
            zeroize::Zeroize::zeroize(s);
        }
    }
    store::replace_fields(tx, env, scope, id, sealed).await?;
    sqlx::query(
        "UPDATE secrets SET metadata = metadata || '{\"two_factor\": true}'::jsonb WHERE id = $1
           AND owner_user_id = $2",
    )
    .bind(id)
    .bind(scope.user_id)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    audit(tx, entry(scope, "vault.two_factor_added", id)).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_kept_without_their_spacing() {
        assert_eq!(normalized(" jbsw y3dp-ehpk 3pxp ").as_str(), "JBSWY3DPEHPK3PXP");
        let uri = "otpauth://totp/Shop:ada?secret=JBSWY3DPEHPK3PXP&issuer=Shop";
        assert_eq!(normalized(uri).as_str(), uri);
    }

    #[test]
    fn pending_marks_name_the_request() {
        let run = Uuid::nil();
        let mut m = json!({ "url": "https://shop.example/" });
        assert!(!is_pending(&m));
        mark_pending(&mut m, run);
        assert!(is_pending(&m));
        assert_eq!(m["pending_run"], json!(run.to_string()));
    }
}
