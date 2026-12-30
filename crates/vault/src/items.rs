//! Vault items as people manage them (V-002): logins, API keys, secure notes, TOTP keys and
//! payment cards (ADR-0054).
//!
//! Provider keys and connector tokens live in the same store but are managed by their own
//! screens; here they are listed for transparency and never revealed or edited.
//!
//! Field names are fixed per kind so the interface, the import formats and the agent broker agree
//! on them; people add their own beside them, under names they choose ([`crate::extra`]). All values are strings and live encrypted; only the site URL, a "has a one-time
//! code" flag, a card's brand and last four digits and the names of the added fields are kept in clear
//! (metadata).

use bragnan_core::error::Error;
use bragnan_db::{Tx, db_err, sqlx};
use serde::Serialize;
use serde_json::{Map, Value};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::extra;
use crate::store::{SecretKind, SecretMeta};
use crate::totp::Totp;

/// Kinds people create and edit in the vault.
pub fn user_managed(kind: SecretKind) -> bool {
    matches!(
        kind,
        SecretKind::Login | SecretKind::ApiKey | SecretKind::Note | SecretKind::Totp | SecretKind::Card
    )
}

/// Longest single field value.
pub(crate) const MAX_VALUE: usize = 16 * 1024;

fn allowed(kind: SecretKind) -> (&'static [&'static str], &'static [&'static str]) {
    // (accepted keys, keys of which at least one must be non-empty)
    match kind {
        SecretKind::Login => (
            &["username", "password", "totp", "notes"],
            &["username", "password"],
        ),
        SecretKind::ApiKey => (&["key", "notes"], &["key"]),
        SecretKind::Note => (&["text"], &["text"]),
        SecretKind::Totp => (&["secret", "notes"], &["secret"]),
        SecretKind::Card => (crate::cards::FIELDS, &["number"]),
        SecretKind::ProviderKey | SecretKind::ConnectorToken => (&[], &[]),
    }
}

/// Checks a kind's fields and returns them without empty values. A TOTP key (`totp` of a login,
/// `secret` of a TOTP item) must parse.
pub fn check_fields(kind: SecretKind, fields: &Value) -> Result<Map<String, Value>, Error> {
    let Value::Object(map) = fields else {
        return Err(Error::field("fields", "object_required"));
    };
    let (keys, required) = allowed(kind);
    let mut out = Map::new();
    for (k, v) in map {
        if k == extra::KEY && user_managed(kind) {
            let added = extra::check(v, MAX_VALUE)?;
            if !added.is_empty() {
                out.insert(k.clone(), Value::Array(added));
            }
            continue;
        }
        if !keys.contains(&k.as_str()) {
            return Err(Error::field(&format!("fields.{k}"), "unknown"));
        }
        let Value::String(s) = v else {
            return Err(Error::field(&format!("fields.{k}"), "string_required"));
        };
        if s.len() > MAX_VALUE {
            return Err(Error::field(&format!("fields.{k}"), "too_long"));
        }
        if s.trim().is_empty() {
            continue;
        }
        if k == "totp" || k == "secret" {
            Totp::parse(s).map_err(|_| Error::field(&format!("fields.{k}"), "invalid_totp"))?;
        }
        // A key copied from a page often comes with a space or a new line, which no service accepts. A
        // password may hold them.
        let s = if kind == SecretKind::ApiKey && k == "key" {
            s.trim().to_owned()
        } else {
            s.clone()
        };
        out.insert(k.clone(), Value::String(s));
    }
    // What the person named can be all there is: two keys of an application, and no main one.
    let named = out.contains_key(extra::KEY)
        && matches!(kind, SecretKind::Login | SecretKind::ApiKey | SecretKind::Note);
    if !named && !required.iter().any(|k| out.contains_key(*k)) {
        return Err(Error::field(&format!("fields.{}", required[0]), "required"));
    }
    if kind == SecretKind::Card {
        crate::cards::normalize(&mut out).map_err(|(field, code)| Error::field(field, code))?;
    }
    Ok(out)
}

/// The TOTP key of a decrypted item, if it has one.
pub fn totp_of(kind: SecretKind, fields: &Value) -> Option<&str> {
    let key = match kind {
        SecretKind::Login => "totp",
        SecretKind::Totp => "secret",
        _ => return None,
    };
    fields
        .get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
}

/// Clear metadata of an item: the site address (http(s) only) and whether it has a one-time code.
pub fn metadata(url: Option<&str>, has_totp: bool) -> Result<Value, Error> {
    let mut m = Map::new();
    if let Some(u) = url.map(str::trim).filter(|u| !u.is_empty()) {
        let parsed = url::Url::parse(u)
            .or_else(|_| url::Url::parse(&format!("https://{u}")))
            .map_err(|_| Error::field("url", "invalid"))?;
        if !matches!(parsed.scheme(), "http" | "https") || parsed.host_str().is_none() || u.len() > 2000 {
            return Err(Error::field("url", "invalid"));
        }
        // Never keep credentials or query strings in clear.
        let mut clean = parsed.clone();
        let _ = clean.set_username("");
        let _ = clean.set_password(None);
        clean.set_query(None);
        clean.set_fragment(None);
        m.insert("url".into(), Value::String(clean.to_string()));
    }
    if has_totp {
        m.insert("two_factor".into(), Value::Bool(true));
    }
    Ok(Value::Object(m))
}

