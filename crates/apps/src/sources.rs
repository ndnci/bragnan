//! Reading registries (ADR-0020): administrators refresh the signed index of each configured
//! registry, browse it, and add a listed version to the instance catalogue.
//!
//! Everything goes through the egress guard (public addresses only in production). The index is
//! verified before it is parsed and must not go back to a lower serial; a downloaded package must
//! be exactly the one the index lists. A failed refresh keeps the last good index.

use std::time::Duration;

use bragnan_core::{
    config::RegistrySource,
    error::{Error, ErrorKind},
};
use bragnan_db::{AuditEntry, Db, Scope, Tx, audit, db_err, sqlx};
use serde::Serialize;
use serde_json::{Value, json};
use time::OffsetDateTime;

use crate::{
    catalog::{self, PackageInfo, Source, Trust},
    package,
    registry::{self, Index, RegistryError},
    runtime::Runtime,
};

/// The registries this instance reads, and whether it runs in production (public hosts only).
#[derive(Debug, Clone, Copy)]
pub struct Registries<'a> {
    pub sources: &'a [RegistrySource],
    pub production: bool,
}

/// What an instance knows about one configured registry.
#[derive(Debug, Clone, Serialize)]
pub struct State {
    pub url: String,
    pub public_key: String,
    /// The last verified index, if one was read.
    pub index: Option<Index>,
    pub fetched_at: Option<OffsetDateTime>,
    /// Why the last refresh failed: `unreachable`, `bad_signature`, `invalid_index` or `stale_index`.
    pub error: Option<String>,
    pub checked_at: Option<OffsetDateTime>,
}

async fn fetch(url: &str, production: bool, max: usize) -> Result<Vec<u8>, &'static str> {
    let url = bragnan_net::validate_url(url).map_err(|_| "unreachable")?;
    // Production only reaches public hosts; a development instance may read a local registry.
    let policy = if production {
        bragnan_net::Policy::PublicOnly
    } else {
        bragnan_net::Policy::AllowPrivate
    };
    let client = bragnan_net::client_for(&url, policy, Duration::from_secs(60))
        .await
        .map_err(|_| "unreachable")?;
    let mut res = client.get(url).send().await.map_err(|_| "unreachable")?;
    if !res.status().is_success() {
        return Err("unreachable");
    }
    if res.content_length().is_some_and(|n| n > max as u64) {
        return Err("too_large");
    }
    let mut body = Vec::new();
    while let Some(chunk) = res.chunk().await.map_err(|_| "unreachable")? {
        if body.len() + chunk.len() > max {
            return Err("too_large");
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

type StateRow = (
    String,
    Option<Value>,
    Option<OffsetDateTime>,
    Option<String>,
    Option<OffsetDateTime>,
);

/// The state of every configured registry, in configuration order.
pub async fn states(tx: &mut Tx, sources: &[RegistrySource]) -> Result<Vec<State>, Error> {
    let rows: Vec<StateRow> =
        sqlx::query_as("SELECT url, index, fetched_at, error, checked_at FROM app_registry_state")
            .fetch_all(&mut **tx)
            .await
            .map_err(db_err)?;
    Ok(sources
        .iter()
        .map(|s| {
            let row = rows.iter().find(|r| r.0 == s.url);
            State {
                url: s.url.clone(),
                public_key: s.public_key.clone(),
                index: row
                    .and_then(|r| r.1.clone())
                    .and_then(|v| serde_json::from_value(v).ok()),
                fetched_at: row.and_then(|r| r.2),
                error: row.and_then(|r| r.3.clone()),
                checked_at: row.and_then(|r| r.4),
            }
        })
        .collect())
}

fn source<'a>(sources: &'a [RegistrySource], url: &str) -> Result<&'a RegistrySource, Error> {
    sources.iter().find(|s| s.url == url).ok_or_else(|| {
        Error::new(
            ErrorKind::NotFound,
            "This registry is not configured on this instance.",
        )
    })
}

