//! The instance catalogue and each user's installed apps (ADR-0018).
//!
//! Administrators add packages (checked, signature verified, module compiled) and can block an
//! app, a version or a publisher at once. People install from the catalogue after confirming the
//! app's permissions; an update or a rollback that adds permissions needs them confirmed again.
//! Everything is audited.

use std::collections::BTreeMap;

use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{AuditEntry, Db, Scope, Tx, audit, db_err, sqlx};
use bragnan_vault::{Envelope, Sealed};
use serde::Serialize;
use serde_json::{Value, json};
use time::OffsetDateTime;
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::{
    AppError,
    manifest::Manifest,
    package::{self, Package},
    runtime::Runtime,
};

pub const SECRET_PURPOSE: &str = "app.secret";

/// Where a package comes from.
#[derive(Debug, Clone, Copy)]
pub enum Source<'a> {
    /// Uploaded by an administrator (or added with the CLI).
    Upload,
    /// Downloaded from a configured registry (its base URL) and checked against its signed index.
    Registry(&'a str),
}

/// Trust settings for adding packages.
#[derive(Debug, Clone, Default)]
pub struct Trust {
    pub publisher_keys: Vec<String>,
    pub allow_unsigned: bool,
}

fn bad(msg: impl Into<String>) -> Error {
    Error::new(ErrorKind::BadRequest, msg)
}

fn conflict(msg: impl Into<String>) -> Error {
    Error::new(ErrorKind::Conflict, msg)
}

impl From<AppError> for Error {
    fn from(e: AppError) -> Self {
        bad(e.to_string())
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct PackageInfo {
    pub checksum: String,
    pub app_id: String,
    pub version: String,
    pub manifest: Manifest,
    pub signer: Option<String>,
    pub trusted: bool,
    pub source: String,
    /// The registry (base URL) it came from, for `source == "registry"`.
    pub registry: Option<String>,
    pub size: i64,
    pub added_at: OffsetDateTime,
    /// Why this version may not run, when blocked.
    pub blocked: Option<String>,
}

impl PackageInfo {
    /// Whether `new` is this app under another name: it says so, and the same publisher signed both.
    pub fn replaced_by(&self, new: &PackageInfo) -> bool {
        new.manifest.replaces.as_ref() == Some(&self.app_id)
            && self.signer.is_some()
            && self.signer == new.signer
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Install {
    pub app_id: String,
    pub checksum: String,
    pub previous_checksum: Option<String>,
    pub enabled: bool,
    pub pinned: bool,
    pub granted: Vec<String>,
    pub installed_at: OffsetDateTime,
    pub updated_at: OffsetDateTime,
}

type PackageRow = (
    String,
    String,
    String,
    Value,
    Option<String>,
    bool,
    String,
    Option<String>,
    i64,
    OffsetDateTime,
    Option<String>,
);

fn package_info(r: PackageRow) -> Result<PackageInfo, Error> {
    let (checksum, app_id, version, manifest, signer, trusted, source, registry, size, added_at, blocked) = r;
    Ok(PackageInfo {
        checksum,
        app_id,
        version,
        manifest: serde_json::from_value(manifest).map_err(Error::internal)?,
        signer,
        trusted,
        source,
        registry,
        size,
        added_at,
        blocked,
    })
}

const PACKAGE_COLUMNS: &str = "checksum, app_id, version, manifest, signer, trusted, source, registry, size, added_at, \
     app_block_reason(checksum)";

/// Every package of the catalogue and the caller's own drafts (ADR-0032), newest version first
/// per app.
pub async fn packages(tx: &mut Tx) -> Result<Vec<PackageInfo>, Error> {
    let rows: Vec<PackageRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {PACKAGE_COLUMNS} FROM app_packages WHERE owner IS NULL OR owner = app_user()
         ORDER BY app_id, added_at DESC"
    )))
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    let mut out = rows
        .into_iter()
        .map(package_info)
        .collect::<Result<Vec<_>, _>>()?;
    out.sort_by(|a, b| {
        a.app_id
            .cmp(&b.app_id)
            .then_with(|| b.manifest.semver().cmp(&a.manifest.semver()))
    });
    Ok(out)
}

pub async fn package(tx: &mut Tx, checksum: &str) -> Result<PackageInfo, Error> {
    let row: Option<PackageRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {PACKAGE_COLUMNS} FROM app_packages WHERE checksum = $1"
    )))
    .bind(checksum)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?;
    package_info(row.ok_or_else(Error::not_found)?)
}

