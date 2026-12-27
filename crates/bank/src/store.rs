//! Sources, accounts and lines of a person, for them alone.

use bragnan_core::error::{Error, ErrorKind};
use bragnan_core::token::{hash_token, issue};
use bragnan_db::{AuditEntry, Db, Scope, Tx, audit, db_err, sqlx};
use bragnan_vault::{Envelope, Sealed};
use serde::{Deserialize, Serialize};
use time::{Date, Duration, OffsetDateTime};
use utoipa::ToSchema;
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::enable::{Key, Session};
use crate::{ACCESS_PURPOSE, Amount, KEY_PURPOSE, Kind, Line, MAX_SOURCES, SeenAccount};

/// Between two looks: a bank lets a service look by itself four times a day.
const EVERY: Duration = Duration::hours(8);
/// Failures in a row after which nothing more is tried by itself (ADR-0127): about five days.
pub const GIVES_UP: i32 = 8;
/// How long the person has to say yes at their bank.
const AT_THE_BANK: Duration = Duration::hours(1);

#[derive(Debug, Clone, Serialize, sqlx::FromRow, ToSchema)]
#[schema(as = BankSource)]
pub struct Source {
    pub id: Uuid,
    /// `simplefin`, `enable` or `file`.
    pub kind: String,
    pub label: String,
    /// Enable Banking: the bank and its country.
    pub bank: Option<String>,
    pub country: Option<String>,
    /// When the permission given at the bank ends.
    #[serde(with = "time::serde::rfc3339::option")]
    pub valid_until: Option<OffsetDateTime>,
    /// `ok`, `waiting` (the person is at their bank), or the last problem: a code of `bragnan_bank::Failure`.
    pub status: String,
    /// It is being read now.
    pub reading: bool,
    #[serde(with = "time::serde::rfc3339::option")]
    pub synced_at: Option<OffsetDateTime>,
    /// It failed too many times in a row, or the person must act: nothing more is tried until they ask.
    pub given_up: bool,
    #[serde(skip)]
    pub session_id: Option<String>,
    #[serde(skip)]
    pub failures: i32,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

impl Source {
    pub fn kind(&self) -> Kind {
        Kind::parse(&self.kind).unwrap_or(Kind::File)
    }
}

const SOURCE_COLUMNS: &str = "s.id, s.kind, s.label, s.bank, s.country, s.valid_until, s.status,
     coalesce(s.syncing_until > now(), false) AS reading, s.synced_at,
     (s.kind <> 'file' AND s.status <> 'waiting' AND s.next_sync_at = 'infinity') AS given_up, s.session_id, s.failures,
     s.created_at FROM bank_sources s";

pub async fn sources(tx: &mut Tx) -> Result<Vec<Source>, Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {SOURCE_COLUMNS} ORDER BY s.created_at, s.id"
    )))
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

pub async fn source(tx: &mut Tx, id: Uuid) -> Result<Source, Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {SOURCE_COLUMNS} WHERE s.id = $1"
    )))
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?
    .ok_or_else(Error::not_found)
}

async fn note(tx: &mut Tx, scope: Scope, id: Uuid, kind: &str, action: &'static str) -> Result<(), Error> {
    audit(
        tx,
        AuditEntry {
            tenant_id: Some(scope.tenant_id),
            actor_type: "user",
            actor_id: Some(scope.user_id),
            target_type: Some("bank_source"),
            target_id: Some(id.to_string()),
            metadata: serde_json::json!({ "kind": kind }),
            ..AuditEntry::new(action, "success")
        },
    )
    .await
}

/// What the person calls a source, or `otherwise`.
pub fn label(said: &str, otherwise: &str) -> Result<String, Error> {
    let said = said.trim();
    if said.chars().count() > 80 {
        return Err(Error::field("label", "too_long"));
    }
    let said = if said.is_empty() { otherwise } else { said };
    Ok(said.chars().take(80).collect())
}

/// Whether one more can be added.
pub async fn room(tx: &mut Tx) -> Result<(), Error> {
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM bank_sources")
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)?;
    if count >= MAX_SOURCES {
        return Err(Error::field("label", "too_many"));
    }
    Ok(())
}

