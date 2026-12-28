//! One account brought up to date.

use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{Db, Scope, db_err, sqlx};
use bragnan_vault::Envelope;
use uuid::Uuid;

use super::store::{self, Account};
use super::{Contact, Kind, carddav, google, microsoft};
use crate::caldav::Conn;
use crate::{Failure, Settings};

/// A look that never came back lets another one begin after this long.
const CLAIM: time::Duration = time::Duration::minutes(10);

/// Reads an account now and records how it went. The failure of a service is on the account, and in `Ok(Err(_))`.
pub async fn account(
    db: &Db,
    env: &Envelope,
    settings: &Settings,
    scope: Scope,
    id: Uuid,
) -> Result<Result<(), Failure>, Error> {
    let mut tx = db.scoped(scope).await?;
    let a = store::account(&mut tx, id).await?;
    let claimed = sqlx::query(
        "UPDATE contact_accounts SET syncing_until = now() + $2
         WHERE id = $1 AND kind <> 'file' AND (syncing_until IS NULL OR syncing_until < now())",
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
    let done = read(db, env, settings, scope, &a).await;
    let mut tx = db.scoped(scope).await?;
    let outcome = match &done {
        Ok(Ok(())) => Ok(()),
        Ok(Err(f)) => Err(f.code()),
        Err(_) => Err("protocol"),
    };
    store::record(&mut tx, id, a.failures, outcome).await?;
    sqlx::query("UPDATE contact_accounts SET syncing_until = NULL WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    if let Ok(Err(f)) = &done {
        tracing::info!(account = %id, kind = a.kind, code = f.code(), "the contacts could not be read");
    }
    done
}

async fn read(
    db: &Db,
    env: &Envelope,
    settings: &Settings,
    scope: Scope,
    a: &Account,
) -> Result<Result<(), Failure>, Error> {
    let found: Result<(Vec<Contact>, Vec<String>), Failure> = match a.kind() {
        Kind::File => return Ok(Ok(())),
        Kind::Carddav => {
            let password = store::password(db, env, scope, a.id).await?.unwrap_or_default();
            let mut tx = db.scoped(scope).await?;
            let known = store::etags(&mut tx, a.id).await?;
            tx.commit().await.map_err(db_err)?;
            let conn = Conn {
                settings,
                username: a.username.as_deref().unwrap_or_default(),
                password: &password,
            };
            carddav::changes(&conn, a.url.as_deref().unwrap_or_default(), &known)
                .await
                .map(|c| (c.changed, c.present))
        }
        kind => {
            let token = match token(db, env, settings, scope, a).await {
                Ok(t) => t,
                Err(f) => return Ok(Err(f)),
            };
            let all = if kind == Kind::Google {
                google::contacts(settings, &token).await
            } else {
                microsoft::contacts(settings, &token).await
            };
            all.map(|c| {
                let present = c.iter().map(|x| x.remote_id.clone()).collect();
                (c, present)
            })
        }
    };
    let (changed, present) = match found {
        Ok(f) => f,
        Err(f) => return Ok(Err(f)),
    };
    let mut tx = db.scoped(scope).await?;
    store::keep(&mut tx, scope, a.id, &changed, &present).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Ok(()))
}

async fn token(
    db: &Db,
    env: &Envelope,
    settings: &Settings,
    scope: Scope,
    a: &Account,
) -> Result<zeroize::Zeroizing<String>, Failure> {
    let connection = a.oauth_connection_id.ok_or(Failure::NeedsSignIn)?;
    bragnan_oauth::connections::access_token(db, env, &settings.oauth, scope, connection)
        .await
        .map_err(|e| match e.kind {
            ErrorKind::Conflict | ErrorKind::NotFound => Failure::NeedsSignIn,
            _ => Failure::Unreachable,
        })
}

/// The accounts whose time has come, one after the other. Returns how many. `by` gives the settings of each person: their
/// way out.
pub async fn due<F>(db: &Db, env: &Envelope, limit: i64, by: impl Fn(Scope) -> F) -> Result<usize, Error>
where
    F: Future<Output = Result<Settings, Error>>,
{
    let all = store::due(db, limit).await?;
    for (scope, id) in &all {
        let done = match by(*scope).await {
            Ok(settings) => account(db, env, &settings, *scope, *id).await.map(drop),
            Err(e) => Err(e),
        };
        if let Err(e) = done {
            tracing::warn!(account = %id, error = %e.message, "the contacts could not be kept");
        }
    }
    Ok(all.len())
}
