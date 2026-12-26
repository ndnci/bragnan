//! Accounts and contacts of a person, for them alone.

use std::collections::HashMap;

use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{AuditEntry, Db, Scope, Tx, audit, db_err, sqlx};
use bragnan_vault::{Envelope, Sealed};
use serde::Serialize;
use sqlx::types::Json;
use time::OffsetDateTime;
use uuid::Uuid;
use zeroize::Zeroizing;

use super::{Contact, Kind, MAX_ACCOUNTS, PURPOSE, Way};

/// Between two looks at a service.
const EVERY: time::Duration = time::Duration::hours(6);
/// Failures in a row after which nothing more is tried by itself (ADR-0127): about five days.
pub const GIVES_UP: i32 = 8;

#[derive(Debug, Clone, Serialize, sqlx::FromRow, utoipa::ToSchema)]
#[schema(as = ContactAccount)]
pub struct Account {
    pub id: Uuid,
    /// `google`, `microsoft`, `carddav` or `file`.
    pub kind: String,
    pub label: String,
    pub url: Option<String>,
    pub username: Option<String>,
    #[serde(skip)]
    pub oauth_connection_id: Option<Uuid>,
    /// Who the person is at Google or Microsoft, while the sign-in exists.
    pub oauth_account: Option<String>,
    /// `ok`, or the last problem (`auth_failed`, `unreachable`, `needs_sign_in`, `not_allowed`, `not_contacts`, `refused`,
    /// `too_large`, `protocol`).
    pub status: String,
    pub contacts: i64,
    #[serde(with = "time::serde::rfc3339::option")]
    pub synced_at: Option<OffsetDateTime>,
    /// It failed too many times in a row: nothing more is tried until the person asks.
    pub given_up: bool,
    #[serde(skip)]
    pub failures: i32,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

impl Account {
    pub fn kind(&self) -> Kind {
        Kind::parse(&self.kind).unwrap_or(Kind::File)
    }
}

const ACCOUNT_COLUMNS: &str = "a.id, a.kind, a.label, a.url, a.username, a.oauth_connection_id,
     (SELECT c.account FROM oauth_connections c WHERE c.id = a.oauth_connection_id) AS oauth_account,
     a.status, (SELECT count(*) FROM contacts x WHERE x.account_id = a.id) AS contacts, a.synced_at,
     (a.kind <> 'file' AND a.next_sync_at = 'infinity') AS given_up, a.failures, a.created_at
     FROM contact_accounts a";

pub async fn accounts(tx: &mut Tx) -> Result<Vec<Account>, Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {ACCOUNT_COLUMNS} ORDER BY a.created_at, a.id"
    )))
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

pub async fn account(tx: &mut Tx, id: Uuid) -> Result<Account, Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {ACCOUNT_COLUMNS} WHERE a.id = $1"
    )))
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?
    .ok_or_else(Error::not_found)
}

pub struct NewAccount {
    pub kind: Kind,
    pub label: String,
    pub url: Option<String>,
    pub username: Option<String>,
    pub password: Option<Zeroizing<String>>,
    pub oauth_connection_id: Option<Uuid>,
}

struct Locked {
    version: Option<i32>,
    dek: Option<Vec<u8>>,
    ciphertext: Option<Vec<u8>>,
}

fn seal(env: &Envelope, scope: Scope, id: Uuid, password: Option<&str>) -> Result<Locked, Error> {
    let sealed = password
        .map(|p| env.seal(scope.tenant_id, id, PURPOSE, p.as_bytes()))
        .transpose()?;
    Ok(match sealed {
        Some(s) => Locked {
            version: Some(s.key_version as i32),
            dek: Some(s.wrapped_dek),
            ciphertext: Some(s.ciphertext),
        },
        None => Locked {
            version: None,
            dek: None,
            ciphertext: None,
        },
    })
}

async fn note(tx: &mut Tx, scope: Scope, id: Uuid, kind: &str, action: &'static str) -> Result<(), Error> {
    audit(
        tx,
        AuditEntry {
            tenant_id: Some(scope.tenant_id),
            actor_type: "user",
            actor_id: Some(scope.user_id),
            target_type: Some("contact_account"),
            target_id: Some(id.to_string()),
            metadata: serde_json::json!({ "kind": kind }),
            ..AuditEntry::new(action, "success")
        },
    )
    .await
}