/// A source read from a file, which is never read again by itself.
pub async fn create_file(tx: &mut Tx, scope: Scope, label: &str) -> Result<Uuid, Error> {
    room(tx).await?;
    let id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO bank_sources (id, tenant_id, user_id, kind, label, next_sync_at)
         VALUES ($1, $2, $3, 'file', $4, 'infinity')",
    )
    .bind(id)
    .bind(scope.tenant_id)
    .bind(scope.user_id)
    .bind(label)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    note(tx, scope, id, "file", "bank.source.created").await?;
    Ok(id)
}

/// A file was read into it.
pub async fn read_from_file(tx: &mut Tx, id: Uuid) -> Result<(), Error> {
    sqlx::query(
        "UPDATE bank_sources SET synced_at = now(), updated_at = now() WHERE id = $1 AND kind = 'file'",
    )
    .bind(id)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(())
}

/// Keeps the address of a SimpleFIN source, sealed: a new one, or in the place of the one that `again` had.
pub async fn keep_access(
    tx: &mut Tx,
    env: &Envelope,
    scope: Scope,
    again: Option<Uuid>,
    label: &str,
    access: &str,
) -> Result<Uuid, Error> {
    let id = again.unwrap_or_else(Uuid::now_v7);
    let sealed = env.seal(scope.tenant_id, id, ACCESS_PURPOSE, access.as_bytes())?;
    if again.is_none() {
        room(tx).await?;
    }
    let done = sqlx::query(
        "INSERT INTO bank_sources (id, tenant_id, user_id, kind, label, key_version, wrapped_dek, ciphertext)
         VALUES ($1, $2, $3, 'simplefin', $4, $5, $6, $7)
         ON CONFLICT (id) DO UPDATE SET key_version = excluded.key_version, wrapped_dek = excluded.wrapped_dek,
             ciphertext = excluded.ciphertext, status = 'ok', failures = 0, next_sync_at = now(), updated_at = now()
         WHERE bank_sources.kind = 'simplefin'",
    )
    .bind(id)
    .bind(scope.tenant_id)
    .bind(scope.user_id)
    .bind(label)
    .bind(sealed.key_version as i32)
    .bind(&sealed.wrapped_dek)
    .bind(&sealed.ciphertext)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    if done.rows_affected() == 0 {
        return Err(Error::field("source_id", "invalid"));
    }
    if again.is_none() {
        note(tx, scope, id, "simplefin", "bank.source.created").await?;
    }
    Ok(id)
}

type SealedRow = (Option<i32>, Option<Vec<u8>>, Option<Vec<u8>>);

fn open(
    env: &Envelope,
    scope: Scope,
    id: Uuid,
    purpose: &str,
    row: SealedRow,
) -> Result<Option<Zeroizing<String>>, Error> {
    let (Some(version), Some(wrapped_dek), Some(ciphertext)) = row else {
        return Ok(None);
    };
    let sealed = Sealed {
        key_version: version as u32,
        wrapped_dek,
        ciphertext,
    };
    let plain = env.open(scope.tenant_id, id, purpose, &sealed)?;
    let plain = std::str::from_utf8(&plain)
        .map_err(|_| Error::new(ErrorKind::Internal, "The bank could not be decrypted."))?;
    Ok(Some(Zeroizing::new(plain.to_owned())))
}

pub async fn access(
    tx: &mut Tx,
    env: &Envelope,
    scope: Scope,
    id: Uuid,
) -> Result<Option<Zeroizing<String>>, Error> {
    let row: SealedRow =
        sqlx::query_as("SELECT key_version, wrapped_dek, ciphertext FROM bank_sources WHERE id = $1")
            .bind(id)
            .fetch_optional(&mut **tx)
            .await
            .map_err(db_err)?
            .ok_or_else(Error::not_found)?;
    open(env, scope, id, ACCESS_PURPOSE, row)
}

