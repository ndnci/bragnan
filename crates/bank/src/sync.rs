//! One source brought up to date.

use bragnan_core::error::Error;
use bragnan_db::{Db, Scope, db_err, sqlx};
use bragnan_vault::Envelope;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::store::{self, Source};
use crate::{Failure, Kind, Seen, Settings, enable, simplefin};

/// A look that never came back lets another one begin after this long.
const CLAIM: Duration = Duration::minutes(20);
/// Days read again each time: a bank writes some lines late.
const OVERLAP: Duration = Duration::days(10);

/// Reads a source now and records how it went. The failure of a service is on the source, and in `Ok(Err(_))`.
pub async fn source(
    db: &Db,
    env: &Envelope,
    settings: &Settings,
    scope: Scope,
    id: Uuid,
) -> Result<Result<(), Failure>, Error> {
    let mut tx = db.scoped(scope).await?;
    let s = store::source(&mut tx, id).await?;
    let claimed = sqlx::query(
        "UPDATE bank_sources SET syncing_until = now() + $2
         WHERE id = $1 AND kind <> 'file' AND status <> 'waiting' AND (syncing_until IS NULL OR syncing_until < now())",
    )
    .bind(id)
    .bind(CLAIM)
    .execute(&mut *tx)
    .await
    .map_err(db_err)?
    .rows_affected();
    tx.commit().await.map_err(db_err)?;
    // A file is read once, and somebody else is on it.
    if claimed == 0 {
        return Ok(Ok(()));
    }
    let done = read(db, env, settings, scope, &s).await;
    let mut tx = db.scoped(scope).await?;
    let outcome = match &done {
        Ok(Ok(_)) => Ok(()),
        Ok(Err(f)) => Err(f.code()),
        Err(_) => Err("protocol"),
    };
    store::record(&mut tx, id, s.failures, outcome).await?;
    if let Ok(Ok(Partly(true))) = &done {
        store::mark(&mut tx, id, Failure::NeedsSignIn.code()).await?;
    }
    tx.commit().await.map_err(db_err)?;
    if let Ok(Err(f)) = &done {
        tracing::info!(source = %id, kind = s.kind, code = f.code(), "the bank could not be read");
    }
    done.map(|d| d.map(drop))
}

/// Whether one of the banks of the source was left out.
struct Partly(bool);

async fn read(
    db: &Db,
    env: &Envelope,
    settings: &Settings,
    scope: Scope,
    s: &Source,
) -> Result<Result<Partly, Failure>, Error> {
    let seen = match s.kind() {
        Kind::File => return Ok(Ok(Partly(false))),
        Kind::Simplefin => simple(db, env, settings, scope, s).await?,
        Kind::Enable => european(db, env, settings, scope, s).await?,
    };
    let seen = match seen {
        Ok(s) => s,
        Err(f) => return Ok(Err(f)),
    };
    let mut tx = db.scoped(scope).await?;
    for a in &seen.accounts {
        store::keep_account(&mut tx, scope, s.id, a).await?;
    }
    tx.commit().await.map_err(db_err)?;
    Ok(Ok(Partly(seen.one_needs_sign_in)))
}

async fn simple(
    db: &Db,
    env: &Envelope,
    settings: &Settings,
    scope: Scope,
    s: &Source,
) -> Result<Result<Seen, Failure>, Error> {
    let mut tx = db.scoped(scope).await?;
    let access = store::access(&mut tx, env, scope, s.id).await?;
    tx.commit().await.map_err(db_err)?;
    let Some(access) = access else {
        return Ok(Err(Failure::AuthFailed));
    };
    let oldest = OffsetDateTime::now_utc() - simplefin::LONGEST;
    let from = s.synced_at.map_or(oldest, |at| (at - OVERLAP).max(oldest));
    Ok(simplefin::read(settings, &access, from.date()).await)
}

async fn european(
    db: &Db,
    env: &Envelope,
    settings: &Settings,
    scope: Scope,
    s: &Source,
) -> Result<Result<Seen, Failure>, Error> {
    let mut tx = db.scoped(scope).await?;
    let key = store::key(&mut tx, env, scope).await?;
    let mut accounts = store::handles(&mut tx, s.id).await?;
    tx.commit().await.map_err(db_err)?;
    let Some(key) = key else {
        return Ok(Err(Failure::AuthFailed));
    };
    let over = s.valid_until.is_some_and(|u| u <= OffsetDateTime::now_utc());
    if accounts.is_empty() || over {
        return Ok(Err(Failure::NeedsSignIn));
    }
    let from = s.synced_at.map(|at| (at - OVERLAP).date());
    for a in &mut accounts {
        let handle = a.handle.clone().unwrap_or_default();
        let balance = match enable::balance(settings, &key, &handle).await {
            Ok(b) => b,
            // Some accounts have no balance to give: their lines count all the same.
            Err(Failure::Protocol) => None,
            Err(f) => return Ok(Err(f)),
        };
        if let Some((amount, on)) = balance {
            (a.balance, a.balance_on) = (Some(amount), on);
        }
        a.lines = match enable::lines(settings, &key, &handle, from).await {
            Ok(l) => l,
            Err(f) => return Ok(Err(f)),
        };
    }
    Ok(Ok(Seen {
        accounts,
        one_needs_sign_in: false,
    }))
}

/// The sources whose time has come, one after the other. Returns how many.
pub async fn due(db: &Db, env: &Envelope, settings: &Settings, limit: i64) -> Result<usize, Error> {
    let all = store::due(db, limit).await?;
    for (scope, id) in &all {
        if let Err(e) = source(db, env, settings, *scope, *id).await {
            tracing::warn!(source = %id, error = %e.message, "the bank could not be kept");
        }
    }
    Ok(all.len())
}

/// Ends the permission of a source that was removed, also at the bank. What it answers changes nothing here.
pub async fn close(db: &Db, env: &Envelope, settings: &Settings, scope: Scope, removed: &Source) {
    let Some(session) = &removed.session_id else {
        return;
    };
    let key = async {
        let mut tx = db.scoped(scope).await?;
        store::key(&mut tx, env, scope).await
    };
    if let Ok(Some(key)) = key.await
        && let Err(f) = enable::close(settings, &key, session).await
    {
        tracing::info!(code = f.code(), "the permission at the bank could not be ended");
    }
}