/// Clear metadata of an item from its checked fields: [`metadata`], plus a card's brand and last
/// four digits (ADR-0054), and the names of the fields the person added (ADR-0273).
pub fn metadata_of(kind: SecretKind, url: Option<&str>, fields: &Map<String, Value>) -> Result<Value, Error> {
    let key = match kind {
        SecretKind::Login => "totp",
        SecretKind::Totp => "secret",
        _ => "",
    };
    let has_totp = fields
        .get(key)
        .and_then(Value::as_str)
        .is_some_and(|s| !s.trim().is_empty());
    let mut m = metadata(url, has_totp)?;
    if kind == SecretKind::Card
        && let (Some(card), Value::Object(map)) = (crate::cards::summary(fields), &mut m)
    {
        map.insert("card".into(), card);
    }
    if let (Some(names), Value::Object(map)) = (extra::names(fields), &mut m) {
        map.insert(extra::KEY.into(), names);
    }
    Ok(m)
}

/// A vault item as listed: its metadata and how it is shared.
#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct Item {
    #[sqlx(flatten)]
    #[serde(flatten)]
    pub meta: SecretMeta,
    /// Someone else owns it and shared it with the caller (read and reveal only).
    pub shared_with_me: bool,
    pub owner_name: Option<String>,
    /// People the caller shared it with (owners only; 0 otherwise).
    pub shares: i64,
    /// The password manager it is read from (ADR-0048), and that source's name.
    pub source_id: Option<Uuid>,
    pub source_name: Option<String>,
}

const ITEM_SELECT: &str = "SELECT s.id, s.workspace_id, s.owner_user_id, s.kind, s.name, s.metadata, s.tags,
        s.key_version, s.expires_at, s.rotate_after, s.last_used_at, s.created_at, s.updated_at,
        s.owner_user_id <> app_user() AS shared_with_me, u.display_name AS owner_name,
        (SELECT count(*) FROM secret_shares x WHERE x.secret_id = s.id) AS shares,
        s.source_id, v.name AS source_name
     FROM secrets s LEFT JOIN users u ON u.id = s.owner_user_id
     LEFT JOIN vault_sources v ON v.id = s.source_id";

#[derive(Debug, Clone, Default)]
pub struct ItemQuery {
    pub kind: Option<SecretKind>,
    /// Words of the name or the site address.
    pub q: Option<String>,
    pub tag: Option<String>,
}

/// Items the caller owns or that were shared with them, by name.
pub async fn list(tx: &mut Tx, q: &ItemQuery) -> Result<Vec<Item>, Error> {
    let pattern = q.q.as_deref().map(str::trim).filter(|s| !s.is_empty()).map(|s| {
        format!(
            "%{}%",
            s.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_")
        )
    });
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{ITEM_SELECT}
         WHERE ($1::text IS NULL OR s.kind = $1)
           AND ($2::text IS NULL OR s.name ILIKE $2 OR s.metadata->>'url' ILIKE $2)
           AND ($3::text IS NULL OR $3 = ANY (s.tags))
         ORDER BY lower(s.name), s.created_at LIMIT 1000"
    )))
    .bind(q.kind.map(SecretKind::as_str))
    .bind(pattern)
    .bind(q.tag.as_deref().map(|t| t.trim().to_lowercase()))
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

/// Something of the caller that signs in with an item.
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct Use {
    /// `api`, `automation`, `source` (a password manager) or `cards` (what issues virtual cards).
    pub kind: String,
    pub id: Uuid,
    pub name: String,
}

/// What of the caller's uses an item, by name: what stops working without it, and follows it when it
/// changes.
pub async fn used_by(tx: &mut Tx, id: Uuid) -> Result<Vec<Use>, Error> {
    sqlx::query_as(
        "SELECT 'api' AS kind, id, name FROM api_connections WHERE secret_id = $1
             OR EXISTS (SELECT 1 FROM jsonb_each(setup -> 'secret_headers') h WHERE h.value ->> 'item' = $1::text)
         UNION
         SELECT 'automation', a.id, a.name FROM automation_sign_ins s JOIN automations a ON a.id = s.automation_id
         WHERE s.secret_id = $1
         UNION
         SELECT 'source', id, name FROM vault_sources WHERE token_secret_id = $1
         UNION
         SELECT 'cards', id, label FROM card_issuers WHERE secret_id = $1
         ORDER BY 3, 2 LIMIT 100",
    )
    .bind(id)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

pub async fn get(tx: &mut Tx, id: Uuid) -> Result<Item, Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!("{ITEM_SELECT} WHERE s.id = $1")))
        .bind(id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db_err)?
        .ok_or_else(Error::not_found)
}

/// Someone an item is shared with.
#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct Share {
    pub user_id: Uuid,
    pub display_name: String,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