/// What is shown of the key of Enable Banking.
#[derive(Debug, Clone, Serialize, sqlx::FromRow, ToSchema)]
#[schema(as = BankKey)]
pub struct KeyShown {
    pub application_id: String,
    /// The countries of its banks.
    pub countries: Vec<String>,
}

pub async fn key_shown(tx: &mut Tx) -> Result<Option<KeyShown>, Error> {
    sqlx::query_as("SELECT application_id, countries FROM bank_keys")
        .fetch_optional(&mut **tx)
        .await
        .map_err(db_err)
}

pub async fn keep_key(
    tx: &mut Tx,
    env: &Envelope,
    scope: Scope,
    key: &Key,
    countries: &[String],
) -> Result<(), Error> {
    // The seal goes with the row: a new key is a new row.
    sqlx::query("DELETE FROM bank_keys")
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    let id = Uuid::now_v7();
    let sealed = env.seal(scope.tenant_id, id, KEY_PURPOSE, key.pem.as_bytes())?;
    sqlx::query(
        "INSERT INTO bank_keys (id, tenant_id, user_id, application_id, countries, key_version, wrapped_dek, ciphertext)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
    )
    .bind(id)
    .bind(scope.tenant_id)
    .bind(scope.user_id)
    .bind(&key.application_id)
    .bind(countries)
    .bind(sealed.key_version as i32)
    .bind(&sealed.wrapped_dek)
    .bind(&sealed.ciphertext)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    note(tx, scope, id, "enable", "bank.key.saved").await
}

/// A row of `bank_keys`: its id, the application, then the sealed key.
type KeyRow = (Uuid, String, i32, Vec<u8>, Vec<u8>);

pub async fn key(tx: &mut Tx, env: &Envelope, scope: Scope) -> Result<Option<Key>, Error> {
    let row: Option<KeyRow> =
        sqlx::query_as("SELECT id, application_id, key_version, wrapped_dek, ciphertext FROM bank_keys")
            .fetch_optional(&mut **tx)
            .await
            .map_err(db_err)?;
    let Some((id, application_id, version, dek, ciphertext)) = row else {
        return Ok(None);
    };
    let row = (Some(version), Some(dek), Some(ciphertext));
    Ok(open(env, scope, id, KEY_PURPOSE, row)?.map(|pem| Key { application_id, pem }))
}

/// Forgets the key. What was read stays; nothing more is read with it.
pub async fn forget_key(tx: &mut Tx, scope: Scope) -> Result<(), Error> {
    let id: Option<Uuid> = sqlx::query_scalar("DELETE FROM bank_keys RETURNING id")
        .fetch_optional(&mut **tx)
        .await
        .map_err(db_err)?;
    match id {
        Some(id) => note(tx, scope, id, "enable", "bank.key.removed").await,
        None => Ok(()),
    }
}

/// The person leaves for their bank: gives what they must come back with. `again`: a source whose permission is over.
pub async fn leave(
    tx: &mut Tx,
    scope: Scope,
    again: Option<Uuid>,
    label: &str,
    bank: &str,
    country: &str,
) -> Result<(Uuid, String), Error> {
    let id = again.unwrap_or_else(Uuid::now_v7);
    if again.is_none() {
        room(tx).await?;
    }
    let state = issue("").plaintext.expose().clone();
    let done = sqlx::query(
        "INSERT INTO bank_sources (id, tenant_id, user_id, kind, label, bank, country, state_hash, state_until, status,
                                   next_sync_at)
         VALUES ($1, $2, $3, 'enable', $4, $5, $6, $7, now() + $8, 'waiting', 'infinity')
         ON CONFLICT (id) DO UPDATE SET state_hash = excluded.state_hash, state_until = excluded.state_until,
             updated_at = now()
         WHERE bank_sources.kind = 'enable' AND bank_sources.bank = excluded.bank
           AND bank_sources.country = excluded.country",
    )
    .bind(id)
    .bind(scope.tenant_id)
    .bind(scope.user_id)
    .bind(label)
    .bind(bank)
    .bind(country)
    .bind(hash_token(&state))
    .bind(AT_THE_BANK)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    if done.rows_affected() == 0 {
        return Err(Error::field("source_id", "invalid"));
    }
    Ok((id, state))
}