/// Reads the registry's index again (administrators). Returns its new state; a failure is
/// recorded in it, with the last good index kept.
pub async fn refresh(db: &Db, scope: Scope, regs: Registries<'_>, url: &str) -> Result<State, Error> {
    let (sources, production) = (regs.sources, regs.production);
    let src = source(sources, url)?;
    let mut tx = db.scoped(scope).await?;
    let last: Option<i64> = sqlx::query_scalar("SELECT serial FROM app_registry_state WHERE url = $1")
        .bind(&src.url)
        .fetch_optional(&mut *tx)
        .await
        .map_err(db_err)?
        .flatten();
    tx.commit().await.map_err(db_err)?;

    let outcome = async {
        let body = fetch(
            &format!("{}{}", src.url, registry::INDEX_FILE),
            production,
            registry::MAX_INDEX_BYTES,
        )
        .await?;
        let sig = fetch(
            &format!("{}{}", src.url, registry::SIGNATURE_FILE),
            production,
            1024,
        )
        .await?;
        registry::verify(&body, &sig, &src.public_key, last.map(|s| s.max(0) as u64))
            .map_err(RegistryError::code)
    }
    .await;

    let mut tx = db.scoped(scope).await?;
    match &outcome {
        Ok(index) => {
            sqlx::query(
                "INSERT INTO app_registry_state (url, name, serial, index, fetched_at, error, checked_at)
                 VALUES ($1, $2, $3, $4, now(), NULL, now())
                 ON CONFLICT (url) DO UPDATE SET name = $2, serial = $3, index = $4, fetched_at = now(),
                     error = NULL, checked_at = now()",
            )
            .bind(&src.url)
            .bind(&index.name)
            .bind(i64::try_from(index.serial).map_err(Error::internal)?)
            .bind(serde_json::to_value(index).map_err(Error::internal)?)
            .execute(&mut *tx)
            .await
            .map_err(db_err)?;
        }
        Err(code) => {
            sqlx::query(
                "INSERT INTO app_registry_state (url, error, checked_at) VALUES ($1, $2, now())
                 ON CONFLICT (url) DO UPDATE SET error = $2, checked_at = now()",
            )
            .bind(&src.url)
            .bind(*code)
            .execute(&mut *tx)
            .await
            .map_err(db_err)?;
        }
    }
    audit(
        &mut tx,
        AuditEntry {
            tenant_id: Some(scope.tenant_id),
            actor_type: "user",
            actor_id: Some(scope.user_id),
            target_type: Some("app_registry"),
            target_id: Some(src.url.clone()),
            metadata: match &outcome {
                Ok(i) => json!({"serial": i.serial, "apps": i.apps.len()}),
                Err(code) => json!({"error": code}),
            },
            ..AuditEntry::new(
                "app.registry_refreshed",
                if outcome.is_ok() { "success" } else { "failure" },
            )
        },
    )
    .await?;
    let state = states(&mut tx, sources)
        .await?
        .into_iter()
        .find(|s| s.url == src.url)
        .ok_or_else(Error::not_found)?;
    tx.commit().await.map_err(db_err)?;
    Ok(state)
}

/// Downloads a version listed in the registry's last verified index and adds it to the catalogue
/// (administrators).
pub async fn add(
    db: &Db,
    scope: Scope,
    runtime: &Runtime,
    trust: &Trust,
    regs: Registries<'_>,
    url: &str,
    checksum: &str,
) -> Result<PackageInfo, Error> {
    let (sources, production) = (regs.sources, regs.production);
    let src = source(sources, url)?;
    let mut tx = db.scoped(scope).await?;
    let state = states(&mut tx, sources)
        .await?
        .into_iter()
        .find(|s| s.url == src.url)
        .ok_or_else(Error::not_found)?;
    tx.commit().await.map_err(db_err)?;
    let index = state
        .index
        .ok_or_else(|| Error::new(ErrorKind::Conflict, "Refresh this registry first."))?;
    let (_, entry) = registry::find(&index, checksum)
        .ok_or_else(|| Error::new(ErrorKind::NotFound, "This version is not in the registry index."))?;
    let bytes = fetch(
        &format!("{}{}", src.url, entry.path),
        production,
        (entry.size as usize).min(package::MAX_PACKAGE_BYTES),
    )
    .await
    .map_err(|code| {
        Error::new(
            ErrorKind::Unavailable,
            format!("The package could not be downloaded from the registry ({code})."),
        )
    })?;
    registry::check_package(entry, &bytes).map_err(|e| Error::new(ErrorKind::Unavailable, e.to_string()))?;
    catalog::add_package(db, scope, runtime, trust, &bytes, Source::Registry(&src.url)).await
}
