//! The instance's switch for Python apps and what the worker did with the runtime (ADR-0049).
//!
//! An administrator turns Python apps on or off (`set`, audited, refused by the database to
//! anyone else); a job (`KIND`) then makes the apps folder agree: it downloads and checks the
//! runtime, or deletes it. Nothing in the chat can reach the switch.

use std::path::Path;

use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{AuditEntry, Db, Scope, Tx, audit, db_err, sqlx, tries};
use serde::Serialize;
use serde_json::json;
use time::OffsetDateTime;

use super::{asset_name, download, read, release_url, remove};

/// The job that makes the apps folder agree with the switch (queue `default`).
pub const KIND: &str = "apps.python_runtime";
/// Under which its failed downloads are counted.
const TRIED: &str = "python_runtime";

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Status {
    /// An administrator turned Python apps on.
    pub enabled: bool,
    /// What the worker last did: `off`, `downloading`, `ready` or `failed`.
    pub state: String,
    /// Why the last download failed.
    pub error: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    pub changed_at: OffsetDateTime,
    /// The runtime's file name, for an instance that cannot download it: an administrator puts
    /// the file from the release in the apps folder's `runtimes` folder.
    pub file: String,
    /// This build knows where its release is, so the worker can download the runtime.
    pub downloadable: bool,
}

/// The switch and the runtime's state.
pub async fn status(db: &Db) -> Result<Status, Error> {
    let (enabled, state, error, changed_at): (bool, String, Option<String>, OffsetDateTime) = sqlx::query_as(
        "SELECT i.python_apps, s.state, s.error, s.changed_at
         FROM instance_settings i, python_runtime_status s",
    )
    .fetch_one(db.system())
    .await
    .map_err(db_err)?;
    Ok(Status {
        enabled,
        state,
        error,
        changed_at,
        file: asset_name(),
        downloadable: release_url().is_some(),
    })
}

/// Turns Python apps on or off, as an instance administrator (the database checks it).
pub async fn set(tx: &mut Tx, scope: Scope, on: bool) -> Result<(), Error> {
    sqlx::query("SELECT set_python_apps($1)")
        .bind(on)
        .execute(&mut **tx)
        .await
        .map_err(|e| match e.as_database_error().and_then(|d| d.code()) {
            Some(code) if code == "42501" => {
                Error::new(ErrorKind::Forbidden, "Only instance administrators can do this.")
            }
            _ => db_err(e),
        })?;
    let entry = AuditEntry {
        tenant_id: Some(scope.tenant_id),
        actor_type: "user",
        actor_id: Some(scope.user_id),
        target_type: Some("instance"),
        metadata: json!({ "python_apps": on }),
        ..AuditEntry::new("admin.apps.python", "success")
    };
    audit(tx, entry).await
}

async fn record(db: &Db, state: &str, error: Option<&str>) -> Result<(), Error> {
    sqlx::query("UPDATE python_runtime_status SET state = $1, error = $2, changed_at = now()")
        .bind(state)
        .bind(error)
        .execute(db.system())
        .await
        .map_err(db_err)?;
    Ok(())
}

/// Makes the apps folder agree with the switch: the runtime is there, checked, while Python apps
/// are on, and gone otherwise. A failure is recorded for administrators, and tried again a few times
/// only (ADR-0127), unless an administrator asks now (`again`).
pub async fn reconcile(
    db: &Db,
    apps_dir: &Path,
    policy: bragnan_net::Policy,
    again: bool,
) -> Result<(), Error> {
    let on: bool = sqlx::query_scalar("SELECT python_apps FROM instance_settings")
        .fetch_one(db.system())
        .await
        .map_err(db_err)?;
    if again || !on {
        tries::forget(db.system(), TRIED).await?;
    }
    if !on {
        if let Err(e) = remove(apps_dir) {
            record(db, "failed", Some(&e)).await?;
            return Ok(());
        }
        return record(db, "off", None).await;
    }
    if matches!(read(apps_dir), Ok(Some(_))) {
        tries::worked(db.system(), TRIED).await?;
        return record(db, "ready", None).await;
    }
    let Some(url) = release_url() else {
        let why = format!(
            "This build does not say where its release is: put {} from the release in the apps folder's runtimes folder.",
            asset_name()
        );
        return record(db, "failed", Some(&why)).await;
    };
    if !tries::may(db.system(), TRIED).await? {
        return Ok(());
    }
    record(db, "downloading", None).await?;
    match download(apps_dir, &url, policy).await {
        Ok(()) => {
            tracing::info!(file = %asset_name(), "Python app runtime downloaded and checked");
            tries::worked(db.system(), TRIED).await?;
            record(db, "ready", None).await
        }
        Err(e) => {
            tracing::warn!(error = %e, "Python app runtime download failed");
            tries::failed(db.system(), TRIED, &e, tries::COSTLY).await?;
            record(db, "failed", Some(&e)).await
        }
    }
}