/// The person is back: the source they left for. What they come back with works once.
pub async fn back(tx: &mut Tx, state: &str) -> Result<Option<Source>, Error> {
    let id: Option<Uuid> = sqlx::query_scalar(
        "UPDATE bank_sources SET state_hash = NULL, state_until = NULL, updated_at = now()
         WHERE state_hash = $1 AND state_until > now() RETURNING id",
    )
    .bind(hash_token(state))
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?;
    match id {
        Some(id) => Ok(Some(source(tx, id).await?)),
        None => Ok(None),
    }
}

/// They said no, or something went wrong: a source that was never read is not kept.
pub async fn gave_up(tx: &mut Tx, id: Uuid) -> Result<(), Error> {
    sqlx::query("DELETE FROM bank_sources WHERE id = $1 AND status = 'waiting'")
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    Ok(())
}

/// They said yes: its accounts are known, and are read at once.
pub async fn arrived(tx: &mut Tx, scope: Scope, was: &Source, session: &Session) -> Result<(), Error> {
    sqlx::query(
        "UPDATE bank_sources SET session_id = $2, valid_until = $3, status = 'ok', failures = 0, next_sync_at = now(),
             updated_at = now() WHERE id = $1",
    )
    .bind(was.id)
    .bind(&session.id)
    .bind(session.until)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    // The names of before mean nothing any more.
    sqlx::query("UPDATE bank_accounts SET handle = NULL WHERE source_id = $1")
        .bind(was.id)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    for a in &session.accounts {
        let seen = SeenAccount {
            remote_id: a.remote_id.clone(),
            handle: Some(a.handle.clone()),
            bank: None,
            name: a.name.clone(),
            ending: a.ending.clone(),
            currency: a.currency.clone(),
            balance: None,
            balance_on: None,
            lines: Vec::new(),
        };
        keep_account(tx, scope, was.id, &seen).await?;
    }
    if was.status == "waiting" {
        note(tx, scope, was.id, "enable", "bank.source.created").await?;
    }
    Ok(())
}

pub async fn rename(tx: &mut Tx, id: Uuid, said: &str) -> Result<(), Error> {
    if said.trim().is_empty() {
        return Err(Error::field("label", "required"));
    }
    sqlx::query("UPDATE bank_sources SET label = $2, updated_at = now() WHERE id = $1")
        .bind(id)
        .bind(label(said, "")?)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    Ok(())
}

/// Takes a source out of Bragnan, with its accounts and their lines.
pub async fn delete(tx: &mut Tx, scope: Scope, id: Uuid) -> Result<Source, Error> {
    let s = source(tx, id).await?;
    sqlx::query("DELETE FROM bank_sources WHERE id = $1")
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    note(tx, scope, id, &s.kind, "bank.source.removed").await?;
    Ok(s)
}

/// Keeps an account and its lines. Those that waited are replaced: a bank changes them until they count.
pub async fn keep_account(tx: &mut Tx, scope: Scope, source: Uuid, a: &SeenAccount) -> Result<Uuid, Error> {
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO bank_accounts (id, tenant_id, user_id, source_id, remote_id, handle, bank, name, ending, currency,
                                    balance, balance_on)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11::text::numeric, $12)
         ON CONFLICT (source_id, remote_id) DO UPDATE SET handle = coalesce(excluded.handle, bank_accounts.handle),
             bank = coalesce(excluded.bank, bank_accounts.bank), name = excluded.name,
             ending = coalesce(excluded.ending, bank_accounts.ending), currency = excluded.currency,
             balance = coalesce(excluded.balance, bank_accounts.balance),
             balance_on = CASE WHEN excluded.balance IS NULL THEN bank_accounts.balance_on ELSE excluded.balance_on END
         RETURNING id",
    )
    .bind(Uuid::now_v7())
    .bind(scope.tenant_id)
    .bind(scope.user_id)
    .bind(source)
    .bind(&a.remote_id)
    .bind(&a.handle)
    .bind(&a.bank)
    .bind(&a.name)
    .bind(&a.ending)
    .bind(&a.currency)
    .bind(a.balance.as_ref().map(Amount::as_str))
    .bind(a.balance_on)
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)?;
    keep_lines(tx, scope, id, &a.lines).await?;
    Ok(id)
}