/// The verified package bytes, read again from the catalogue (to run or to serve its UI).
pub async fn package_bytes(db: &Db, checksum: &str) -> Result<Package, Error> {
    let bytes: Vec<u8> = sqlx::query_scalar("SELECT bytes FROM app_packages WHERE checksum = $1")
        .bind(checksum)
        .fetch_optional(db.system())
        .await
        .map_err(db_err)?
        .ok_or_else(Error::not_found)?;
    let pkg = package::read(&bytes)?;
    if pkg.checksum != checksum {
        return Err(Error::new(
            ErrorKind::Internal,
            "stored package does not match its checksum",
        ));
    }
    Ok(pkg)
}

/// Adds a package to the catalogue (administrators). Returns the existing entry when the same
/// content was already added. A package from a configured registry is trusted because that
/// registry's signed index lists this exact content (the caller checked it).
pub async fn add_package(
    db: &Db,
    scope: Scope,
    runtime: &Runtime,
    trust: &Trust,
    bytes: &[u8],
    source: Source<'_>,
) -> Result<PackageInfo, Error> {
    let pkg = package::read(bytes)?;
    if pkg.manifest.kind != crate::manifest::Kind::App {
        return Err(Error::field("app", "not_an_app"));
    }
    let (source, registry) = match source {
        Source::Upload => ("upload", None),
        Source::Registry(url) => ("registry", Some(url)),
    };
    let trusted = registry.is_some()
        || pkg
            .signer
            .as_ref()
            .is_some_and(|k| trust.publisher_keys.contains(k));
    if !trusted && !trust.allow_unsigned {
        return Err(Error::new(
            ErrorKind::Forbidden,
            match pkg.signer {
                None => {
                    "This package is not signed. Only packages signed by a trusted publisher can be added."
                }
                Some(_) => "This package is signed by a publisher this instance does not trust.",
            },
        ));
    }
    if pkg.manifest.has_code() {
        runtime.load(&pkg)?;
    }
    let m = &pkg.manifest;
    let mut tx = db.scoped(scope).await?;
    if let Some(existing) = sqlx::query_scalar::<_, String>(
        "SELECT checksum FROM app_packages WHERE app_id = $1 AND version = $2",
    )
    .bind(&m.id)
    .bind(&m.version)
    .fetch_optional(&mut *tx)
    .await
    .map_err(db_err)?
    {
        if existing == pkg.checksum {
            return package(&mut tx, &existing).await;
        }
        return Err(conflict(format!(
            "{} {} is already in the catalogue with different content; publish a new version.",
            m.id, m.version
        )));
    }
    let blocked: Option<String> = sqlx::query_scalar(
        "SELECT reason FROM app_blocks WHERE app_id = $1 OR checksum = $2 OR signer = $3 LIMIT 1",
    )
    .bind(&m.id)
    .bind(&pkg.checksum)
    .bind(&pkg.signer)
    .fetch_optional(&mut *tx)
    .await
    .map_err(db_err)?;
    if let Some(reason) = blocked {
        return Err(Error::new(
            ErrorKind::Forbidden,
            format!("This app is blocked: {reason}"),
        ));
    }
    sqlx::query(
        "INSERT INTO app_packages (checksum, app_id, version, manifest, signer, trusted, source, registry, bytes, size, added_by)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)",
    )
    .bind(&pkg.checksum)
    .bind(&m.id)
    .bind(&m.version)
    .bind(serde_json::to_value(m).map_err(Error::internal)?)
    .bind(&pkg.signer)
    .bind(trusted)
    .bind(source)
    .bind(registry)
    .bind(bytes)
    .bind(bytes.len() as i64)
    .bind(scope.user_id)
    .execute(&mut *tx)
    .await
    .map_err(db_err)?;
    audit(
        &mut tx,
        AuditEntry {
            tenant_id: Some(scope.tenant_id),
            actor_type: "user",
            actor_id: Some(scope.user_id),
            target_type: Some("app_package"),
            target_id: Some(pkg.checksum.clone()),
            metadata: json!({"app_id": m.id, "version": m.version, "signed": pkg.signer.is_some(), "trusted": trusted, "registry": registry}),
            ..AuditEntry::new("app.package_added", "success")
        },
    )
    .await?;
    let info = package(&mut tx, &pkg.checksum).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(info)
}