pub async fn create(tx: &mut Tx, env: &Envelope, scope: Scope, new: NewAccount) -> Result<Account, Error> {
    let label = new.label.trim();
    let label = if label.is_empty() {
        new.username.as_deref().unwrap_or(new.kind.as_str())
    } else {
        label
    };
    if label.chars().count() > 80 {
        return Err(Error::field("label", "too_long"));
    }
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM contact_accounts")
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)?;
    if count >= MAX_ACCOUNTS {
        return Err(Error::field("label", "too_many"));
    }
    let id = Uuid::now_v7();
    let sealed = seal(env, scope, id, new.password.as_deref().map(String::as_str))?;
    sqlx::query(
        "INSERT INTO contact_accounts (id, tenant_id, user_id, kind, label, url, username, key_version, wrapped_dek,
                                       ciphertext, oauth_connection_id, next_sync_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, CASE WHEN $4 = 'file' THEN 'infinity' ELSE now() END)",
    )
    .bind(id)
    .bind(scope.tenant_id)
    .bind(scope.user_id)
    .bind(new.kind.as_str())
    .bind(label)
    .bind(&new.url)
    .bind(&new.username)
    .bind(sealed.version)
    .bind(sealed.dek)
    .bind(sealed.ciphertext)
    .bind(new.oauth_connection_id)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    note(tx, scope, id, new.kind.as_str(), "contacts.account.created").await?;
    account(tx, id).await
}

pub async fn rename(tx: &mut Tx, id: Uuid, label: &str) -> Result<(), Error> {
    let label = label.trim();
    if label.is_empty() {
        return Err(Error::field("label", "required"));
    }
    if label.chars().count() > 80 {
        return Err(Error::field("label", "too_long"));
    }
    sqlx::query("UPDATE contact_accounts SET label = $2, updated_at = now() WHERE id = $1")
        .bind(id)
        .bind(label)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    Ok(())
}

/// The contacts of a file were kept: it is not read again by itself.
pub async fn read_from_file(tx: &mut Tx, id: Uuid) -> Result<(), Error> {
    sqlx::query(
        "UPDATE contact_accounts SET synced_at = now(), updated_at = now() WHERE id = $1 AND kind = 'file'",
    )
    .bind(id)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(())
}

/// A new password or a new sign-in: it is tried at once.
pub async fn sign_in_again(
    tx: &mut Tx,
    env: &Envelope,
    scope: Scope,
    id: Uuid,
    password: Option<&str>,
    oauth_connection_id: Option<Uuid>,
) -> Result<Account, Error> {
    account(tx, id).await?;
    let sealed = seal(env, scope, id, password)?;
    sqlx::query(
        "UPDATE contact_accounts SET key_version = coalesce($2, key_version), wrapped_dek = coalesce($3, wrapped_dek),
             ciphertext = coalesce($4, ciphertext), oauth_connection_id = coalesce($5, oauth_connection_id),
             status = 'ok', failures = 0, next_sync_at = now(), updated_at = now()
         WHERE id = $1",
    )
    .bind(id)
    .bind(sealed.version)
    .bind(sealed.dek)
    .bind(sealed.ciphertext)
    .bind(oauth_connection_id)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    account(tx, id).await
}

pub async fn password(
    db: &Db,
    env: &Envelope,
    scope: Scope,
    id: Uuid,
) -> Result<Option<Zeroizing<String>>, Error> {
    let mut tx = db.scoped(scope).await?;
    let row: (Option<i32>, Option<Vec<u8>>, Option<Vec<u8>>) =
        sqlx::query_as("SELECT key_version, wrapped_dek, ciphertext FROM contact_accounts WHERE id = $1")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(db_err)?
            .ok_or_else(Error::not_found)?;
    let (Some(version), Some(wrapped_dek), Some(ciphertext)) = row else {
        return Ok(None);
    };
    let sealed = Sealed {
        key_version: version as u32,
        wrapped_dek,
        ciphertext,
    };
    let plain = env.open(scope.tenant_id, id, PURPOSE, &sealed)?;
    let plain = std::str::from_utf8(&plain)
        .map_err(|_| Error::new(ErrorKind::Internal, "The account could not be decrypted."))?;
    Ok(Some(Zeroizing::new(plain.to_owned())))
}

