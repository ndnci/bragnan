//! Accounts, calendars and events of one person (row-level security: their own only, in their
//! personal workspace). Sealed secrets never leave this module except to the request that uses
//! them.

use std::collections::{HashMap, HashSet};

use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{AuditEntry, Db, Scope, Tx, audit, db_err, sqlx};
use bragnan_vault::{Envelope, Sealed};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::recur::{self, Series};
use crate::{
    EventTime, Kind, MAX_ACCOUNTS, MAX_CALENDARS, PURPOSE, RemoteCalendar, RemoteEvent, instant_date,
};

/// Syncs after a success, by kind.
const SYNC_EVERY: time::Duration = time::Duration::minutes(10);
const ICS_EVERY: time::Duration = time::Duration::minutes(30);
/// The longest wait after failures.
const MAX_BACKOFF: time::Duration = time::Duration::hours(12);

/// Occurrences returned for one range at most.
pub const MAX_RANGE_OCCURRENCES: usize = 5000;
/// The longest range one query may ask for.
pub const MAX_RANGE: time::Duration = time::Duration::days(400);

#[derive(Debug, Clone, Serialize, sqlx::FromRow, utoipa::ToSchema)]
#[schema(as = CalendarAccount)]
pub struct Account {
    pub id: Uuid,
    /// `local`, `google`, `microsoft`, `caldav` or `ics`.
    pub kind: String,
    pub label: String,
    /// CalDAV: the server address given (ICS addresses are never returned).
    pub url: Option<String>,
    pub username: Option<String>,
    #[serde(skip)]
    pub oauth_connection_id: Option<Uuid>,
    /// Who the person is at Google or Microsoft, while the sign-in exists.
    pub oauth_account: Option<String>,
    /// `ok`, or the last sync's problem (`auth_failed`, `unreachable`, `needs_sign_in`, `not_allowed`,
    /// `not_calendar`, `too_large`, `protocol`).
    pub status: String,
    #[serde(with = "time::serde::rfc3339::option")]
    #[schema(value_type = Option<String>, format = DateTime)]
    pub synced_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime)]
    pub next_sync_at: OffsetDateTime,
    pub failures: i32,
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime)]
    pub created_at: OffsetDateTime,
}

impl Account {
    pub fn kind(&self) -> Kind {
        Kind::parse(&self.kind).unwrap_or(Kind::Local)
    }
}

const ACCOUNT_COLUMNS: &str = "id, kind, label, url, username, oauth_connection_id,
     (SELECT c.account FROM oauth_connections c WHERE c.id = oauth_connection_id) AS oauth_account,
     status, synced_at, next_sync_at, failures, created_at";

#[derive(Debug, Clone, Serialize, sqlx::FromRow, utoipa::ToSchema)]
#[schema(as = CalendarInfo)]
pub struct Calendar {
    pub id: Uuid,
    pub account_id: Uuid,
    #[serde(skip)]
    pub remote_id: String,
    pub name: String,
    /// `#rrggbb`, or none (the interface picks one).
    pub color: Option<String>,
    /// Events can be created, changed and deleted here.
    pub writable: bool,
    /// Shown in the calendar (and given to the agent).
    pub shown: bool,
    pub is_primary: bool,
    pub time_zone: Option<String>,
    #[serde(skip)]
    pub sync_state: Option<String>,
    #[serde(skip)]
    pub window_start: Option<OffsetDateTime>,
    #[serde(skip)]
    pub window_end: Option<OffsetDateTime>,
}

const CALENDAR_COLUMNS: &str = "id, account_id, remote_id, name, color, writable, shown, is_primary, time_zone, sync_state, window_start, window_end";

/// The person's personal workspace, where their calendars live.
pub async fn personal_workspace(tx: &mut Tx) -> Result<Uuid, Error> {
    sqlx::query_scalar(
        "SELECT w.id FROM workspaces w WHERE w.kind = 'personal' AND w.created_by = app_user()
           AND w.id = ANY (app_workspaces())",
    )
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?
    .ok_or_else(|| Error::new(ErrorKind::Internal, "The personal workspace is missing."))
}

pub async fn list_accounts(tx: &mut Tx) -> Result<Vec<Account>, Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {ACCOUNT_COLUMNS} FROM calendar_accounts ORDER BY kind <> 'local', created_at"
    )))
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

pub async fn get_account(tx: &mut Tx, id: Uuid) -> Result<Account, Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {ACCOUNT_COLUMNS} FROM calendar_accounts WHERE id = $1"
    )))
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?
    .ok_or_else(Error::not_found)
}