async fn keep_lines(tx: &mut Tx, scope: Scope, account: Uuid, lines: &[Line]) -> Result<(), Error> {
    if lines.is_empty() {
        return Ok(());
    }
    sqlx::query("DELETE FROM bank_lines WHERE account_id = $1 AND pending")
        .bind(account)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    for some in lines.chunks(1000) {
        let ids: Vec<Uuid> = some.iter().map(|_| Uuid::now_v7()).collect();
        let remote: Vec<&str> = some.iter().map(|l| l.remote_id.as_str()).collect();
        let days: Vec<Date> = some.iter().map(|l| l.day).collect();
        let amounts: Vec<&str> = some.iter().map(|l| l.amount.as_str()).collect();
        let pending: Vec<bool> = some.iter().map(|l| l.pending).collect();
        let who: Vec<Option<&str>> = some.iter().map(|l| l.who.as_deref()).collect();
        let what: Vec<Option<&str>> = some.iter().map(|l| l.what.as_deref()).collect();
        // The same name twice in one go: the last one counts.
        sqlx::query(
            "INSERT INTO bank_lines (id, tenant_id, user_id, account_id, remote_id, day, amount, pending, who, what)
             SELECT DISTINCT ON (l.remote_id) l.id, $1, $2, $3, l.remote_id, l.day, l.amount::numeric, l.pending, l.who, l.what
             FROM unnest($4::uuid[], $5::text[], $6::date[], $7::text[], $8::bool[], $9::text[], $10::text[])
                  WITH ORDINALITY AS l(id, remote_id, day, amount, pending, who, what, nth)
             ORDER BY l.remote_id, l.nth DESC
             ON CONFLICT (account_id, remote_id) DO UPDATE SET day = excluded.day, amount = excluded.amount,
                 pending = excluded.pending, who = excluded.who, what = excluded.what",
        )
        .bind(scope.tenant_id)
        .bind(scope.user_id)
        .bind(account)
        .bind(ids)
        .bind(remote)
        .bind(days)
        .bind(amounts)
        .bind(pending)
        .bind(who)
        .bind(what)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    }
    Ok(())
}

/// The accounts of a source that the service still knows, by the name it calls them.
pub async fn handles(tx: &mut Tx, source: Uuid) -> Result<Vec<SeenAccount>, Error> {
    let rows: Vec<(String, String, String, String)> = sqlx::query_as(
        "SELECT remote_id, handle, name, currency FROM bank_accounts WHERE source_id = $1 AND handle IS NOT NULL ORDER BY id",
    )
    .bind(source)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(rows
        .into_iter()
        .map(|(remote_id, handle, name, currency)| SeenAccount {
            remote_id,
            handle: Some(handle),
            bank: None,
            name,
            ending: None,
            currency,
            balance: None,
            balance_on: None,
            lines: Vec::new(),
        })
        .collect())
}

/// How long to wait after `failures` in a row; `None`: nothing more by itself.
fn wait(failures: i32) -> Option<Duration> {
    (failures < GIVES_UP).then(|| Duration::minutes(30 * 2i64.pow(failures.clamp(0, 10) as u32)))
}

/// What only the person can repair is not tried again: a token used too much is taken back by its service.
fn wait_after(code: &str, failures: i32) -> Option<Duration> {
    match code {
        "auth_failed" | "needs_sign_in" | "action_needed" | "unpaid" | "no_accounts" => None,
        // Too many looks for today: the banks count by day.
        "busy" => wait(failures).map(|w| w.max(Duration::hours(6))),
        _ => wait(failures),
    }
}