/// Removes an account and its contacts from Bragnan; nothing changes at the service.
pub async fn delete(tx: &mut Tx, scope: Scope, id: Uuid) -> Result<Account, Error> {
    let a = account(tx, id).await?;
    sqlx::query("DELETE FROM contact_accounts WHERE id = $1")
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    note(tx, scope, id, &a.kind, "contacts.account.removed").await?;
    Ok(a)
}

/// How long to wait after `failures` in a row; `None`: nothing more by itself.
fn wait(failures: i32) -> Option<time::Duration> {
    (failures < GIVES_UP).then(|| time::Duration::minutes(30 * 2i64.pow(failures.clamp(0, 10) as u32)))
}

/// What came out of a look. A refused password is not tried again: some services lock the account.
pub async fn record(tx: &mut Tx, id: Uuid, failures: i32, outcome: Result<(), &str>) -> Result<(), Error> {
    let (status, failures, next) = match outcome {
        Ok(()) => ("ok", 0, Some(EVERY)),
        Err(code @ ("auth_failed" | "needs_sign_in")) => (code, failures + 1, None),
        Err(code) => (code, failures + 1, wait(failures + 1)),
    };
    sqlx::query(
        "UPDATE contact_accounts SET status = $2, failures = $3, next_sync_at = coalesce(now() + $4, 'infinity'),
             synced_at = CASE WHEN $2 = 'ok' THEN now() ELSE synced_at END, updated_at = now() WHERE id = $1",
    )
    .bind(id)
    .bind(status)
    .bind(failures)
    .bind(next)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(())
}

/// Accounts whose time has come, of everyone (the worker).
pub async fn due(db: &Db, limit: i64) -> Result<Vec<(Scope, Uuid)>, Error> {
    let rows: Vec<(Uuid, Uuid, Uuid)> = sqlx::query_as(
        "SELECT a.tenant_id, a.user_id, a.id FROM contact_accounts a JOIN users u ON u.id = a.user_id
         WHERE a.next_sync_at <= now() AND u.disabled_at IS NULL ORDER BY a.next_sync_at LIMIT $1",
    )
    .bind(limit)
    .fetch_all(db.system())
    .await
    .map_err(db_err)?;
    Ok(rows
        .into_iter()
        .map(|(tenant_id, user_id, id)| (Scope { tenant_id, user_id }, id))
        .collect())
}

/// What is kept of an account, with the mark of each version.
pub async fn etags(tx: &mut Tx, account: Uuid) -> Result<HashMap<String, Option<String>>, Error> {
    let rows: Vec<(String, Option<String>)> =
        sqlx::query_as("SELECT remote_id, etag FROM contacts WHERE account_id = $1")
            .bind(account)
            .fetch_all(&mut **tx)
            .await
            .map_err(db_err)?;
    Ok(rows.into_iter().collect())
}

/// Keeps what changed, and drops what is not in `present` any more.
pub async fn keep(
    tx: &mut Tx,
    scope: Scope,
    account: Uuid,
    changed: &[Contact],
    present: &[String],
) -> Result<(), Error> {
    sqlx::query("DELETE FROM contacts WHERE account_id = $1 AND NOT (remote_id = ANY($2))")
        .bind(account)
        .bind(present)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    for c in changed {
        sqlx::query(
            "INSERT INTO contacts (id, tenant_id, user_id, account_id, remote_id, etag, name, first_name, last_name, nickname,
                                   organization, job, emails, phones, birth_day, birth_month, birth_year, address)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, $18)
             ON CONFLICT (account_id, remote_id) DO UPDATE SET etag = excluded.etag, name = excluded.name,
                 first_name = excluded.first_name, last_name = excluded.last_name, nickname = excluded.nickname,
                 organization = excluded.organization, job = excluded.job, emails = excluded.emails, phones = excluded.phones,
                 birth_day = excluded.birth_day, birth_month = excluded.birth_month, birth_year = excluded.birth_year,
                 address = excluded.address, updated_at = now()",
        )
        .bind(Uuid::now_v7())
        .bind(scope.tenant_id)
        .bind(scope.user_id)
        .bind(account)
        .bind(&c.remote_id)
        .bind(&c.etag)
        .bind(&c.name)
        .bind(&c.first_name)
        .bind(&c.last_name)
        .bind(&c.nickname)
        .bind(&c.organization)
        .bind(&c.job)
        .bind(Json(&c.emails))
        .bind(Json(&c.phones))
        .bind(c.birthday.map(|b| b.day))
        .bind(c.birthday.map(|b| b.month))
        .bind(c.birthday.and_then(|b| b.year))
        .bind(&c.address)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    }
    Ok(())
}