/// The person's own calendar in Bragnan, made the first time it is needed.
pub async fn ensure_local(tx: &mut Tx, scope: Scope) -> Result<Calendar, Error> {
    let existing: Option<Calendar> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {CALENDAR_COLUMNS} FROM calendar_calendars
         WHERE account_id = (SELECT id FROM calendar_accounts WHERE kind = 'local') LIMIT 1"
    )))
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?;
    if let Some(c) = existing {
        return Ok(c);
    }
    let ws = personal_workspace(tx).await?;
    let account = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO calendar_accounts (id, tenant_id, workspace_id, user_id, kind, label, next_sync_at)
         VALUES ($1, $2, $3, $4, 'local', 'Bragnan', '9999-01-01T00:00:00Z') ON CONFLICT DO NOTHING",
    )
    .bind(account)
    .bind(scope.tenant_id)
    .bind(ws)
    .bind(scope.user_id)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    let account: Uuid = sqlx::query_scalar("SELECT id FROM calendar_accounts WHERE kind = 'local'")
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)?;
    let cals = upsert_calendars(
        tx,
        scope,
        account,
        &[RemoteCalendar {
            remote_id: "local".into(),
            name: "Personal".into(),
            color: None,
            writable: true,
            time_zone: None,
            primary: true,
        }],
    )
    .await?;
    cals.into_iter()
        .next()
        .ok_or_else(|| Error::new(ErrorKind::Internal, "The calendar could not be made."))
}

/// A new account; the caller checked it at the service and passes what it found.
pub struct NewAccount {
    pub kind: Kind,
    pub label: String,
    pub url: Option<String>,
    pub username: Option<String>,
    pub secret: Option<Secret>,
    pub oauth_connection_id: Option<Uuid>,
}

/// What is sealed in an account's row.
#[derive(Serialize, Deserialize, zeroize::Zeroize, zeroize::ZeroizeOnDrop)]
pub struct Secret {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub password: Option<String>,
    /// An ICS address.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
}

/// The name of an account given none: the service, or for CalDAV the server's host
/// (`caldav.icloud.com`), which says more than the whole address.
fn fallback_label(kind: Kind, url: Option<&str>) -> String {
    let name = match kind {
        Kind::Google => "Google".to_owned(),
        Kind::Microsoft => "Outlook".to_owned(),
        Kind::Caldav => url
            .and_then(|u| url::Url::parse(u).ok())
            .and_then(|u| u.host_str().map(str::to_owned))
            .unwrap_or_else(|| "CalDAV".to_owned()),
        Kind::Ics => "ICS".to_owned(),
        Kind::Local => "Bragnan".to_owned(),
    };
    name.chars().take(80).collect()
}

fn clean_label(label: &str, fallback: &str) -> Result<String, Error> {
    let l = label.trim();
    let l = if l.is_empty() { fallback.trim() } else { l };
    let l: String = l.chars().filter(|c| !c.is_control()).collect();
    if l.is_empty() {
        return Err(Error::field("label", "required"));
    }
    if l.chars().count() > 80 {
        return Err(Error::field("label", "too_long"));
    }
    Ok(l)
}

pub async fn create_account(
    tx: &mut Tx,
    env: &Envelope,
    scope: Scope,
    new: NewAccount,
) -> Result<Account, Error> {
    let label = clean_label(&new.label, &fallback_label(new.kind, new.url.as_deref()))?;
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM calendar_accounts WHERE kind <> 'local'")
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)?;
    if count >= MAX_ACCOUNTS {
        return Err(Error::field("label", "too_many"));
    }
    let ws = personal_workspace(tx).await?;
    let id = Uuid::now_v7();
    let sealed = match &new.secret {
        Some(s) => {
            let plain = Zeroizing::new(serde_json::to_vec(s).map_err(Error::internal)?);
            Some(env.seal(scope.tenant_id, id, PURPOSE, &plain)?)
        }
        None => None,
    };
    sqlx::query(
        "INSERT INTO calendar_accounts (id, tenant_id, workspace_id, user_id, kind, label, url, username,
             key_version, wrapped_dek, ciphertext, oauth_connection_id)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)",
    )
    .bind(id)
    .bind(scope.tenant_id)
    .bind(ws)
    .bind(scope.user_id)
    .bind(new.kind.as_str())
    .bind(&label)
    .bind(&new.url)
    .bind(&new.username)
    .bind(sealed.as_ref().map(|s| s.key_version as i32))
    .bind(sealed.as_ref().map(|s| s.wrapped_dek.clone()))
    .bind(sealed.as_ref().map(|s| s.ciphertext.clone()))
    .bind(new.oauth_connection_id)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    audit(
        tx,
        AuditEntry {
            tenant_id: Some(scope.tenant_id),
            actor_type: "user",
            actor_id: Some(scope.user_id),
            target_type: Some("calendar_account"),
            target_id: Some(id.to_string()),
            metadata: serde_json::json!({ "kind": new.kind.as_str() }),
            ..AuditEntry::new("calendar.account.created", "success")
        },
    )
    .await?;
    get_account(tx, id).await
}