pub async fn shares(tx: &mut Tx, id: Uuid) -> Result<Vec<Share>, Error> {
    sqlx::query_as(
        "SELECT x.user_id, u.display_name, x.created_at FROM secret_shares x JOIN users u ON u.id = x.user_id
         WHERE x.secret_id = $1 AND x.granted_by = app_user() ORDER BY u.display_name",
    )
    .bind(id)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

/// One line of an item's access history.
#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct AccessEntry {
    /// `vault.create`, `vault.reveal`, `vault.totp`, `vault.update`, `vault.update_fields`,
    /// `vault.share`, `vault.unshare`.
    pub action: String,
    pub actor_type: String,
    pub actor_name: Option<String>,
    /// Why it was decrypted (`user.reveal`, `user.copy`, `provider.call`, …).
    pub reason: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

/// The latest accesses to an item: all of them for its owner, the caller's own otherwise.
pub async fn history(tx: &mut Tx, id: Uuid) -> Result<Vec<AccessEntry>, Error> {
    get(tx, id).await?;
    sqlx::query_as(
        "SELECT a.action, a.actor_type, u.display_name AS actor_name, a.metadata->>'reason' AS reason, a.created_at
         FROM audit_log a LEFT JOIN users u ON u.id = a.actor_id
         WHERE a.target_type = 'secret' AND a.target_id = $1::text
         ORDER BY a.id DESC LIMIT 50",
    )
    .bind(id)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn fields_follow_their_kind() {
        let ok = check_fields(
            SecretKind::Login,
            &json!({"username": "ada", "password": "", "notes": " "}),
        )
        .unwrap();
        assert_eq!(Value::Object(ok), json!({"username": "ada"}));
        for (kind, bad, field) in [
            (SecretKind::Login, json!({"notes": "x"}), "fields.username"),
            (
                SecretKind::Login,
                json!({"password": "x", "cvv": "1"}),
                "fields.cvv",
            ),
            (
                SecretKind::Login,
                json!({"password": "x", "totp": "nope!"}),
                "fields.totp",
            ),
            (SecretKind::ApiKey, json!({"key": 12}), "fields.key"),
            (SecretKind::Note, json!({}), "fields.text"),
            (SecretKind::Totp, json!({"secret": "GEZD"}), "fields.secret"),
            (SecretKind::ProviderKey, json!({"api_key": "x"}), "fields.api_key"),
        ] {
            let e = check_fields(kind, &bad).unwrap_err();
            assert!(
                e.fields.iter().any(|f| f.field == field),
                "{kind:?} {bad} → {e:?}"
            );
        }
    }

    #[test]
    fn cards_are_checked_and_show_their_brand_and_last_digits_only() {
        let f = check_fields(
            SecretKind::Card,
            &json!({"number": "4111 1111 1111 1111", "expiry": "12/29", "cvc": "123", "holder": "Ada"}),
        )
        .unwrap();
        assert_eq!(f["number"], "4111111111111111");
        assert_eq!(f["expiry"], "12/2029");
        let m = metadata_of(SecretKind::Card, None, &f).unwrap();
        assert_eq!(m, json!({"card": {"brand": "visa", "last4": "1111"}}));
        for (bad, field) in [
            (json!({"cvc": "123"}), "fields.number"),
            (json!({"number": "4111111111111112"}), "fields.number"),
            (json!({"number": "4111111111111111", "pin": "1"}), "fields.pin"),
        ] {
            let e = check_fields(SecretKind::Card, &bad).unwrap_err();
            assert!(e.fields.iter().any(|f| f.field == field), "{bad} → {e:?}");
        }
        assert!(user_managed(SecretKind::Card));
    }

    #[test]
    fn added_fields_can_be_all_there_is_and_only_their_names_are_in_clear() {
        let two = json!({ "extra": [
            { "label": "Client ID", "value": "abc-1" },
            { "label": "Client secret", "value": "s3cret" },
        ] });
        let f = check_fields(SecretKind::ApiKey, &two).unwrap();
        let m = metadata_of(SecretKind::ApiKey, None, &f).unwrap();
        assert_eq!(m["extra"][1]["label"], "Client secret");
        assert!(!m.to_string().contains("s3cret"));
        // A card is still a card, and what other screens manage has nothing of the person's.
        assert!(check_fields(SecretKind::Card, &two).is_err());
        assert!(check_fields(SecretKind::ProviderKey, &two).is_err());
        let e = check_fields(
            SecretKind::Login,
            &json!({ "extra": [{ "label": "PIN", "value": " " }] }),
        )
        .unwrap_err();
        assert_eq!(e.fields[0].field, "fields.username");
    }

    #[test]
    fn metadata_keeps_a_clean_address() {
        assert_eq!(
            metadata(Some("https://ada:pw@example.test/login?next=/x#top"), true).unwrap(),
            json!({"url": "https://example.test/login", "two_factor": true})
        );
        assert_eq!(
            metadata(Some("example.test"), false).unwrap(),
            json!({"url": "https://example.test/"})
        );
        assert_eq!(metadata(None, false).unwrap(), json!({}));
        assert!(metadata(Some("javascript:alert(1)"), false).is_err());
    }
}