/// Removes a version nobody has installed (administrators).
pub async fn remove_package(db: &Db, scope: Scope, checksum: &str) -> Result<(), Error> {
    let mut tx = db.scoped(scope).await?;
    // Installs are per user and hidden by RLS: count them on the system path.
    let used: i64 =
        sqlx::query_scalar("SELECT count(*) FROM app_installs WHERE checksum = $1 OR previous_checksum = $1")
            .bind(checksum)
            .fetch_one(db.system())
            .await
            .map_err(db_err)?;
    if used > 0 {
        return Err(conflict(
            "People still have this version installed (or keep it for rollback); block it instead.",
        ));
    }
    let n = sqlx::query("DELETE FROM app_packages WHERE checksum = $1")
        .bind(checksum)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?
        .rows_affected();
    if n == 0 {
        return Err(Error::not_found());
    }
    audit(
        &mut tx,
        AuditEntry {
            tenant_id: Some(scope.tenant_id),
            actor_type: "user",
            actor_id: Some(scope.user_id),
            target_type: Some("app_package"),
            target_id: Some(checksum.to_string()),
            ..AuditEntry::new("app.package_removed", "success")
        },
    )
    .await?;
    tx.commit().await.map_err(db_err)
}

/// How many people use each version, for administrators deciding to block or remove.
pub async fn usage(db: &Db) -> Result<BTreeMap<String, i64>, Error> {
    let rows: Vec<(String, i64)> =
        sqlx::query_as("SELECT checksum, count(*) FROM app_installs GROUP BY checksum")
            .fetch_all(db.system())
            .await
            .map_err(db_err)?;
    Ok(rows.into_iter().collect())
}

type InstallRow = (
    String,
    String,
    Option<String>,
    bool,
    bool,
    Value,
    OffsetDateTime,
    OffsetDateTime,
);

fn install_from(r: InstallRow) -> Install {
    let (app_id, checksum, previous_checksum, enabled, pinned, granted, installed_at, updated_at) = r;
    Install {
        app_id,
        checksum,
        previous_checksum,
        enabled,
        pinned,
        granted: serde_json::from_value(granted).unwrap_or_default(),
        installed_at,
        updated_at,
    }
}