/// The sealed secret of an account, opened for one request.
pub async fn secret(db: &Db, env: &Envelope, scope: Scope, id: Uuid) -> Result<Secret, Error> {
    let mut tx = db.scoped(scope).await?;
    let row: (Option<i32>, Option<Vec<u8>>, Option<Vec<u8>>) =
        sqlx::query_as("SELECT key_version, wrapped_dek, ciphertext FROM calendar_accounts WHERE id = $1")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(db_err)?
            .ok_or_else(Error::not_found)?;
    tx.commit().await.map_err(db_err)?;
    let (Some(v), Some(dek), Some(ct)) = row else {
        return Ok(Secret {
            password: None,
            url: None,
        });
    };
    let plain = env.open(
        scope.tenant_id,
        id,
        PURPOSE,
        &Sealed {
            key_version: v as u32,
            wrapped_dek: dek,
            ciphertext: ct,
        },
    )?;
    serde_json::from_slice(&plain)
        .map_err(|_| Error::new(ErrorKind::Internal, "The account could not be decrypted."))
}

/// Renames an account, or gives it a new password or sign-in; `None` keeps the current value.
pub async fn update_account(
    tx: &mut Tx,
    env: &Envelope,
    scope: Scope,
    id: Uuid,
    label: Option<&str>,
    secret: Option<Secret>,
    oauth_connection_id: Option<Uuid>,
) -> Result<Account, Error> {
    let current = get_account(tx, id).await?;
    let label = match label {
        Some(l) => clean_label(l, &current.label)?,
        None => current.label.clone(),
    };
    sqlx::query("UPDATE calendar_accounts SET label = $2, updated_at = now() WHERE id = $1")
        .bind(id)
        .bind(&label)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    if let Some(s) = secret {
        let plain = Zeroizing::new(serde_json::to_vec(&s).map_err(Error::internal)?);
        let sealed = env.seal(scope.tenant_id, id, PURPOSE, &plain)?;
        sqlx::query(
            "UPDATE calendar_accounts SET key_version = $2, wrapped_dek = $3, ciphertext = $4, status = 'ok',
                 failures = 0, next_sync_at = now() WHERE id = $1",
        )
        .bind(id)
        .bind(sealed.key_version as i32)
        .bind(&sealed.wrapped_dek)
        .bind(&sealed.ciphertext)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    }
    if let Some(c) = oauth_connection_id {
        sqlx::query(
            "UPDATE calendar_accounts SET oauth_connection_id = $2, status = 'ok', failures = 0, next_sync_at = now()
             WHERE id = $1",
        )
        .bind(id)
        .bind(c)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    }
    get_account(tx, id).await
}

/// Removes an account with its calendars and events (never the person's own calendar).
pub async fn delete_account(tx: &mut Tx, scope: Scope, id: Uuid) -> Result<Account, Error> {
    let a = get_account(tx, id).await?;
    if a.kind() == Kind::Local {
        return Err(Error::new(
            ErrorKind::Conflict,
            "Your own calendar cannot be removed.",
        ));
    }
    sqlx::query("DELETE FROM calendar_accounts WHERE id = $1")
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
            target_type: Some("calendar_account"),
            target_id: Some(id.to_string()),
            metadata: serde_json::json!({ "kind": a.kind }),
            ..AuditEntry::new("calendar.account.removed", "success")
        },
    )
    .await?;
    Ok(a)
}