/// A contact as the person and their assistant read it.
#[derive(Debug, Clone, Serialize, sqlx::FromRow, utoipa::ToSchema)]
#[schema(as = ContactCard)]
pub struct Card {
    pub id: Uuid,
    /// The account it comes from, as the person named it.
    pub account: String,
    pub name: String,
    pub nickname: Option<String>,
    pub organization: Option<String>,
    pub job: Option<String>,
    #[schema(value_type = Vec<Way>)]
    pub emails: Json<Vec<Way>>,
    #[schema(value_type = Vec<Way>)]
    pub phones: Json<Vec<Way>>,
    pub birth_day: Option<i16>,
    pub birth_month: Option<i16>,
    pub birth_year: Option<i16>,
    pub address: Option<String>,
}

const CARD_COLUMNS: &str = "c.id, a.label AS account, c.name, c.nickname, c.organization, c.job, c.emails, c.phones,
     c.birth_day, c.birth_month, c.birth_year, c.address FROM contacts c JOIN contact_accounts a ON a.id = c.account_id";

/// Contacts whose name, organization, job, address or number has every word of `q`, or whose name is close to it. Accents and
/// capitals do not count; a number is found however it is spaced.
pub async fn search(tx: &mut Tx, q: &str, limit: i64) -> Result<Vec<Card>, Error> {
    let q: String = q.trim().chars().take(200).collect();
    let words: Vec<String> = q
        .split_whitespace()
        .map(|w| format!("%{}%", w.replace(['\\', '%', '_'], "")))
        .collect();
    let digits: String = q.chars().filter(char::is_ascii_digit).collect();
    // From the end: `+33 6…` and `06…` are the same number.
    let digits = &digits[digits.len().saturating_sub(9)..];
    let number = digits.len() >= 4 && !q.chars().any(char::is_alphabetic);
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {CARD_COLUMNS}
         WHERE $1 = ''
            OR (NOT $4 AND c.words LIKE ALL (SELECT contacts_plain(w) FROM unnest($2::text[]) w))
            OR (NOT $4 AND similarity(contacts_plain(c.name), contacts_plain($1)) > 0.45)
            OR ($4 AND EXISTS (SELECT 1 FROM jsonb_array_elements(c.phones) p
                               WHERE regexp_replace(p->>'value', '[^0-9]', '', 'g') LIKE '%' || $3 || '%'))
         ORDER BY similarity(contacts_plain(c.name), contacts_plain($1)) DESC, contacts_plain(c.name), c.id LIMIT $5"
    )))
    .bind(&q)
    .bind(&words)
    .bind(digits)
    .bind(number)
    .bind(limit.clamp(1, 200))
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

pub async fn card(tx: &mut Tx, id: Uuid) -> Result<Card, Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {CARD_COLUMNS} WHERE c.id = $1"
    )))
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?
    .ok_or_else(Error::not_found)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_service_that_always_fails_is_left_alone_in_the_end() {
        let waits: Vec<_> = (1..GIVES_UP).filter_map(wait).collect();
        assert_eq!(waits.len() as i32, GIVES_UP - 1);
        assert!(waits.windows(2).all(|w| w[0] < w[1]));
        assert_eq!(wait(GIVES_UP), None);
    }
}
