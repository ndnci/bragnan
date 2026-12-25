//! What sites leave in the assistant's browser for a person (ADR-0152): their cookies and their local storage,
//! so that somebody who signed in once is still signed in the next time, as in their own browser.
//!
//! One sealed row per person and site. It is given back to the browser only when that very site is opened, so
//! that no other page of the request ever travels with it. It never goes to the model, to a log or to an answer:
//! people see the names of the sites and when they were last used, and forget one, or all of them.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::sqlx::PgPool;
use bragnan_db::{Db, Scope, Tx, db_err};
use bragnan_sandbox::client::SandboxSession;
use bragnan_vault::crypto::{Envelope, Sealed};
use serde_json::{Value, json};
use time::OffsetDateTime;
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::browser_sessions::{self as sessions, DriverError};

/// The AAD purpose of a row (`bragnan_vault::rewrap::ENCRYPTED_TABLES`).
const PURPOSE: &str = "browser.site";
/// Days a site is remembered after its last use.
pub const DAYS: i32 = 90;
/// Sites remembered for one person: past that, the ones unused for longest are forgotten.
pub const MAX_SITES: i64 = 200;
/// Largest state of one site; without its local storage, then not at all, past that.
const MAX_STATE: usize = 512 * 1024;
/// While a request works, what its sites left is kept this often at most.
const EVERY: Duration = Duration::from_secs(20);
/// Longest wait for the browser to say what it holds.
const WAIT: Duration = Duration::from_secs(10);

/// The site a host belongs to: its registrable domain, or itself (an address, a name of the local network).
pub fn site_of(host: &str) -> String {
    let host = host
        .trim_start_matches('.')
        .trim_end_matches('.')
        .to_ascii_lowercase();
    if host.parse::<std::net::IpAddr>().is_ok() || host.starts_with('[') {
        return host;
    }
    psl::domain_str(&host).map(str::to_owned).unwrap_or(host)
}

fn site_of_address(address: &str) -> Option<String> {
    crate::given::site(address).map(|h| site_of(&h))
}

/// What the browser holds, by site, of the sites that were visited: what an advertiser left on their pages is
/// not a visit. `None`: the site was visited and left nothing.
fn by_site(state: &Value) -> BTreeMap<String, Option<Value>> {
    let visited: BTreeSet<String> = strings(&state["visited"]).map(site_of).collect();
    visited
        .into_iter()
        .filter(|s| !s.is_empty())
        .map(|site| {
            let own = |list: &Value, of: &dyn Fn(&Value) -> Option<String>| -> Vec<Value> {
                list.as_array()
                    .into_iter()
                    .flatten()
                    .filter(|x| of(x).as_deref() == Some(site.as_str()))
                    .cloned()
                    .collect()
            };
            let cookies = own(&state["cookies"], &|c| c["domain"].as_str().map(site_of));
            let origins = own(&state["origins"], &|o| {
                o["origin"].as_str().and_then(site_of_address)
            });
            let left = (!cookies.is_empty() || !origins.is_empty())
                .then(|| json!({ "site": site, "cookies": cookies, "origins": origins }));
            (site, left)
        })
        .collect()
}

fn strings(v: &Value) -> impl Iterator<Item = &str> {
    v.as_array().into_iter().flatten().filter_map(Value::as_str)
}

/// The state as it is sealed: whole, else its cookies alone, else nothing.
fn bytes_of(state: &Value) -> Option<Zeroizing<Vec<u8>>> {
    let whole = Zeroizing::new(serde_json::to_vec(state).ok()?);
    if whole.len() <= MAX_STATE {
        return Some(whole);
    }
    let cookies = json!({ "site": state["site"], "cookies": state["cookies"], "origins": [] });
    let cookies = Zeroizing::new(serde_json::to_vec(&cookies).ok()?);
    (cookies.len() <= MAX_STATE).then_some(cookies)
}

/// Whether the browser of a request gives sites what they left, and keeps it: the person lets them, and the request
/// is not private (ADR-0118), like the private window of any browser.
async fn may(tx: &mut Tx, run_id: Uuid) -> Result<bool, Error> {
    let private: bool = sqlx::query_scalar(
        "SELECT EXISTS (
             SELECT 1 FROM runs r LEFT JOIN runs p ON p.id = r.parent_run_id
               JOIN conversations v ON v.id IN (r.conversation_id, p.conversation_id)
              WHERE r.id = $1 AND v.private IS NOT NULL)",
    )
    .bind(run_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(!private && on(tx).await?)
}