/// Records a sync's outcome and when to try again: soon after a success, later and later after
/// failures (doubling from ten minutes, at most twelve hours).
pub async fn record_sync(tx: &mut Tx, account: &Account, outcome: Result<(), &str>) -> Result<(), Error> {
    let every = if account.kind() == Kind::Ics {
        ICS_EVERY
    } else {
        SYNC_EVERY
    };
    match outcome {
        Ok(()) => {
            sqlx::query(
                "UPDATE calendar_accounts SET status = 'ok', failures = 0, synced_at = now(),
                     next_sync_at = now() + $2, updated_at = now() WHERE id = $1",
            )
            .bind(account.id)
            .bind(every)
            .execute(&mut **tx)
            .await
            .map_err(db_err)?;
        }
        Err(code) => {
            let failures = account.failures.saturating_add(1).min(30);
            let wait = backoff(every, failures);
            sqlx::query(
                "UPDATE calendar_accounts SET status = $2, failures = $3, next_sync_at = now() + $4,
                     updated_at = now() WHERE id = $1",
            )
            .bind(account.id)
            .bind(code)
            .bind(failures)
            .bind(wait)
            .execute(&mut **tx)
            .await
            .map_err(db_err)?;
        }
    }
    Ok(())
}

/// How long to wait after `failures` failures in a row.
pub fn backoff(every: time::Duration, failures: i32) -> time::Duration {
    let factor = 2i64.saturating_pow(failures.clamp(0, 20) as u32);
    let secs = every.whole_seconds().saturating_mul(factor);
    time::Duration::seconds(secs).min(MAX_BACKOFF)
}

/// Accounts whose sync is due, all people (system path for the worker), oldest first.
pub async fn due(db: &Db, limit: i64) -> Result<Vec<(Scope, Uuid)>, Error> {
    let rows: Vec<(Uuid, Uuid, Uuid)> = sqlx::query_as(
        "SELECT tenant_id, user_id, id FROM calendar_accounts
         WHERE kind <> 'local' AND next_sync_at <= now() ORDER BY next_sync_at LIMIT $1",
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

pub async fn list_calendars(tx: &mut Tx) -> Result<Vec<Calendar>, Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {CALENDAR_COLUMNS} FROM calendar_calendars ORDER BY is_primary DESC, name"
    )))
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

pub async fn calendars_of(tx: &mut Tx, account: Uuid) -> Result<Vec<Calendar>, Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {CALENDAR_COLUMNS} FROM calendar_calendars WHERE account_id = $1 ORDER BY is_primary DESC, name"
    )))
    .bind(account)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

pub async fn get_calendar(tx: &mut Tx, id: Uuid) -> Result<Calendar, Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {CALENDAR_COLUMNS} FROM calendar_calendars WHERE id = $1"
    )))
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?
    .ok_or_else(Error::not_found)
}

fn clean_color(c: Option<&str>) -> Option<String> {
    let c = c?.trim().to_ascii_lowercase();
    let hex = c.strip_prefix('#')?;
    // `#rrggbbaa` (Apple) loses its alpha.
    let hex = hex.get(..6)?;
    hex.chars()
        .all(|ch| ch.is_ascii_hexdigit())
        .then(|| format!("#{hex}"))
}

/// The account's calendars as the service lists them now: new ones are added (shown), gone ones
/// are removed with their events, the others keep the person's choices.
pub async fn upsert_calendars(
    tx: &mut Tx,
    scope: Scope,
    account: Uuid,
    remote: &[RemoteCalendar],
) -> Result<Vec<Calendar>, Error> {
    let ws = personal_workspace(tx).await?;
    let keep: Vec<String> = remote
        .iter()
        .take(MAX_CALENDARS)
        .map(|c| c.remote_id.clone())
        .collect();
    sqlx::query("DELETE FROM calendar_calendars WHERE account_id = $1 AND NOT (remote_id = ANY ($2))")
        .bind(account)
        .bind(&keep)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    for c in remote.iter().take(MAX_CALENDARS) {
        let name: String = c
            .name
            .trim()
            .chars()
            .filter(|c| !c.is_control())
            .take(200)
            .collect();
        let name = if name.is_empty() {
            "Calendar".to_owned()
        } else {
            name
        };
        sqlx::query(
            "INSERT INTO calendar_calendars (id, tenant_id, workspace_id, user_id, account_id, remote_id, name, color,
                 writable, is_primary, time_zone)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)
             ON CONFLICT (account_id, remote_id) DO UPDATE SET name = EXCLUDED.name,
                 color = coalesce(EXCLUDED.color, calendar_calendars.color), writable = EXCLUDED.writable,
                 is_primary = EXCLUDED.is_primary, time_zone = EXCLUDED.time_zone",
        )
        .bind(Uuid::now_v7())
        .bind(scope.tenant_id)
        .bind(ws)
        .bind(scope.user_id)
        .bind(account)
        .bind(&c.remote_id)
        .bind(&name)
        .bind(clean_color(c.color.as_deref()))
        .bind(c.writable)
        .bind(c.primary)
        .bind(c.time_zone.as_deref().filter(|z| z.len() <= 80))
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    }
    calendars_of(tx, account).await
}