/// What came out of a look.
pub async fn record(tx: &mut Tx, id: Uuid, failures: i32, outcome: Result<(), &str>) -> Result<(), Error> {
    let (status, failures, wait) = match outcome {
        Ok(()) => ("ok", 0, Some(EVERY)),
        Err(code) => (code, failures + 1, wait_after(code, failures + 1)),
    };
    sqlx::query(
        "UPDATE bank_sources SET status = $2, failures = $3, next_sync_at = coalesce(now() + $4, 'infinity'),
             synced_at = CASE WHEN $2 = 'ok' THEN now() ELSE synced_at END, syncing_until = NULL, updated_at = now()
         WHERE id = $1",
    )
    .bind(id)
    .bind(status)
    .bind(failures)
    .bind(wait)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(())
}

/// One of several banks behind a source wants its sign-in: the others were read, and are read again later.
pub async fn mark(tx: &mut Tx, id: Uuid, code: &str) -> Result<(), Error> {
    sqlx::query("UPDATE bank_sources SET status = $2 WHERE id = $1")
        .bind(id)
        .bind(code)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    Ok(())
}

/// Sources whose time has come, of everyone (the worker). Those that a person left for their bank and never came back to are
/// let go.
pub async fn due(db: &Db, limit: i64) -> Result<Vec<(Scope, Uuid)>, Error> {
    sqlx::query("DELETE FROM bank_sources WHERE status = 'waiting' AND state_until < now()")
        .execute(db.system())
        .await
        .map_err(db_err)?;
    let rows: Vec<(Uuid, Uuid, Uuid)> = sqlx::query_as(
        "SELECT s.tenant_id, s.user_id, s.id FROM bank_sources s JOIN users u ON u.id = s.user_id
         WHERE s.next_sync_at <= now() AND s.kind <> 'file' AND u.disabled_at IS NULL ORDER BY s.next_sync_at LIMIT $1",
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

/// An account as the person and their assistant read it.
#[derive(Debug, Clone, Serialize, sqlx::FromRow, ToSchema)]
#[schema(as = BankAccount)]
pub struct Account {
    pub id: Uuid,
    pub source_id: Uuid,
    /// The bank, when the source has several.
    pub bank: Option<String>,
    pub name: String,
    /// The last characters of its number.
    pub ending: Option<String>,
    pub currency: String,
    /// Exact, such as `-1234.5`.
    pub balance: Option<String>,
    /// Days are `2026-05-04`.
    pub balance_on: Option<String>,
    pub lines: i64,
    pub first_day: Option<String>,
    pub last_day: Option<String>,
}

pub async fn accounts(tx: &mut Tx) -> Result<Vec<Account>, Error> {
    sqlx::query_as(
        "SELECT a.id, a.source_id, a.bank, a.name, a.ending, a.currency, trim_scale(a.balance)::text AS balance,
                a.balance_on::text AS balance_on, count(l.id) AS lines, min(l.day)::text AS first_day,
                max(l.day)::text AS last_day
         FROM bank_accounts a LEFT JOIN bank_lines l ON l.account_id = a.id
         GROUP BY a.id ORDER BY a.source_id, a.name, a.id",
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

/// Which way money went.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
#[schema(as = BankWay)]
pub enum Way {
    Out,
    In,
}

/// Which lines.
#[derive(Debug, Clone, Default)]
pub struct Which {
    pub words: String,
    pub from: Option<Date>,
    pub to: Option<Date>,
    pub account: Option<Uuid>,
    pub way: Option<Way>,
    /// Of the amount without its sign.
    pub at_least: Option<Amount>,
    pub at_most: Option<Amount>,
}

const WHICH: &str = "($1::text[] = '{}' OR l.words LIKE ALL (SELECT contacts_plain(w) FROM unnest($1::text[]) w))
     AND ($2::date IS NULL OR l.day >= $2) AND ($3::date IS NULL OR l.day <= $3)
     AND ($4::uuid IS NULL OR l.account_id = $4) AND ($5::bool IS NULL OR (l.amount < 0) = $5)
     AND ($6::text IS NULL OR abs(l.amount) >= $6::numeric) AND ($7::text IS NULL OR abs(l.amount) <= $7::numeric)";

impl Which {
    fn words(&self) -> Vec<String> {
        self.words
            .chars()
            .take(200)
            .collect::<String>()
            .split_whitespace()
            .map(|w| format!("%{}%", w.replace(['\\', '%', '_'], "")))
            .collect()
    }
}

macro_rules! which {
    ($query:expr, $w:expr) => {
        $query
            .bind($w.words())
            .bind($w.from)
            .bind($w.to)
            .bind($w.account)
            .bind($w.way.map(|w| w == Way::Out))
            .bind($w.at_least.as_ref().map(Amount::as_str))
            .bind($w.at_most.as_ref().map(Amount::as_str))
    };
}

/// A line as the person and their assistant read it.
#[derive(Debug, Clone, Serialize, sqlx::FromRow, ToSchema)]
#[schema(as = BankLine)]
pub struct Told {
    pub id: Uuid,
    pub account_id: Uuid,
    /// `2026-05-04`.
    pub day: String,
    /// Exact; less than zero when money went out.
    pub amount: String,
    pub currency: String,
    pub pending: bool,
    pub who: Option<String>,
    pub what: Option<String>,
}

/// The lines, the latest first.
pub async fn lines(tx: &mut Tx, w: &Which, limit: i64, skip: i64) -> Result<Vec<Told>, Error> {
    let q = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT l.id, l.account_id, l.day::text AS day, trim_scale(l.amount)::text AS amount, a.currency, l.pending, l.who, l.what
         FROM bank_lines l JOIN bank_accounts a ON a.id = l.account_id WHERE {WHICH}
         ORDER BY l.day DESC, l.id DESC LIMIT $8 OFFSET $9"
    )));
    which!(q, w)
        .bind(limit.clamp(1, 500))
        .bind(skip.max(0))
        .fetch_all(&mut **tx)
        .await
        .map_err(db_err)
}

/// What totals are made for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum By {
    All,
    Month,
    Who,
    Account,
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Total {
    pub of: String,
    pub currency: String,
    pub went_out: String,
    pub came_in: String,
    pub lines: i64,
}

/// What went out and what came in, for each currency apart. Lines that wait are left out.
pub async fn totals(tx: &mut Tx, w: &Which, by: By, limit: i64) -> Result<Vec<Total>, Error> {
    let (of, order) = match by {
        By::All => ("''::text", "a.currency"),
        By::Month => ("to_char(l.day, 'YYYY-MM')", "1 DESC, 2"),
        By::Who => ("coalesce(l.who, l.what, '?')", "sum(abs(l.amount)) DESC"),
        By::Account => ("a.name || coalesce(' …' || a.ending, '')", "1, 2"),
    };
    let q = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {of} AS of, a.currency, trim_scale(coalesce(sum(l.amount) FILTER (WHERE l.amount < 0), 0))::text AS went_out,
                trim_scale(coalesce(sum(l.amount) FILTER (WHERE l.amount > 0), 0))::text AS came_in, count(*) AS lines
         FROM bank_lines l JOIN bank_accounts a ON a.id = l.account_id WHERE NOT l.pending AND {WHICH}
         GROUP BY 1, 2 ORDER BY {order} LIMIT $8"
    )));
    which!(q, w)
        .bind(limit.clamp(1, 200))
        .fetch_all(&mut **tx)
        .await
        .map_err(db_err)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bank_that_always_fails_is_left_alone_in_the_end() {
        let waits: Vec<_> = (1..GIVES_UP)
            .filter_map(|n| wait_after("unreachable", n))
            .collect();
        assert_eq!(waits.len() as i32, GIVES_UP - 1);
        assert!(waits.windows(2).all(|w| w[0] < w[1]));
        assert_eq!(wait_after("unreachable", GIVES_UP), None);
        assert_eq!(wait_after("busy", GIVES_UP), None);
        assert_eq!(wait_after("busy", 1), Some(Duration::hours(6)));
        // Asking a bank that wants its customer again and again helps nobody.
        for code in ["auth_failed", "needs_sign_in", "action_needed", "unpaid"] {
            assert_eq!(wait_after(code, 1), None, "{code}");
        }
    }
}