/// Whether the caller lets sites remember them; yes until they say no.
pub async fn on(tx: &mut Tx) -> Result<bool, Error> {
    sqlx::query_scalar("SELECT keep_sites FROM browser_settings WHERE user_id = app_user()")
        .fetch_optional(&mut **tx)
        .await
        .map(|v: Option<bool>| v.unwrap_or(true))
        .map_err(db_err)
}

/// Turns it on or off; off also forgets every site. Returns how many were forgotten.
pub async fn set(tx: &mut Tx, scope: Scope, on: bool) -> Result<u64, Error> {
    sqlx::query(
        "INSERT INTO browser_settings (user_id, tenant_id, keep_sites) VALUES ($1, $2, $3)
         ON CONFLICT (user_id) DO UPDATE SET keep_sites = EXCLUDED.keep_sites, updated_at = now()",
    )
    .bind(scope.user_id)
    .bind(scope.tenant_id)
    .bind(on)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    if on { Ok(0) } else { forget_all(tx).await }
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Site {
    pub id: Uuid,
    pub site: String,
    pub used_at: OffsetDateTime,
}

/// The caller's sites, the last used first.
pub async fn list(tx: &mut Tx) -> Result<Vec<Site>, Error> {
    sqlx::query_as(
        "SELECT id, site, used_at FROM browser_sites WHERE user_id = app_user() ORDER BY used_at DESC, site",
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

/// Forgets one site; returns its name.
pub async fn forget(tx: &mut Tx, id: Uuid) -> Result<String, Error> {
    sqlx::query_scalar("DELETE FROM browser_sites WHERE id = $1 AND user_id = app_user() RETURNING site")
        .bind(id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db_err)?
        .ok_or_else(|| Error::new(ErrorKind::NotFound, "This site is not remembered."))
}

pub async fn forget_all(tx: &mut Tx) -> Result<u64, Error> {
    sqlx::query("DELETE FROM browser_sites WHERE user_id = app_user()")
        .execute(&mut **tx)
        .await
        .map(|r| r.rows_affected())
        .map_err(db_err)
}

/// Forgets the sites nobody used for [`DAYS`], for everybody.
pub async fn expire(system: &PgPool) -> Result<u64, bragnan_db::sqlx::Error> {
    sqlx::query("DELETE FROM browser_sites WHERE used_at < now() - make_interval(days => $1)")
        .bind(DAYS)
        .execute(system)
        .await
        .map(|r| r.rows_affected())
}

/// What the site of an address left for the caller, to put in the browser before it is opened. A row that cannot
/// be read is as good as none: the person signs in again.
pub async fn remembered(
    tx: &mut Tx,
    env: &Envelope,
    scope: Scope,
    run_id: Uuid,
    url: &str,
) -> Result<Option<Value>, Error> {
    let Some(site) = site_of_address(url) else {
        return Ok(None);
    };
    if !may(tx, run_id).await? {
        return Ok(None);
    }
    let row: Option<(Uuid, i32, Vec<u8>, Vec<u8>)> = sqlx::query_as(
        "UPDATE browser_sites SET used_at = now() WHERE user_id = app_user() AND site = $1
      RETURNING id, key_version, wrapped_dek, ciphertext",
    )
    .bind(&site)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?;
    let Some((id, version, wrapped_dek, ciphertext)) = row else {
        return Ok(None);
    };
    let sealed = Sealed {
        key_version: version as u32,
        wrapped_dek,
        ciphertext,
    };
    match env.open(scope.tenant_id, id, PURPOSE, &sealed) {
        Ok(plain) => Ok(serde_json::from_slice(&plain).ok()),
        Err(e) => {
            tracing::warn!(error = %e, "what a site left could not be read");
            Ok(None)
        }
    }
}

/// Keeps what the sites of a browser left, when its person wants that. Never fails: at worst, they sign in again.
pub async fn keep(db: &Db, env: &Envelope, scope: Scope, run_id: Uuid, session: &SandboxSession) {
    if let Err(e) = try_keep(db, env, scope, run_id, session).await {
        tracing::warn!(error = %e, "what sites left in the browser was not kept");
    }
}

/// The same while a request works: not at each of its steps.
pub async fn keep_now_and_then(
    db: &Db,
    env: &Envelope,
    scope: Scope,
    run_id: Uuid,
    session: &SandboxSession,
) {
    let due = async {
        let mut tx = db.scoped(scope).await?;
        let due = sessions::kept(&mut tx, run_id, EVERY).await?;
        tx.commit().await.map_err(db_err)?;
        Ok::<_, Error>(due)
    };
    if due.await.unwrap_or(false) {
        keep(db, env, scope, run_id, session).await;
    }
}

async fn try_keep(
    db: &Db,
    env: &Envelope,
    scope: Scope,
    run_id: Uuid,
    session: &SandboxSession,
) -> Result<(), Error> {
    let mut tx = db.scoped(scope).await?;
    if !may(&mut tx, run_id).await? {
        return Ok(());
    }
    drop(tx);
    let state = match sessions::command(session, "keep", json!({}), WAIT).await {
        Ok(v) => v,
        // It closed by itself: what it held was kept a moment before.
        Err(DriverError::Gone) => return Ok(()),
        Err(DriverError::Unavailable(e)) => return Err(e),
        Err(DriverError::Timeout) => return Err(Error::new(ErrorKind::Unavailable, "no answer in time")),
        Err(DriverError::Refused { reason, .. }) => return Err(Error::new(ErrorKind::Unavailable, reason)),
    };
    let mut tx = db.scoped(scope).await?;
    // Turned off, or everything forgotten, while the browser answered.
    if !on(&mut tx).await? {
        return Ok(());
    }
    for (site, left) in by_site(&state) {
        match left.as_ref().and_then(bytes_of) {
            Some(plain) => store(&mut tx, env, scope, &site, &plain).await?,
            None => {
                sqlx::query("DELETE FROM browser_sites WHERE user_id = app_user() AND site = $1")
                    .bind(&site)
                    .execute(&mut *tx)
                    .await
                    .map_err(db_err)?;
            }
        }
    }
    sqlx::query(
        "DELETE FROM browser_sites WHERE id IN (
             SELECT id FROM browser_sites WHERE user_id = app_user() ORDER BY used_at DESC OFFSET $1)",
    )
    .bind(MAX_SITES)
    .execute(&mut *tx)
    .await
    .map_err(db_err)?;
    tx.commit().await.map_err(db_err)
}

async fn store(tx: &mut Tx, env: &Envelope, scope: Scope, site: &str, plain: &[u8]) -> Result<(), Error> {
    // The row's own id seals it: another browser of the same person may have made the row meanwhile.
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO browser_sites (id, tenant_id, user_id, site, key_version, wrapped_dek, ciphertext)
         VALUES ($1, $2, $3, $4, 0, '', '')
         ON CONFLICT (user_id, site) DO UPDATE SET used_at = now()
      RETURNING id",
    )
    .bind(Uuid::now_v7())
    .bind(scope.tenant_id)
    .bind(scope.user_id)
    .bind(site)
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)?;
    let sealed = env.seal(scope.tenant_id, id, PURPOSE, plain)?;
    sqlx::query("UPDATE browser_sites SET key_version = $2, wrapped_dek = $3, ciphertext = $4 WHERE id = $1")
        .bind(id)
        .bind(sealed.key_version as i32)
        .bind(&sealed.wrapped_dek)
        .bind(&sealed.ciphertext)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_host_belongs_to_a_site() {
        for (host, site) in [
            ("www.example.co.uk", "example.co.uk"),
            (".Accounts.Example.com", "example.com"),
            ("someone.github.io", "someone.github.io"),
            ("localhost", "localhost"),
            ("192.168.1.10", "192.168.1.10"),
        ] {
            assert_eq!(site_of(host), site);
        }
    }

    #[test]
    fn only_what_visited_sites_left_is_kept_each_apart() {
        let state = json!({
            "visited": ["shop.example.com", "www.example.com", "empty.test"],
            "cookies": [
                { "name": "a", "domain": ".example.com" },
                { "name": "b", "domain": "ads.tracker.test" },
            ],
            "origins": [
                { "origin": "https://shop.example.com", "localStorage": [] },
                { "origin": "https://tracker.test", "localStorage": [] },
            ],
        });
        let sites = by_site(&state);
        assert_eq!(sites.keys().collect::<Vec<_>>(), ["empty.test", "example.com"]);
        assert_eq!(sites["empty.test"], None);
        let left = sites["example.com"].clone().unwrap_or_default();
        assert_eq!(left["cookies"].as_array().map(Vec::len), Some(1));
        assert_eq!(left["origins"].as_array().map(Vec::len), Some(1));
        assert!(!left.to_string().contains("tracker"));
    }

    #[test]
    fn a_state_too_large_keeps_its_cookies() {
        let big = "x".repeat(MAX_STATE);
        let state = json!({ "site": "a.test", "cookies": [{ "name": "s" }], "origins": [{ "origin": big }] });
        let kept = bytes_of(&state).map(|b| b.len());
        assert!(kept.is_some_and(|n| n < 200));
        assert!(bytes_of(&json!({ "site": "a.test", "cookies": [big], "origins": [] })).is_none());
    }
}