/// The person shows or hides a calendar, or gives it a colour.
pub async fn set_calendar(
    tx: &mut Tx,
    id: Uuid,
    shown: Option<bool>,
    color: Option<&str>,
) -> Result<Calendar, Error> {
    let color = match color {
        Some(c) => Some(clean_color(Some(c)).ok_or_else(|| Error::field("color", "invalid"))?),
        None => None,
    };
    sqlx::query(
        "UPDATE calendar_calendars SET shown = coalesce($2, shown), color = coalesce($3, color) WHERE id = $1",
    )
    .bind(id)
    .bind(shown)
    .bind(color)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    get_calendar(tx, id).await
}

/// Where the last sync stopped (and, for Graph, the range its delta link covers).
pub async fn set_sync_state(
    tx: &mut Tx,
    calendar: Uuid,
    state: Option<&str>,
    window: Option<(OffsetDateTime, OffsetDateTime)>,
) -> Result<(), Error> {
    sqlx::query(
        "UPDATE calendar_calendars SET sync_state = $2, window_start = $3, window_end = $4 WHERE id = $1",
    )
    .bind(calendar)
    .bind(state.filter(|s| s.len() <= 4000))
    .bind(window.map(|w| w.0))
    .bind(window.map(|w| w.1))
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(())
}

/// An event as stored.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Event {
    pub id: Uuid,
    pub calendar_id: Uuid,
    pub remote_id: String,
    pub resource: Option<String>,
    pub uid: Option<String>,
    pub etag: Option<String>,
    pub title: String,
    pub description: Option<String>,
    pub location: Option<String>,
    pub all_day: bool,
    pub starts_at: OffsetDateTime,
    pub ends_at: OffsetDateTime,
    pub start_date: Option<time::Date>,
    pub end_date: Option<time::Date>,
    pub time_zone: Option<String>,
    pub rrule: Option<String>,
    pub rdates: Vec<OffsetDateTime>,
    pub exdates: Vec<OffsetDateTime>,
    pub recurrence_id: Option<OffsetDateTime>,
    pub status: String,
    pub raw: Option<String>,
}

const EVENT_COLUMNS: &str =
    "id, calendar_id, remote_id, resource, uid, etag, title, description, location, all_day,
     starts_at, ends_at, start_date, end_date, time_zone, rrule, rdates, exdates, recurrence_id, status, raw";

fn to_time_date(d: jiff::civil::Date) -> Option<time::Date> {
    time::Date::from_calendar_date(
        i32::from(d.year()),
        time::Month::try_from(d.month() as u8).ok()?,
        d.day() as u8,
    )
    .ok()
}

fn to_jiff_date(d: time::Date) -> Option<jiff::civil::Date> {
    jiff::civil::Date::new(d.year() as i16, u8::from(d.month()) as i8, d.day() as i8).ok()
}

impl Event {
    pub fn start(&self) -> EventTime {
        match self.start_date.and_then(to_jiff_date) {
            Some(d) if self.all_day => EventTime::Date(d),
            _ => EventTime::At(self.starts_at),
        }
    }

    pub fn end(&self) -> EventTime {
        match self.end_date.and_then(to_jiff_date) {
            Some(d) if self.all_day => EventTime::Date(d),
            _ => EventTime::At(self.ends_at),
        }
    }

    pub fn series(&self) -> Option<Series<'_>> {
        self.rrule.as_deref().map(|rrule| Series {
            start: self.start(),
            end: self.end(),
            time_zone: self.time_zone.as_deref(),
            rrule,
            rdates: &self.rdates,
            exdates: &self.exdates,
        })
    }
}

/// The end of a series' last occurrence, when it ends (`COUNT` or `UNTIL`) within what can be
/// expanded; `None` for a series that goes on.
fn repeats_until(e: &RemoteEvent) -> Option<OffsetDateTime> {
    let rule = e.rrule.as_deref()?;
    let upper = rule.to_ascii_uppercase();
    if !upper.contains("COUNT=") && !upper.contains("UNTIL=") {
        return None;
    }
    let s = Series {
        start: e.start,
        end: e.end,
        time_zone: e.time_zone.as_deref(),
        rrule: rule,
        rdates: &e.rdates,
        exdates: &[],
    };
    let from = e.start.instant() - time::Duration::days(1);
    let all = recur::occurrences(&s, from, from + time::Duration::days(366 * 30));
    if all.len() >= usize::from(recur::MAX_OCCURRENCES) {
        return None;
    }
    let last_rdate = e.rdates.iter().max().copied();
    let last = all.last().map(|(_, end)| end.instant());
    match (last, last_rdate) {
        (Some(a), Some(b)) => Some(a.max(b + (e.end.instant() - e.start.instant()))),
        (a, b) => a.or(b),
    }
}

