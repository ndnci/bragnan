//! One account brought up to date: its calendars listed again, then each calendar's events read
//! incrementally where the service allows. The outcome is recorded on the account with the time
//! of the next try (backoff after failures). Two syncs of one account never run together.

use std::collections::HashSet;

use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{Db, Scope, db_err, sqlx};
use bragnan_vault::Envelope;
use jiff::tz::TimeZone;
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::caldav::{self, Conn};
use crate::store::{self, Account, Calendar};
use crate::{Failure, Kind, Settings, google, graph, ical, ics};

/// How long a sync may hold its claim on an account.
const CLAIM: time::Duration = time::Duration::minutes(5);

/// What a sync of one account did.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Outcome {
    pub calendars: usize,
    pub changed: usize,
    pub removed: usize,
    /// Another sync of this account was running: nothing was done.
    pub skipped: bool,
}

/// A valid access token for a Google or Microsoft account.
pub async fn access_token(
    db: &Db,
    env: &Envelope,
    settings: &Settings,
    scope: Scope,
    account: &Account,
) -> Result<Zeroizing<String>, Failure> {
    let connection = account.oauth_connection_id.ok_or(Failure::NeedsSignIn)?;
    bragnan_oauth::connections::access_token(db, env, &settings.oauth, scope, connection)
        .await
        .map_err(|e| match e.kind {
            ErrorKind::Conflict | ErrorKind::NotFound => Failure::NeedsSignIn,
            _ => Failure::Unreachable,
        })
}

/// The CalDAV user name and opened password of an account.
pub async fn caldav_login(
    db: &Db,
    env: &Envelope,
    scope: Scope,
    account: &Account,
) -> Result<(String, Zeroizing<String>), Error> {
    let s = store::secret(db, env, scope, account.id).await?;
    let password = Zeroizing::new(s.password.clone().unwrap_or_default());
    Ok((account.username.clone().unwrap_or_default(), password))
}

async fn claim(db: &Db, scope: Scope, id: Uuid) -> Result<bool, Error> {
    let mut tx = db.scoped(scope).await?;
    let n = sqlx::query(
        "UPDATE calendar_accounts SET syncing_until = now() + $2
         WHERE id = $1 AND (syncing_until IS NULL OR syncing_until < now())",
    )
    .bind(id)
    .bind(CLAIM)
    .execute(&mut *tx)
    .await
    .map_err(db_err)?
    .rows_affected();
    tx.commit().await.map_err(db_err)?;
    Ok(n == 1)
}