pub async fn installs(tx: &mut Tx) -> Result<Vec<Install>, Error> {
    let rows: Vec<InstallRow> = sqlx::query_as(
        "SELECT app_id, checksum, previous_checksum, enabled, pinned, granted, installed_at, updated_at
         FROM app_installs ORDER BY app_id",
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(rows.into_iter().map(install_from).collect())
}

async fn install_of(tx: &mut Tx, app_id: &str) -> Result<Option<Install>, Error> {
    let row: Option<InstallRow> = sqlx::query_as(
        "SELECT app_id, checksum, previous_checksum, enabled, pinned, granted, installed_at, updated_at
         FROM app_installs WHERE app_id = $1 FOR UPDATE",
    )
    .bind(app_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(row.map(install_from))
}

fn same_set(a: &[String], b: &[String]) -> bool {
    let (mut a, mut b) = (a.to_vec(), b.to_vec());
    a.sort();
    a.dedup();
    b.sort();
    b.dedup();
    a == b
}

fn require_accepted(needed: &[String], accepted: &[String]) -> Result<(), Error> {
    if needed.iter().all(|p| accepted.contains(p)) {
        Ok(())
    } else {
        Err(conflict(
            "The app's permissions changed; review and accept them again.",
        ))
    }
}

pub(crate) async fn audit_user(
    tx: &mut Tx,
    scope: Scope,
    action: &str,
    app_id: &str,
    metadata: Value,
) -> Result<(), Error> {
    audit(
        tx,
        AuditEntry {
            tenant_id: Some(scope.tenant_id),
            actor_type: "user",
            actor_id: Some(scope.user_id),
            target_type: Some("app"),
            target_id: Some(app_id.to_string()),
            metadata,
            ..AuditEntry::new(action, "success")
        },
    )
    .await
}

/// Checks that a catalogue version may be used now.
async fn usable(tx: &mut Tx, checksum: &str) -> Result<PackageInfo, Error> {
    let p = package(tx, checksum).await?;
    if let Some(reason) = &p.blocked {
        return Err(Error::new(
            ErrorKind::Forbidden,
            format!("This app is blocked: {reason}"),
        ));
    }
    // A package made for other Bragnan versions (schema 2) is never installed here.
    p.manifest
        .compatible()
        .map_err(|_| Error::field("app", "incompatible"))?;
    Ok(p)
}

/// Checks no other installed app uses the same tool names.
async fn check_names(tx: &mut Tx, m: &Manifest) -> Result<(), Error> {
    for other in installs(tx).await? {
        if other.app_id == m.id {
            continue;
        }
        let o = package(tx, &other.checksum).await?;
        if o.manifest.short_name() == m.short_name() && !m.tools.is_empty() && !o.manifest.tools.is_empty() {
            return Err(conflict(format!(
                "{} already uses the name \"{}\" for its tools; uninstall it first.",
                other.app_id,
                m.short_name()
            )));
        }
    }
    Ok(())
}

/// Installs `checksum` for the current user, who accepted `accepted` (the app's permission list).
pub async fn install(
    db: &Db,
    scope: Scope,
    checksum: &str,
    accepted: &[String],
    data: Option<&crate::store::AppDb>,
) -> Result<Install, Error> {
    let mut tx = db.scoped(scope).await?;
    let p = usable(&mut tx, checksum).await?;
    let needed = p.manifest.permission_list();
    if !same_set(&needed, accepted) {
        return Err(conflict(
            "The app's permissions changed; review and accept them again.",
        ));
    }
    if install_of(&mut tx, &p.app_id).await?.is_some() {
        return Err(conflict("This app is already installed; update it instead."));
    }
    // The person has it under its former name: that one becomes this one, with its data.
    if let Some(old) = &p.manifest.replaces
        && let Some(had) = install_of(&mut tx, old).await?
        && package(&mut tx, &had.checksum).await?.replaced_by(&p)
    {
        tx.commit().await.map_err(db_err)?;
        return switch_version(db, scope, old, checksum, accepted, data).await;
    }
    check_names(&mut tx, &p.manifest).await?;
    sqlx::query(
        "INSERT INTO app_installs (tenant_id, user_id, app_id, checksum, granted) VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(scope.tenant_id)
    .bind(scope.user_id)
    .bind(&p.app_id)
    .bind(checksum)
    .bind(json!(needed))
    .execute(&mut *tx)
    .await
    .map_err(db_err)?;
    audit_user(
        &mut tx,
        scope,
        "app.installed",
        &p.app_id,
        json!({"version": p.version, "permissions": needed}),
    )
    .await?;
    migrate(db, &p, data).await?;
    let out = install_of(&mut tx, &p.app_id)
        .await?
        .ok_or_else(Error::not_found)?;
    tx.commit().await.map_err(db_err)?;
    Ok(out)
}

/// Applies the package's migrations to the user's app database.
async fn migrate(db: &Db, p: &PackageInfo, data: Option<&crate::store::AppDb>) -> Result<(), Error> {
    let (Some(store), false) = (data, p.manifest.migrations.is_empty()) else {
        return Ok(());
    };
    let pkg = package_bytes(db, &p.checksum).await?;
    let mut list = Vec::new();
    for name in &p.manifest.migrations {
        let sql = pkg
            .file(name)
            .and_then(|b| std::str::from_utf8(b).ok())
            .ok_or_else(|| bad(format!("migration {name} is not text")))?;
        list.push((name.clone(), sql.to_string()));
    }
    store.migrate(list).await.map_err(bad)?;
    Ok(())
}

/// Moves the user's install to another catalogue version (update or downgrade), keeping the
/// current one for rollback. New permissions must be in `accepted`.
pub async fn switch_version(
    db: &Db,
    scope: Scope,
    app_id: &str,
    checksum: &str,
    accepted: &[String],
    data: Option<&crate::store::AppDb>,
) -> Result<Install, Error> {
    let mut tx = db.scoped(scope).await?;
    let current = install_of(&mut tx, app_id).await?.ok_or_else(Error::not_found)?;
    if current.checksum == checksum {
        return Ok(current);
    }
    let old = package(&mut tx, &current.checksum).await?;
    let new = usable(&mut tx, checksum).await?;
    if new.app_id != app_id {
        if !old.replaced_by(&new) {
            return Err(bad("This package is another app."));
        }
        require_accepted(&new.manifest.new_permissions(&old.manifest), accepted)?;
        return rename(db, tx, scope, &old, &new, data).await;
    }
    require_accepted(&new.manifest.new_permissions(&old.manifest), accepted)?;
    check_names(&mut tx, &new.manifest).await?;
    sqlx::query(
        "UPDATE app_installs SET checksum = $2, previous_checksum = $3, granted = $4, updated_at = now()
         WHERE app_id = $1",
    )
    .bind(app_id)
    .bind(checksum)
    .bind(&current.checksum)
    .bind(json!(new.manifest.permission_list()))
    .execute(&mut *tx)
    .await
    .map_err(db_err)?;
    audit_user(
        &mut tx,
        scope,
        "app.version_changed",
        app_id,
        json!({"from": old.version, "to": new.version}),
    )
    .await?;
    new_version_taken(&mut tx, app_id).await?;
    migrate(db, &new, data).await?;
    let out = install_of(&mut tx, app_id).await?.ok_or_else(Error::not_found)?;
    tx.commit().await.map_err(db_err)?;
    Ok(out)
}

/// They have the version they were told about: that notification has nothing left to say.
async fn new_version_taken(tx: &mut Tx, app_id: &str) -> Result<(), Error> {
    bragnan_notify::follow::settled(tx, &format!("apps.new_version:{app_id}")).await
}

/// Puts `new` in the place of `old`, the same app under its former name: its settings, its secrets
/// and its data follow. There is no way back to the former name.
async fn rename(
    db: &Db,
    mut tx: Tx,
    scope: Scope,
    old: &PackageInfo,
    new: &PackageInfo,
    data: Option<&crate::store::AppDb>,
) -> Result<Install, Error> {
    let blocked: Option<String> =
        sqlx::query_scalar("SELECT reason FROM app_blocks WHERE app_id = $1 LIMIT 1")
            .bind(&old.app_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(db_err)?;
    if let Some(reason) = blocked {
        return Err(Error::new(
            ErrorKind::Forbidden,
            format!("This app is blocked: {reason}"),
        ));
    }
    if install_of(&mut tx, &new.app_id).await?.is_some() {
        return Err(conflict("This app is already installed; update it instead."));
    }
    sqlx::query(
        "INSERT INTO app_installs (tenant_id, user_id, app_id, checksum, granted, enabled, pinned, installed_at)
         SELECT tenant_id, user_id, $2, $3, $4, enabled, pinned, installed_at FROM app_installs WHERE app_id = $1",
    )
    .bind(&old.app_id)
    .bind(&new.app_id)
    .bind(&new.checksum)
    .bind(json!(new.manifest.permission_list()))
    .execute(&mut *tx)
    .await
    .map_err(db_err)?;
    // Only the secrets this version still asks for: the others leave with the former name.
    let secrets: Vec<&str> = new
        .manifest
        .permissions
        .secrets
        .iter()
        .map(|s| s.name.as_str())
        .collect();
    sqlx::query("UPDATE app_secrets SET app_id = $2 WHERE app_id = $1 AND name = ANY($3)")
        .bind(&old.app_id)
        .bind(&new.app_id)
        .bind(&secrets)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    let apis = new.manifest.page.iter().flat_map(|p| &p.connections);
    let apis: Vec<&str> = apis.map(|c| c.name.as_str()).collect();
    sqlx::query("UPDATE app_connections SET app_id = $2 WHERE app_id = $1 AND name = ANY($3)")
        .bind(&old.app_id)
        .bind(&new.app_id)
        .bind(&apis)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    sqlx::query("DELETE FROM app_installs WHERE app_id = $1")
        .bind(&old.app_id)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    check_names(&mut tx, &new.manifest).await?;
    audit_user(
        &mut tx,
        scope,
        "app.version_changed",
        &new.app_id,
        json!({"from": old.version, "to": new.version, "replaces": old.app_id}),
    )
    .await?;
    new_version_taken(&mut tx, &new.app_id).await?;
    let out = install_of(&mut tx, &new.app_id)
        .await?
        .ok_or_else(Error::not_found)?;
    let internal = |e| Error::new(ErrorKind::Internal, e);
    let from = data.map(|d| d.of(&old.app_id)).transpose().map_err(internal)?;
    let moved = match (data, &from) {
        (Some(d), Some(from)) => d.take(from).map_err(internal)?,
        _ => false,
    };
    let done = async {
        migrate(db, new, data).await?;
        tx.commit().await.map_err(db_err)
    }
    .await;
    if let Err(e) = done {
        if let (true, Some(d), Some(from)) = (moved, data, &from) {
            from.take(d).map_err(internal)?;
        }
        return Err(e);
    }
    Ok(out)
}

/// Goes back to the version used before the last update.
pub async fn rollback(db: &Db, scope: Scope, app_id: &str, accepted: &[String]) -> Result<Install, Error> {
    let previous = {
        let mut tx = db.scoped(scope).await?;
        install_of(&mut tx, app_id)
            .await?
            .ok_or_else(Error::not_found)?
            .previous_checksum
            .ok_or_else(|| conflict("There is no previous version to go back to."))?
    };
    // Migrations are never undone: the app's data stays as the newer version left it.
    switch_version(db, scope, app_id, &previous, accepted, None).await
}

pub async fn set_flags(
    db: &Db,
    scope: Scope,
    app_id: &str,
    enabled: Option<bool>,
    pinned: Option<bool>,
) -> Result<Install, Error> {
    let mut tx = db.scoped(scope).await?;
    let n = sqlx::query(
        "UPDATE app_installs SET enabled = coalesce($2, enabled), pinned = coalesce($3, pinned), updated_at = now()
         WHERE app_id = $1",
    )
    .bind(app_id)
    .bind(enabled)
    .bind(pinned)
    .execute(&mut *tx)
    .await
    .map_err(db_err)?
    .rows_affected();
    if n == 0 {
        return Err(Error::not_found());
    }
    audit_user(
        &mut tx,
        scope,
        "app.settings_changed",
        app_id,
        json!({"enabled": enabled, "pinned": pinned}),
    )
    .await?;
    let out = install_of(&mut tx, app_id).await?.ok_or_else(Error::not_found)?;
    tx.commit().await.map_err(db_err)?;
    Ok(out)
}

/// Uninstalls; the app's secrets go with it. Its data is erased when `erase` is set, otherwise it
/// stays for a later reinstall.
pub async fn uninstall(
    db: &Db,
    scope: Scope,
    app_id: &str,
    data: Option<&crate::store::AppDb>,
    erase: bool,
) -> Result<(), Error> {
    let mut tx = db.scoped(scope).await?;
    let n = sqlx::query("DELETE FROM app_installs WHERE app_id = $1")
        .bind(app_id)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?
        .rows_affected();
    if n == 0 {
        return Err(Error::not_found());
    }
    audit_user(
        &mut tx,
        scope,
        "app.uninstalled",
        app_id,
        json!({"data_erased": erase}),
    )
    .await?;
    tx.commit().await.map_err(db_err)?;
    if erase && let Some(d) = data {
        d.erase().map_err(|e| Error::new(ErrorKind::Internal, e))?;
    }
    Ok(())
}

/// Stores a secret the app declared (its value is never shown again).
pub async fn set_secret(
    db: &Db,
    env: &Envelope,
    scope: Scope,
    app_id: &str,
    name: &str,
    value: &str,
) -> Result<(), Error> {
    if value.is_empty() || value.len() > 4096 {
        return Err(bad("The value must be between 1 and 4096 characters."));
    }
    let mut tx = db.scoped(scope).await?;
    let current = install_of(&mut tx, app_id).await?.ok_or_else(Error::not_found)?;
    let p = package(&mut tx, &current.checksum).await?;
    if !p.manifest.permissions.secrets.iter().any(|s| s.name == name) {
        return Err(bad("The app does not use a secret with this name."));
    }
    let id: Uuid = sqlx::query_scalar("SELECT id FROM app_secrets WHERE app_id = $1 AND name = $2")
        .bind(app_id)
        .bind(name)
        .fetch_optional(&mut *tx)
        .await
        .map_err(db_err)?
        .unwrap_or_else(Uuid::now_v7);
    let sealed = env.seal(scope.tenant_id, id, SECRET_PURPOSE, value.as_bytes())?;
    sqlx::query(
        "INSERT INTO app_secrets (id, tenant_id, user_id, app_id, name, key_version, wrapped_dek, ciphertext)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
         ON CONFLICT (id) DO UPDATE SET key_version = $6, wrapped_dek = $7, ciphertext = $8, updated_at = now()",
    )
    .bind(id)
    .bind(scope.tenant_id)
    .bind(scope.user_id)
    .bind(app_id)
    .bind(name)
    .bind(sealed.key_version as i32)
    .bind(&sealed.wrapped_dek)
    .bind(&sealed.ciphertext)
    .execute(&mut *tx)
    .await
    .map_err(db_err)?;
    audit_user(&mut tx, scope, "app.secret_set", app_id, json!({"name": name})).await?;
    tx.commit().await.map_err(db_err)
}

pub async fn clear_secret(db: &Db, scope: Scope, app_id: &str, name: &str) -> Result<(), Error> {
    let mut tx = db.scoped(scope).await?;
    sqlx::query("DELETE FROM app_secrets WHERE app_id = $1 AND name = $2")
        .bind(app_id)
        .bind(name)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    audit_user(
        &mut tx,
        scope,
        "app.secret_cleared",
        app_id,
        json!({"name": name}),
    )
    .await?;
    tx.commit().await.map_err(db_err)
}

/// Names of the secrets the user has set for an app.
pub async fn secret_names(tx: &mut Tx, app_id: &str) -> Result<Vec<String>, Error> {
    sqlx::query_scalar("SELECT name FROM app_secrets WHERE app_id = $1 ORDER BY name")
        .bind(app_id)
        .fetch_all(&mut **tx)
        .await
        .map_err(db_err)
}

/// Opens a secret for the broker (never returned by the API).
pub async fn open_secret(
    db: &Db,
    env: &Envelope,
    scope: Scope,
    app_id: &str,
    name: &str,
) -> Result<Option<Zeroizing<String>>, Error> {
    let mut tx = db.scoped(scope).await?;
    let row: Option<(Uuid, i32, Vec<u8>, Vec<u8>)> = sqlx::query_as(
        "SELECT id, key_version, wrapped_dek, ciphertext FROM app_secrets WHERE app_id = $1 AND name = $2",
    )
    .bind(app_id)
    .bind(name)
    .fetch_optional(&mut *tx)
    .await
    .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    let Some((id, version, wrapped_dek, ciphertext)) = row else {
        return Ok(None);
    };
    let plain = env.open(
        scope.tenant_id,
        id,
        SECRET_PURPOSE,
        &Sealed {
            key_version: version as u32,
            wrapped_dek,
            ciphertext,
        },
    )?;
    let text = String::from_utf8(plain.to_vec())
        .map_err(|_| Error::new(ErrorKind::Internal, "secret is not text"))?;
    Ok(Some(Zeroizing::new(text)))
}

#[derive(Debug, Clone, Serialize)]
pub struct Block {
    pub id: Uuid,
    pub app_id: Option<String>,
    pub checksum: Option<String>,
    pub signer: Option<String>,
    pub reason: String,
    pub created_at: OffsetDateTime,
}

pub enum BlockTarget {
    App(String),
    Version(String),
    Publisher(String),
}

type BlockRow = (
    Uuid,
    Option<String>,
    Option<String>,
    Option<String>,
    String,
    OffsetDateTime,
);

pub async fn blocks(tx: &mut Tx) -> Result<Vec<Block>, Error> {
    let rows: Vec<BlockRow> = sqlx::query_as(
        "SELECT id, app_id, checksum, signer, reason, created_at FROM app_blocks ORDER BY created_at DESC",
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(rows
        .into_iter()
        .map(|(id, app_id, checksum, signer, reason, created_at)| Block {
            id,
            app_id,
            checksum,
            signer,
            reason,
            created_at,
        })
        .collect())
}

/// Emergency disable (administrators): takes effect at the next tool call, for everyone.
pub async fn block(db: &Db, scope: Scope, target: BlockTarget, reason: &str) -> Result<Block, Error> {
    let reason = reason.trim();
    if reason.is_empty() || reason.chars().count() > 500 {
        return Err(bad("Give a reason (up to 500 characters)."));
    }
    let (app_id, checksum, signer) = match target {
        BlockTarget::App(a) => (Some(a), None, None),
        BlockTarget::Version(c) => (None, Some(c), None),
        BlockTarget::Publisher(s) => (None, None, Some(s)),
    };
    let id = Uuid::now_v7();
    let mut tx = db.scoped(scope).await?;
    sqlx::query("INSERT INTO app_blocks (id, app_id, checksum, signer, reason, created_by) VALUES ($1, $2, $3, $4, $5, $6)")
        .bind(id)
        .bind(&app_id)
        .bind(&checksum)
        .bind(&signer)
        .bind(reason)
        .bind(scope.user_id)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    audit(
        &mut tx,
        AuditEntry {
            tenant_id: Some(scope.tenant_id),
            actor_type: "user",
            actor_id: Some(scope.user_id),
            target_type: Some("app_block"),
            target_id: Some(id.to_string()),
            metadata: json!({"app_id": app_id, "checksum": checksum, "signer": signer}),
            ..AuditEntry::new("app.blocked", "success")
        },
    )
    .await?;
    let b = blocks(&mut tx)
        .await?
        .into_iter()
        .find(|b| b.id == id)
        .ok_or_else(Error::not_found)?;
    tx.commit().await.map_err(db_err)?;
    Ok(b)
}

pub async fn unblock(db: &Db, scope: Scope, id: Uuid) -> Result<(), Error> {
    let mut tx = db.scoped(scope).await?;
    let n = sqlx::query("DELETE FROM app_blocks WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?
        .rows_affected();
    if n == 0 {
        return Err(Error::not_found());
    }
    audit(
        &mut tx,
        AuditEntry {
            tenant_id: Some(scope.tenant_id),
            actor_type: "user",
            actor_id: Some(scope.user_id),
            target_type: Some("app_block"),
            target_id: Some(id.to_string()),
            ..AuditEntry::new("app.unblocked", "success")
        },
    )
    .await?;
    tx.commit().await.map_err(db_err)
}

/// The user's enabled, unblocked apps with tools: what agents may call in this run.
pub async fn runnable(db: &Db, scope: Scope) -> Result<Vec<PackageInfo>, Error> {
    let mut tx = db.scoped(scope).await?;
    let rows: Vec<PackageRow> = sqlx::query_as(
        "SELECT p.checksum, p.app_id, p.version, p.manifest, p.signer, p.trusted, p.source, p.registry, p.size, p.added_at,
                NULL::text
         FROM app_installs i JOIN app_packages p ON p.checksum = i.checksum
         WHERE i.enabled AND app_block_reason(p.checksum) IS NULL
           AND jsonb_array_length(coalesce(p.manifest->'tools', '[]'::jsonb)) > 0
         ORDER BY p.app_id",
    )
    .fetch_all(&mut *tx)
    .await
    .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    rows.into_iter().map(package_info).collect()
}