/// Saves events of a calendar as the service gives them (added or changed).
pub async fn upsert_events(
    tx: &mut Tx,
    scope: Scope,
    calendar: Uuid,
    events: &[RemoteEvent],
) -> Result<(), Error> {
    if events.is_empty() {
        return Ok(());
    }
    let ws = personal_workspace(tx).await?;
    for e in events {
        let (start_date, end_date) = match (e.start, e.end) {
            (EventTime::Date(s), EventTime::Date(en)) => (to_time_date(s), to_time_date(en)),
            _ => (None, None),
        };
        let raw = e.raw.as_deref().filter(|r| r.len() <= 262_144);
        sqlx::query(
            "INSERT INTO calendar_events (id, tenant_id, workspace_id, user_id, calendar_id, remote_id, resource, uid,
                 etag, title, description, location, all_day, starts_at, ends_at, start_date, end_date, time_zone,
                 rrule, rdates, exdates, recurrence_id, repeats_until, status, raw)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, $18, $19, $20, $21,
                 $22, $23, $24, $25)
             ON CONFLICT (calendar_id, remote_id) DO UPDATE SET resource = EXCLUDED.resource, uid = EXCLUDED.uid,
                 etag = EXCLUDED.etag, title = EXCLUDED.title, description = EXCLUDED.description,
                 location = EXCLUDED.location, all_day = EXCLUDED.all_day, starts_at = EXCLUDED.starts_at,
                 ends_at = EXCLUDED.ends_at, start_date = EXCLUDED.start_date, end_date = EXCLUDED.end_date,
                 time_zone = EXCLUDED.time_zone, rrule = EXCLUDED.rrule, rdates = EXCLUDED.rdates,
                 exdates = EXCLUDED.exdates, recurrence_id = EXCLUDED.recurrence_id,
                 repeats_until = EXCLUDED.repeats_until, status = EXCLUDED.status, raw = EXCLUDED.raw,
                 updated_at = now()",
        )
        .bind(Uuid::now_v7())
        .bind(scope.tenant_id)
        .bind(ws)
        .bind(scope.user_id)
        .bind(calendar)
        .bind(e.remote_id.chars().take(2100).collect::<String>())
        .bind(e.resource.as_deref().filter(|r| r.len() <= 2000))
        .bind(e.uid.as_deref())
        .bind(e.etag.as_deref().filter(|t| t.len() <= 500))
        .bind(e.title.chars().take(300).collect::<String>())
        .bind(e.description.as_deref().map(|d| d.chars().take(8000).collect::<String>()))
        .bind(e.location.as_deref().map(|d| d.chars().take(500).collect::<String>()))
        .bind(e.start.is_date())
        .bind(e.start.instant())
        .bind(e.end.instant().max(e.start.instant()))
        .bind(start_date)
        .bind(end_date)
        .bind(e.time_zone.as_deref().filter(|z| z.len() <= 80))
        .bind(e.rrule.as_deref())
        .bind(e.rdates.iter().take(1000).copied().collect::<Vec<_>>())
        .bind(e.exdates.iter().take(1000).copied().collect::<Vec<_>>())
        .bind(e.recurrence_id)
        .bind(repeats_until(e))
        .bind(e.status.as_str())
        .bind(raw)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    }
    Ok(())
}

/// Removes events of a calendar by their service ids.
pub async fn delete_remote(tx: &mut Tx, calendar: Uuid, remote_ids: &[String]) -> Result<(), Error> {
    if remote_ids.is_empty() {
        return Ok(());
    }
    sqlx::query("DELETE FROM calendar_events WHERE calendar_id = $1 AND remote_id = ANY ($2)")
        .bind(calendar)
        .bind(remote_ids)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    Ok(())
}

/// Removes the events stored in the CalDAV resources `hrefs` (a series and its overrides),
/// except those in `keep` (saved again right after: they keep their id).
pub async fn delete_resources(
    tx: &mut Tx,
    calendar: Uuid,
    hrefs: &[String],
    keep: &[String],
) -> Result<(), Error> {
    if hrefs.is_empty() {
        return Ok(());
    }
    sqlx::query(
        "DELETE FROM calendar_events WHERE calendar_id = $1 AND resource = ANY ($2) AND NOT (remote_id = ANY ($3))",
    )
    .bind(calendar)
    .bind(hrefs)
    .bind(keep)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    Ok(())
}