async fn release(db: &Db, scope: Scope, id: Uuid) -> Result<(), Error> {
    let mut tx = db.scoped(scope).await?;
    sqlx::query("UPDATE calendar_accounts SET syncing_until = NULL WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    tx.commit().await.map_err(db_err)
}

/// Syncs an account now and records the outcome. A service failure is recorded on the account
/// and returned as `Err(Failure)` inside `Ok`; database errors are `Err`.
pub async fn account(
    db: &Db,
    env: &Envelope,
    settings: &Settings,
    scope: Scope,
    id: Uuid,
) -> Result<Result<Outcome, Failure>, Error> {
    let mut tx = db.scoped(scope).await?;
    let acc = store::get_account(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    if acc.kind() == Kind::Local {
        return Ok(Ok(Outcome::default()));
    }
    if !claim(db, scope, id).await? {
        return Ok(Ok(Outcome {
            skipped: true,
            ..Outcome::default()
        }));
    }
    let result = run(db, env, settings, scope, &acc).await;
    let recorded = async {
        let mut tx = db.scoped(scope).await?;
        let outcome = match &result {
            Ok(Ok(_)) => Ok(()),
            Ok(Err(f)) => Err(f.code()),
            Err(_) => Err("protocol"),
        };
        store::record_sync(&mut tx, &acc, outcome).await?;
        tx.commit().await.map_err(db_err)
    }
    .await;
    release(db, scope, id).await?;
    recorded?;
    if let Ok(Err(f)) = &result {
        tracing::info!(account = %id, kind = acc.kind, code = f.code(), "calendar sync failed");
    }
    result
}

async fn run(
    db: &Db,
    env: &Envelope,
    settings: &Settings,
    scope: Scope,
    acc: &Account,
) -> Result<Result<Outcome, Failure>, Error> {
    match acc.kind() {
        Kind::Local => Ok(Ok(Outcome::default())),
        Kind::Ics => sync_ics(db, env, settings, scope, acc).await,
        Kind::Google | Kind::Microsoft => {
            let token = match access_token(db, env, settings, scope, acc).await {
                Ok(t) => t,
                Err(f) => return Ok(Err(f)),
            };
            sync_oauth(db, settings, scope, acc, &token).await
        }
        Kind::Caldav => {
            let (user, password) = caldav_login(db, env, scope, acc).await?;
            let conn = Conn {
                settings,
                username: &user,
                password: &password,
            };
            sync_caldav(db, scope, acc, &conn).await
        }
    }
}

macro_rules! service {
    ($e:expr) => {
        match $e {
            Ok(v) => v,
            Err(f) => return Ok(Err(f)),
        }
    };
}

async fn save_calendars(
    db: &Db,
    scope: Scope,
    acc: &Account,
    remote: &[crate::RemoteCalendar],
) -> Result<Vec<Calendar>, Error> {
    let mut tx = db.scoped(scope).await?;
    let cals = store::upsert_calendars(&mut tx, scope, acc.id, remote).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(cals)
}

struct Applied {
    full: bool,
    upserts: Vec<crate::RemoteEvent>,
    deletes: Vec<String>,
    resources_gone: Vec<String>,
    state: Option<String>,
    window: Option<(time::OffsetDateTime, time::OffsetDateTime)>,
}

/// Saves what a calendar's sync found, in one transaction.
async fn apply(db: &Db, scope: Scope, cal: &Calendar, a: Applied, out: &mut Outcome) -> Result<(), Error> {
    let mut tx = db.scoped(scope).await?;
    let keep: Vec<String> = a.upserts.iter().map(|e| e.remote_id.clone()).collect();
    if a.full {
        store::clear_events(&mut tx, cal.id, &keep).await?;
    }
    store::delete_remote(&mut tx, cal.id, &a.deletes).await?;
    store::delete_resources(&mut tx, cal.id, &a.resources_gone, &keep).await?;
    store::upsert_events(&mut tx, scope, cal.id, &a.upserts).await?;
    store::set_sync_state(&mut tx, cal.id, a.state.as_deref(), a.window).await?;
    tx.commit().await.map_err(db_err)?;
    out.changed += a.upserts.len();
    out.removed += a.deletes.len() + a.resources_gone.len();
    Ok(())
}

async fn sync_oauth(
    db: &Db,
    settings: &Settings,
    scope: Scope,
    acc: &Account,
    token: &str,
) -> Result<Result<Outcome, Failure>, Error> {
    let google = acc.kind() == Kind::Google;
    let remote = if google {
        service!(google::calendars(settings, token).await)
    } else {
        service!(graph::calendars(settings, token).await)
    };
    let cals = save_calendars(db, scope, acc, &remote).await?;
    let mut out = Outcome {
        calendars: cals.len(),
        ..Outcome::default()
    };
    for cal in &cals {
        let applied = if google {
            let d = service!(
                google::sync(
                    settings,
                    token,
                    &cal.remote_id,
                    cal.time_zone.as_deref(),
                    cal.sync_state.as_deref()
                )
                .await
            );
            Applied {
                full: d.full,
                upserts: d.upserts,
                deletes: d.deletes,
                resources_gone: Vec::new(),
                state: d.state,
                window: None,
            }
        } else {
            let window = cal.window_start.zip(cal.window_end);
            let d = service!(
                graph::sync(settings, token, &cal.remote_id, cal.sync_state.as_deref(), window).await
            );
            Applied {
                full: d.full,
                upserts: d.upserts,
                deletes: d.deletes,
                resources_gone: Vec::new(),
                state: d.state,
                window: d.window,
            }
        };
        apply(db, scope, cal, applied, &mut out).await?;
    }
    Ok(Ok(out))
}

fn zone_of(cal: &Calendar) -> TimeZone {
    cal.time_zone
        .as_deref()
        .and_then(ical::zone)
        .map(|(_, z)| z)
        .unwrap_or(TimeZone::UTC)
}

/// The stored sync state of a CalDAV calendar: `sync:<token>` or `ctag:<ctag>`.
fn caldav_state(token: Option<&str>, ctag: Option<&str>) -> Option<String> {
    token
        .map(|t| format!("sync:{t}"))
        .or_else(|| ctag.map(|c| format!("ctag:{c}")))
}

async fn sync_caldav(
    db: &Db,
    scope: Scope,
    acc: &Account,
    conn: &Conn<'_>,
) -> Result<Result<Outcome, Failure>, Error> {
    let url = acc.url.clone().unwrap_or_default();
    let remote = service!(caldav::discover(conn, &url).await);
    let cals = save_calendars(db, scope, acc, &remote).await?;
    let mut out = Outcome {
        calendars: cals.len(),
        ..Outcome::default()
    };
    for cal in &cals {
        let zone = zone_of(cal);
        let state = cal.sync_state.as_deref();
        // Incremental: what changed since the token.
        if let Some(token) = state.and_then(|s| s.strip_prefix("sync:")) {
            let mut token = token.to_owned();
            let mut done = false;
            for _ in 0..20 {
                let Some(c) = service!(caldav::changes(conn, &cal.remote_id, &token).await) else {
                    break;
                };
                let events = service!(caldav::fetch(conn, &cal.remote_id, &c.changed, &zone).await);
                // A changed resource is replaced whole (its overrides may have gone).
                let mut gone = c.removed.clone();
                gone.extend(c.changed.iter().cloned());
                let next = c.token.clone().unwrap_or_else(|| token.clone());
                apply(
                    db,
                    scope,
                    cal,
                    Applied {
                        full: false,
                        upserts: events,
                        deletes: Vec::new(),
                        resources_gone: gone,
                        state: Some(format!("sync:{next}")),
                        window: None,
                    },
                    &mut out,
                )
                .await?;
                token = next;
                if !c.more {
                    done = true;
                    break;
                }
            }
            if done {
                continue;
            }
        }
        // Full comparison of ETags, unless the CTag says nothing changed.
        let (token, ctag) = service!(caldav::tokens(conn, &cal.remote_id).await);
        if let (Some(old), Some(now)) = (state.and_then(|s| s.strip_prefix("ctag:")), ctag.as_deref())
            && old == now
            && token.is_none()
        {
            continue;
        }
        let remote_etags = service!(caldav::etags(conn, &cal.remote_id).await);
        let mut tx = db.scoped(scope).await?;
        let known = store::resource_etags(&mut tx, cal.id).await?;
        tx.commit().await.map_err(db_err)?;
        let changed: Vec<String> = remote_etags
            .iter()
            .filter(|(href, etag)| known.get(*href).is_none_or(|k| k != *etag || etag.is_none()))
            .map(|(h, _)| h.clone())
            .collect();
        let present: HashSet<&String> = remote_etags.keys().collect();
        let mut gone: Vec<String> = known.keys().filter(|h| !present.contains(h)).cloned().collect();
        let events = service!(caldav::fetch(conn, &cal.remote_id, &changed, &zone).await);
        gone.extend(changed.iter().cloned());
        apply(
            db,
            scope,
            cal,
            Applied {
                full: false,
                upserts: events,
                deletes: Vec::new(),
                resources_gone: gone,
                state: caldav_state(token.as_deref(), ctag.as_deref()),
                window: None,
            },
            &mut out,
        )
        .await?;
    }
    Ok(Ok(out))
}

async fn sync_ics(
    db: &Db,
    env: &Envelope,
    settings: &Settings,
    scope: Scope,
    acc: &Account,
) -> Result<Result<Outcome, Failure>, Error> {
    let secret = store::secret(db, env, scope, acc.id).await?;
    let url = Zeroizing::new(secret.url.clone().unwrap_or_default());
    let mut tx = db.scoped(scope).await?;
    let existing = store::calendars_of(&mut tx, acc.id).await?;
    tx.commit().await.map_err(db_err)?;
    let etag = existing.first().and_then(|c| c.sync_state.clone());
    let Some(feed) = service!(ics::fetch(settings, &url, etag.as_deref()).await) else {
        return Ok(Ok(Outcome {
            calendars: existing.len(),
            ..Outcome::default()
        }));
    };
    let cals = save_calendars(db, scope, acc, std::slice::from_ref(&feed.calendar)).await?;
    let mut out = Outcome {
        calendars: cals.len(),
        ..Outcome::default()
    };
    if let Some(cal) = cals.first() {
        apply(
            db,
            scope,
            cal,
            Applied {
                full: true,
                upserts: feed.events,
                deletes: Vec::new(),
                resources_gone: Vec::new(),
                state: feed.etag,
                window: None,
            },
            &mut out,
        )
        .await?;
    }
    Ok(Ok(out))
}

/// Syncs the accounts whose time has come (the worker's tick). Failures are recorded on each
/// account; other accounts go on.
/// `by` gives the settings of each person: their way out.
pub async fn due<F>(db: &Db, env: &Envelope, limit: i64, by: impl Fn(Scope) -> F) -> Result<usize, Error>
where
    F: Future<Output = Result<Settings, Error>>,
{
    let due = store::due(db, limit).await?;
    let n = due.len();
    for (scope, id) in due {
        let done = match by(scope).await {
            Ok(settings) => account(db, env, &settings, scope, id).await.map(drop),
            Err(e) => Err(e),
        };
        if let Err(e) = done {
            tracing::warn!(account = %id, error = %e.message, "calendar sync error");
        }
    }
    Ok(n)
}

/// The error a person sees for a failed sync.
pub fn failure_error(f: Failure) -> Error {
    match f {
        Failure::AuthFailed => Error::field("password", "auth_failed"),
        other => Error::field("account", other.code()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caldav_state_prefers_the_sync_token() {
        assert_eq!(caldav_state(Some("t1"), Some("c1")).as_deref(), Some("sync:t1"));
        assert_eq!(caldav_state(None, Some("c1")).as_deref(), Some("ctag:c1"));
        assert_eq!(caldav_state(None, None), None);
        let _ = Error::new(ErrorKind::Internal, "x");
    }
}