/// Forgets every event of a calendar but those in `keep` (a full sync: the events it found are
/// saved again right after and keep their id).
pub async fn clear_events(tx: &mut Tx, calendar: Uuid, keep: &[String]) -> Result<(), Error> {
    sqlx::query("DELETE FROM calendar_events WHERE calendar_id = $1 AND NOT (remote_id = ANY ($2))")
        .bind(calendar)
        .bind(keep)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    Ok(())
}

/// The ETag of every CalDAV resource of a calendar.
pub async fn resource_etags(tx: &mut Tx, calendar: Uuid) -> Result<HashMap<String, Option<String>>, Error> {
    let rows: Vec<(String, Option<String>)> = sqlx::query_as(
        "SELECT DISTINCT ON (resource) resource, etag FROM calendar_events
         WHERE calendar_id = $1 AND resource IS NOT NULL ORDER BY resource, recurrence_id NULLS FIRST",
    )
    .bind(calendar)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(rows.into_iter().collect())
}

pub async fn get_event(tx: &mut Tx, id: Uuid) -> Result<Event, Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {EVENT_COLUMNS} FROM calendar_events WHERE id = $1"
    )))
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?
    .ok_or_else(Error::not_found)
}

/// One occurrence in a range: a single event, or one of a series.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
#[schema(as = CalendarOccurrence)]
pub struct Occurrence {
    /// The event (for a series: the series; changing it changes every occurrence).
    pub event_id: Uuid,
    pub calendar_id: Uuid,
    pub title: String,
    pub description: Option<String>,
    pub location: Option<String>,
    pub all_day: bool,
    /// Instants (UTC). For an all-day event: midnight UTC of `start_date` and `end_date`.
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime)]
    pub start: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime)]
    pub end: OffsetDateTime,
    /// All-day events: the first day and the day after the last (`YYYY-MM-DD`).
    pub start_date: Option<String>,
    pub end_date: Option<String>,
    /// The zone the event was written in.
    pub time_zone: Option<String>,
    /// One of a series.
    pub recurring: bool,
    /// `confirmed` or `tentative`.
    pub status: String,
    /// It can be changed and deleted.
    pub writable: bool,
}

fn date_str(t: EventTime) -> Option<String> {
    match t {
        EventTime::Date(d) => Some(d.to_string()),
        EventTime::At(_) => None,
    }
}

/// The occurrences of shown calendars (or of `only`) overlapping `[from, to)`, sorted. All-day
/// events within a day of the range are included: the viewer places them in their own days.
/// Returns whether the list was cut at [`MAX_RANGE_OCCURRENCES`].
pub async fn range(
    tx: &mut Tx,
    from: OffsetDateTime,
    to: OffsetDateTime,
    only: Option<&[Uuid]>,
) -> Result<(Vec<Occurrence>, bool), Error> {
    if to <= from || to - from > MAX_RANGE {
        return Err(Error::field("to", "invalid"));
    }
    let day = time::Duration::days(1);
    let (wide_from, wide_to) = (from - day, to + day);
    let rows: Vec<(Uuid, bool)> = sqlx::query_as(
        "SELECT id, writable FROM calendar_calendars WHERE ($1::uuid[] IS NULL AND shown) OR id = ANY ($1)",
    )
    .bind(only.map(<[Uuid]>::to_vec))
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    let writable: HashMap<Uuid, bool> = rows.iter().copied().collect();
    let ids: Vec<Uuid> = rows.into_iter().map(|(id, _)| id).collect();
    let events: Vec<Event> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {EVENT_COLUMNS} FROM calendar_events
         WHERE calendar_id = ANY ($1) AND starts_at < $3
           AND ((rrule IS NULL AND ends_at > $2 OR (rrule IS NULL AND ends_at = starts_at AND starts_at >= $2))
                OR (rrule IS NOT NULL AND (repeats_until IS NULL OR repeats_until > $2)))
         ORDER BY starts_at LIMIT 20000"
    )))
    .bind(&ids)
    .bind(wide_from)
    .bind(wide_to)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    // Overrides of the series found, wherever they moved to: their occurrence is replaced.
    let uids: Vec<String> = events
        .iter()
        .filter(|e| e.rrule.is_some())
        .filter_map(|e| e.uid.clone())
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    let overridden: Vec<(Uuid, String, OffsetDateTime)> = if uids.is_empty() {
        Vec::new()
    } else {
        sqlx::query_as(
            "SELECT calendar_id, uid, recurrence_id FROM calendar_events
             WHERE calendar_id = ANY ($1) AND uid = ANY ($2) AND recurrence_id IS NOT NULL",
        )
        .bind(&ids)
        .bind(&uids)
        .fetch_all(&mut **tx)
        .await
        .map_err(db_err)?
    };
    let replaced: HashSet<(Uuid, &str, i64)> = overridden
        .iter()
        .map(|(c, u, r)| (*c, u.as_str(), r.unix_timestamp()))
        .collect();

    let mut out = Vec::new();
    let mut cut = false;
    let push = |e: &Event, start: EventTime, end: EventTime, recurring: bool, out: &mut Vec<Occurrence>| {
        out.push(Occurrence {
            event_id: e.id,
            calendar_id: e.calendar_id,
            title: e.title.clone(),
            description: e.description.clone(),
            location: e.location.clone(),
            all_day: start.is_date(),
            start: start.instant(),
            end: end.instant(),
            start_date: date_str(start),
            end_date: date_str(end),
            time_zone: e.time_zone.clone(),
            recurring,
            status: e.status.clone(),
            writable: writable.get(&e.calendar_id).copied().unwrap_or(false),
        });
    };
    for e in &events {
        if e.status == "cancelled" {
            continue;
        }
        match e.series() {
            None => {
                let (s, en) = (e.start(), e.end());
                let (lo, hi) = if s.is_date() {
                    (wide_from, wide_to)
                } else {
                    (from, to)
                };
                let length_zero = en.instant() == s.instant();
                if s.instant() < hi && (en.instant() > lo || (length_zero && s.instant() >= lo)) {
                    push(e, s, en, e.recurrence_id.is_some(), &mut out);
                }
            }
            Some(series) => {
                let (lo, hi) = if series.start.is_date() {
                    (wide_from, wide_to)
                } else {
                    (from, to)
                };
                for (s, en) in recur::occurrences(&series, lo, hi) {
                    let key = (
                        e.calendar_id,
                        e.uid.as_deref().unwrap_or(""),
                        s.instant().unix_timestamp(),
                    );
                    if e.uid.is_some() && replaced.contains(&key) {
                        continue;
                    }
                    push(e, s, en, true, &mut out);
                }
            }
        }
        if out.len() >= MAX_RANGE_OCCURRENCES {
            cut = true;
            break;
        }
    }
    out.sort_by_key(|o| (o.start, o.event_id));
    out.truncate(MAX_RANGE_OCCURRENCES);
    Ok((out, cut))
}

/// The occurrence of `event` that starts at `at` exists (a series' or the event itself).
pub fn starts_at(e: &Event, at: OffsetDateTime) -> bool {
    match e.series() {
        None => e.starts_at == at,
        Some(s) => recur::occurrences(
            &s,
            at - time::Duration::minutes(1),
            at + time::Duration::minutes(1),
        )
        .iter()
        .any(|(st, _)| st.instant() == at),
    }
}

/// The date of an instant (UTC), for all-day events.
pub fn utc_date(t: OffsetDateTime) -> jiff::civil::Date {
    instant_date(t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backoff_doubles_up_to_twelve_hours() {
        let every = time::Duration::minutes(10);
        assert_eq!(backoff(every, 0), every);
        assert_eq!(backoff(every, 1), time::Duration::minutes(20));
        assert_eq!(backoff(every, 3), time::Duration::minutes(80));
        assert_eq!(backoff(every, 30), MAX_BACKOFF);
    }

    #[test]
    fn colours_are_normalised() {
        assert_eq!(clean_color(Some("#FF8800FF")).as_deref(), Some("#ff8800"));
        assert_eq!(clean_color(Some("#abc")), None);
        assert_eq!(clean_color(Some("red")), None);
    }

    #[test]
    fn an_account_without_a_name_takes_the_service_or_the_host() {
        assert_eq!(
            fallback_label(Kind::Caldav, Some("https://caldav.icloud.com/")),
            "caldav.icloud.com"
        );
        assert_eq!(
            fallback_label(Kind::Caldav, Some("https://cloud.example.org/remote.php/dav")),
            "cloud.example.org"
        );
        assert_eq!(fallback_label(Kind::Caldav, None), "CalDAV");
        assert_eq!(fallback_label(Kind::Google, None), "Google");
        assert_eq!(clean_label("  Work ", "x").ok().as_deref(), Some("Work"));
        assert_eq!(
            clean_label("", "caldav.icloud.com").ok().as_deref(),
            Some("caldav.icloud.com")
        );
    }
}
