//! Serving a registry (ADR-0020): people submit signed packages, automatic checks run at once,
//! administrators review them, and only what they approve enters the signed index other
//! instances read.
//!
//! Submissions are kept whole (the exact package bytes) so reviewers see what will be served.
//! The index is rebuilt and signed in the same transaction as every publish or unpublish, with a
//! serial that only grows. Everything is audited and the submitter is told of each decision.

use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{AuditEntry, Db, Scope, Tx, audit, db_err, sqlx};
use bragnan_notify::{New, Priority, notify_system, text};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
use uuid::Uuid;

use crate::{
    manifest::{self, Manifest},
    package::{self, Package},
    registry::{self, Published},
    runtime::Runtime,
};

/// The registry this instance serves: its name and signing key (PKCS#8, base64).
#[derive(Clone)]
pub struct Signer {
    pub name: String,
    pub key: String,
}

impl std::fmt::Debug for Signer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Signer")
            .field("name", &self.name)
            .finish_non_exhaustive()
    }
}

const MAX_NOTES: usize = 4000;
const MAX_REASON: usize = 1000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CheckStatus {
    Pass,
    Warn,
    Fail,
}

/// One automatic check: `code` names it (`signature`, `publishable`, `license`, `module`,
/// `version`, `publisher`, `permissions`, `blocked`, `size`), `detail` explains the outcome.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Check {
    pub code: String,
    pub status: CheckStatus,
    pub detail: String,
}

fn check(code: &str, status: CheckStatus, detail: impl Into<String>) -> Check {
    Check {
        code: code.into(),
        status,
        detail: detail.into(),
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Submission {
    pub id: Uuid,
    pub app_id: String,
    pub version: String,
    pub checksum: String,
    pub signer: Option<String>,
    pub manifest: Manifest,
    pub size: i64,
    pub notes: String,
    pub checks: Vec<Check>,
    /// `pending`, `published`, `rejected`, `withdrawn` or `unpublished`.
    pub status: String,
    pub reason: Option<String>,
    /// The submitter is the caller.
    pub mine: bool,
    /// Display name of the submitter (reviewers only).
    pub submitter: Option<String>,
    pub reviewed_at: Option<OffsetDateTime>,
    pub published_at: Option<OffsetDateTime>,
    pub created_at: OffsetDateTime,
}

/// A file of a submitted package, for reviewers.
#[derive(Debug, Clone, Serialize)]
pub struct FileInfo {
    pub path: String,
    pub size: u64,
    pub sha256: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Detail {
    pub submission: Submission,
    pub files: Vec<FileInfo>,
    /// The latest version this registry published before, if any.
    pub previous_version: Option<String>,
    /// Permissions this version adds to the previously published one (all of them for a first
    /// version).
    pub new_permissions: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Info {
    pub name: String,
    /// The public key other instances configure with this registry's URL.
    pub public_key: String,
    pub serial: i64,
    pub published: i64,
    pub pending: i64,
}

fn bad(msg: impl Into<String>) -> Error {
    Error::new(ErrorKind::BadRequest, msg)
}

fn conflict(msg: impl Into<String>) -> Error {
    Error::new(ErrorKind::Conflict, msg)
}

fn now_rfc3339() -> Result<String, Error> {
    OffsetDateTime::now_utc()
        .replace_nanosecond(0)
        .map_err(Error::internal)?
        .format(&Rfc3339)
        .map_err(Error::internal)
}

/// A short, readable fingerprint of a publisher key.
pub fn fingerprint(key: &str) -> String {
    package::sha256_hex(key.as_bytes())[..16].to_string()
}

/// What this registry already published for an app: (version, signer, manifest), newest first.
async fn history(db: &Db, app_id: &str) -> Result<Vec<(String, Option<String>, Value)>, Error> {
    let mut rows: Vec<(String, Option<String>, Value)> = sqlx::query_as(
        "SELECT version, signer, manifest FROM registry_submissions
         WHERE app_id = $1 AND status IN ('published', 'unpublished')",
    )
    .bind(app_id)
    .fetch_all(db.system())
    .await
    .map_err(db_err)?;
    rows.sort_by(|a, b| {
        let v = |s: &str| semver::Version::parse(s).ok();
        v(&b.0).cmp(&v(&a.0))
    });
    Ok(rows)
}

/// Runs the automatic checks. Published and blocked facts are read on the system path: they are
/// public (the index) or instance-wide (blocks).
pub async fn run_checks(db: &Db, runtime: &Runtime, pkg: &Package, size: usize) -> Result<Vec<Check>, Error> {
    use CheckStatus::{Fail, Pass, Warn};
    let m = &pkg.manifest;
    let mut out = Vec::new();

    out.push(match &pkg.signer {
        Some(k) => check(
            "signature",
            Pass,
            format!("Signed by publisher key {}.", fingerprint(k)),
        ),
        None => check(
            "signature",
            Fail,
            "The package is not signed. Sign it with `bragnan app package --key`.",
        ),
    });
    out.push(match m.check_publishable() {
        // The instances that read this registry install apps from it (ADR-0020).
        Ok(()) if m.kind != manifest::Kind::App => check(
            "publishable",
            Fail,
            "This registry lists apps. Publish a skill to the catalog, from Skills.",
        ),
        Ok(()) => check(
            "publishable",
            Pass,
            format!(
                "{} screenshot(s) and a link to the author or project.",
                m.screenshots.len()
            ),
        ),
        Err(e) => check("publishable", Fail, e.to_string()),
    });
    let license_file = ["LICENSE", "LICENSE.md", "LICENSE.txt"]
        .iter()
        .any(|f| pkg.files.contains_key(*f));
    out.push(if license_file {
        check("license", Pass, format!("{} with its licence text.", m.license))
    } else {
        check(
            "license",
            Warn,
            format!(
                "The manifest says {} but the package has no LICENSE file.",
                m.license
            ),
        )
    });
    let code = if m.script.is_some() {
        "The JavaScript script runs and registers"
    } else {
        "The WebAssembly module compiles and offers"
    };
    out.push(if m.has_code() {
        match runtime.verify(pkg).await {
            Ok(_) => check("module", Pass, format!("{code} {} tool(s).", m.tools.len())),
            Err(e) => check("module", Fail, e.to_string()),
        }
    } else {
        check("module", Pass, "No code: interface only.")
    });

    let previous = history(db, &m.id).await?;
    let newest = previous
        .iter()
        .filter_map(|(v, _, _)| semver::Version::parse(v).ok())
        .max();
    out.push(match &newest {
        None => check(
            "version",
            Pass,
            format!("First version of {} in this registry.", m.id),
        ),
        Some(v) if m.semver() > *v => check("version", Pass, format!("Newer than {v}.")),
        Some(v) => check(
            "version",
            Fail,
            format!("This registry already published {v}; submit a newer version."),
        ),
    });
    let other_key = previous
        .iter()
        .filter_map(|(_, s, _)| s.as_deref())
        .find(|s| pkg.signer.as_deref() != Some(*s));
    out.push(match (other_key, &pkg.signer) {
        (Some(k), _) => check(
            "publisher",
            Fail,
            format!(
                "{} was published with another publisher key ({}). Only that publisher can publish new versions.",
                m.id,
                fingerprint(k)
            ),
        ),
        (None, Some(_)) if !previous.is_empty() => check("publisher", Pass, "Same publisher key as before."),
        _ => check("publisher", Pass, "New app id."),
    });

    let perms = m.permission_list();
    let notable: Vec<&String> = perms
        .iter()
        .filter(|p| p.starts_with("network:") || p.starts_with("secret:") || p.ends_with(":external"))
        .collect();
    out.push(if notable.is_empty() {
        check(
            "permissions",
            Pass,
            "No network access, secrets or external effects.",
        )
    } else {
        check(
            "permissions",
            Warn,
            format!(
                "Check these permissions against what the app does: {}.",
                notable.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(", ")
            ),
        )
    });

    let blocked: Option<String> = sqlx::query_scalar(
        "SELECT reason FROM app_blocks WHERE app_id = $1 OR checksum = $2 OR signer = $3 LIMIT 1",
    )
    .bind(&m.id)
    .bind(&pkg.checksum)
    .bind(&pkg.signer)
    .fetch_optional(db.system())
    .await
    .map_err(db_err)?;
    out.push(match blocked {
        Some(reason) => check("blocked", Fail, format!("Blocked on this instance: {reason}")),
        None => check("blocked", Pass, "Not blocked on this instance."),
    });
    out.push(check(
        "size",
        Pass,
        format!("{} KB package, {} files.", size.div_ceil(1024), pkg.files.len()),
    ));
    Ok(out)
}

fn failed(checks: &[Check]) -> Vec<&str> {
    checks
        .iter()
        .filter(|c| c.status == CheckStatus::Fail)
        .map(|c| c.code.as_str())
        .collect()
}

type Row = (
    Uuid,
    String,
    String,
    String,
    Option<String>,
    Value,
    i64,
    String,
    Value,
    String,
    Option<String>,
    Option<Uuid>,
    Option<OffsetDateTime>,
    Option<OffsetDateTime>,
    OffsetDateTime,
);

const COLUMNS: &str = "id, app_id, version, checksum, signer, manifest, size, notes, checks, status, reason, \
     submitted_by, reviewed_at, published_at, created_at";

fn from_row(r: Row, me: Uuid) -> Result<Submission, Error> {
    let (
        id,
        app_id,
        version,
        checksum,
        signer,
        manifest,
        size,
        notes,
        checks,
        status,
        reason,
        submitted_by,
        reviewed_at,
        published_at,
        created_at,
    ) = r;
    Ok(Submission {
        id,
        app_id,
        version,
        checksum,
        signer,
        manifest: serde_json::from_value(manifest).map_err(Error::internal)?,
        size,
        notes,
        checks: serde_json::from_value(checks).map_err(Error::internal)?,
        status,
        reason,
        mine: submitted_by == Some(me),
        submitter: None,
        reviewed_at,
        published_at,
        created_at,
    })
}

async fn names(db: &Db, ids: Vec<Uuid>) -> Result<std::collections::HashMap<Uuid, String>, Error> {
    let rows: Vec<(Uuid, String)> = sqlx::query_as("SELECT id, display_name FROM users WHERE id = ANY ($1)")
        .bind(ids)
        .fetch_all(db.system())
        .await
        .map_err(db_err)?;
    Ok(rows.into_iter().collect())
}

async fn submitter_ids(tx: &mut Tx, ids: &[Uuid]) -> Result<Vec<(Uuid, Option<Uuid>)>, Error> {
    sqlx::query_as("SELECT id, submitted_by FROM registry_submissions WHERE id = ANY ($1)")
        .bind(ids)
        .fetch_all(&mut **tx)
        .await
        .map_err(db_err)
}

/// Submissions the caller may see: their own, or every one for reviewers (`all`), newest first.
/// Reviewers also see who submitted.
pub async fn list(db: &Db, scope: Scope, admin: bool, all: bool) -> Result<Vec<Submission>, Error> {
    let mut tx = db.scoped(scope).await?;
    let rows: Vec<Row> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM registry_submissions
         WHERE ($1 OR submitted_by = app_user())
         ORDER BY created_at DESC LIMIT 500"
    )))
    .bind(all && admin)
    .fetch_all(&mut *tx)
    .await
    .map_err(db_err)?;
    let mut out: Vec<Submission> = rows
        .into_iter()
        .map(|r| from_row(r, scope.user_id))
        .collect::<Result<_, _>>()?;
    if admin {
        let ids: Vec<Uuid> = out.iter().map(|s| s.id).collect();
        let by = submitter_ids(&mut tx, &ids).await?;
        let who = names(db, by.iter().filter_map(|(_, u)| *u).collect()).await?;
        for s in &mut out {
            s.submitter = by
                .iter()
                .find(|(id, _)| *id == s.id)
                .and_then(|(_, u)| u.and_then(|u| who.get(&u).cloned()));
        }
    }
    tx.commit().await.map_err(db_err)?;
    Ok(out)
}

async fn load(tx: &mut Tx, id: Uuid, me: Uuid) -> Result<(Submission, Option<Uuid>), Error> {
    let row: Option<Row> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM registry_submissions WHERE id = $1"
    )))
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?;
    let row = row.ok_or_else(Error::not_found)?;
    let by = row.11;
    Ok((from_row(row, me)?, by))
}

async fn bytes_of(tx: &mut Tx, id: Uuid) -> Result<Vec<u8>, Error> {
    sqlx::query_scalar("SELECT bytes FROM registry_submissions WHERE id = $1")
        .bind(id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db_err)?
        .ok_or_else(Error::not_found)
}

/// Submits a package for review. Unreadable packages are refused; a package that fails an
/// automatic check is kept as `rejected` with the checks, so the submitter sees what to fix.
pub async fn submit(
    db: &Db,
    scope: Scope,
    runtime: &Runtime,
    bytes: &[u8],
    notes: &str,
) -> Result<Submission, Error> {
    let notes = notes.trim();
    if notes.chars().count() > MAX_NOTES {
        return Err(bad("Notes are limited to 4000 characters."));
    }
    let pkg = package::read(bytes).map_err(|e| bad(format!("This is not a valid app package: {e}")))?;
    let checks = run_checks(db, runtime, &pkg, bytes.len()).await?;
    let failures = failed(&checks);
    let (status, reason) = if failures.is_empty() {
        ("pending", None)
    } else {
        (
            "rejected",
            Some(format!("The automatic checks failed: {}.", failures.join(", "))),
        )
    };
    let m = &pkg.manifest;
    let id = Uuid::now_v7();
    let mut tx = db.scoped(scope).await?;
    crate::limits::check_submission(&mut tx).await?;
    let live: Option<String> = sqlx::query_scalar(
        "SELECT status FROM registry_submissions WHERE app_id = $1 AND version = $2 AND status IN ('pending', 'published')",
    )
    .bind(&m.id)
    .bind(&m.version)
    .fetch_optional(db.system())
    .await
    .map_err(db_err)?;
    if let Some(s) = live {
        return Err(conflict(if s == "published" {
            format!(
                "{} {} is already published; submit a newer version.",
                m.id, m.version
            )
        } else {
            format!("{} {} is already waiting for review.", m.id, m.version)
        }));
    }
    sqlx::query(
        "INSERT INTO registry_submissions
           (id, tenant_id, submitted_by, app_id, version, checksum, signer, manifest, bytes, size, notes, checks, status, reason)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14)",
    )
    .bind(id)
    .bind(scope.tenant_id)
    .bind(scope.user_id)
    .bind(&m.id)
    .bind(&m.version)
    .bind(&pkg.checksum)
    .bind(&pkg.signer)
    .bind(serde_json::to_value(m).map_err(Error::internal)?)
    .bind(bytes)
    .bind(bytes.len() as i64)
    .bind(notes)
    .bind(serde_json::to_value(&checks).map_err(Error::internal)?)
    .bind(status)
    .bind(&reason)
    .execute(&mut *tx)
    .await
    .map_err(|e| match e {
        sqlx::Error::Database(d) if d.is_unique_violation() => {
            conflict(format!("{} {} was submitted at the same time.", m.id, m.version))
        }
        other => db_err(other),
    })?;
    audit(
        &mut tx,
        AuditEntry {
            tenant_id: Some(scope.tenant_id),
            actor_type: "user",
            actor_id: Some(scope.user_id),
            target_type: Some("registry_submission"),
            target_id: Some(id.to_string()),
            metadata: json!({"app_id": m.id, "version": m.version, "checksum": pkg.checksum, "status": status}),
            ..AuditEntry::new("registry.submitted", "success")
        },
    )
    .await?;
    let (s, _) = load(&mut tx, id, scope.user_id).await?;
    tx.commit().await.map_err(db_err)?;
    if status == "pending" {
        tell_reviewers(db, &s).await?;
    }
    Ok(s)
}

async fn tell_reviewers(db: &Db, s: &Submission) -> Result<(), Error> {
    let admins: Vec<(Uuid, String)> =
        sqlx::query_as("SELECT id, locale FROM users WHERE is_instance_admin AND disabled_at IS NULL")
            .fetch_all(db.system())
            .await
            .map_err(db_err)?;
    for (id, locale) in admins {
        let t = text::texts(&locale);
        let app = manifest::localized(&s.manifest.name, &locale);
        notify_system(
            db.system(),
            New {
                user_id: id,
                kind: "registry.submission",
                title: text::fill(t.submission_title, &[("app", app), ("version", &s.version)]),
                body: Some(t.submission_body.to_owned()),
                subject: json!({"kind": "app_submission", "id": s.id}),
                priority: Priority::Normal,
                group_key: Some("registry.submission".into()),
                dedup_key: Some(format!("registry.submission:{}", s.id)),
            },
        )
        .await?;
    }
    Ok(())
}

async fn tell_submitter(db: &Db, s: &Submission, submitter: Option<Uuid>, kind: &str) -> Result<(), Error> {
    let Some(user) = submitter else {
        return Ok(());
    };
    let locale: Option<String> = sqlx::query_scalar("SELECT locale FROM users WHERE id = $1")
        .bind(user)
        .fetch_optional(db.system())
        .await
        .map_err(db_err)?;
    let locale = locale.unwrap_or_else(|| "en".into());
    let t = text::texts(&locale);
    let app = manifest::localized(&s.manifest.name, &locale);
    let (title, body) = match kind {
        "published" => (t.published_title, Some(t.published_body.to_owned())),
        "rejected" => (t.rejected_title, s.reason.clone()),
        _ => (t.unpublished_title, s.reason.clone()),
    };
    notify_system(
        db.system(),
        New {
            user_id: user,
            kind: "registry.decision",
            title: text::fill(title, &[("app", app), ("version", &s.version)]),
            body,
            subject: json!({"kind": "app_submission", "id": s.id}),
            priority: Priority::Normal,
            group_key: None,
            dedup_key: Some(format!("registry.{kind}:{}", s.id)),
        },
    )
    .await?;
    Ok(())
}

/// One submission with its files and what it changes, for the submitter and reviewers.
pub async fn detail(db: &Db, scope: Scope, admin: bool, id: Uuid) -> Result<Detail, Error> {
    let mut tx = db.scoped(scope).await?;
    let (mut s, by) = load(&mut tx, id, scope.user_id).await?;
    let bytes = bytes_of(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    if admin {
        s.submitter = match by {
            Some(u) => names(db, vec![u]).await?.remove(&u),
            None => None,
        };
    }
    let pkg = package::read(&bytes)?;
    let files = pkg
        .files
        .iter()
        .map(|(p, d)| FileInfo {
            path: p.clone(),
            size: d.len() as u64,
            sha256: package::sha256_hex(d),
        })
        .collect();
    let previous = history(db, &s.app_id)
        .await?
        .into_iter()
        .filter(|(v, _, _)| *v != s.version)
        .find_map(|(v, _, m)| serde_json::from_value::<Manifest>(m).ok().map(|m| (v, m)));
    let new_permissions = match &previous {
        Some((_, prev)) => s.manifest.new_permissions(prev),
        None => s.manifest.permission_list(),
    };
    Ok(Detail {
        submission: s,
        files,
        previous_version: previous.map(|(v, _)| v),
        new_permissions,
    })
}

/// A readable file of a submission (icon, screenshots, documents) for the submitter and reviewers.
pub async fn file(db: &Db, scope: Scope, id: Uuid, path: &str) -> Result<Vec<u8>, Error> {
    let mut tx = db.scoped(scope).await?;
    let (s, _) = load(&mut tx, id, scope.user_id).await?;
    let bytes = bytes_of(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    let m = &s.manifest;
    let name = path.rsplit('/').next().unwrap_or(path);
    let readable = m.icon.as_deref() == Some(path)
        || m.screenshots.iter().any(|p| p == path)
        || name.starts_with("LICENSE")
        || name == "NOTICE"
        || path.ends_with(".md")
        || path.ends_with(".txt");
    if !readable || !manifest::valid_path(path) {
        return Err(Error::not_found());
    }
    let pkg = package::read(&bytes)?;
    pkg.file(path).map(<[u8]>::to_vec).ok_or_else(Error::not_found)
}

/// The submitter withdraws a submission still waiting for review.
pub async fn withdraw(db: &Db, scope: Scope, id: Uuid) -> Result<(), Error> {
    let mut tx = db.scoped(scope).await?;
    let done: bool = sqlx::query_scalar("SELECT app_registry_withdraw($1)")
        .bind(id)
        .fetch_one(&mut *tx)
        .await
        .map_err(db_err)?;
    if !done {
        return Err(conflict(
            "Only your own submissions waiting for review can be withdrawn.",
        ));
    }
    audit(
        &mut tx,
        AuditEntry {
            tenant_id: Some(scope.tenant_id),
            actor_type: "user",
            actor_id: Some(scope.user_id),
            target_type: Some("registry_submission"),
            target_id: Some(id.to_string()),
            ..AuditEntry::new("registry.withdrawn", "success")
        },
    )
    .await?;
    tx.commit().await.map_err(db_err)
}

fn clean_reason(reason: Option<&str>) -> Result<String, Error> {
    let r = reason.unwrap_or_default().trim();
    if r.is_empty() || r.chars().count() > MAX_REASON {
        return Err(bad(
            "Give a reason the submitter can act on (up to 1000 characters).",
        ));
    }
    Ok(r.to_owned())
}

/// A reviewer's decision on a pending submission. Approving runs the automatic checks again
/// (blocks or another version may have appeared since), publishes it and re-signs the index.
pub async fn review(
    db: &Db,
    scope: Scope,
    signer: &Signer,
    runtime: &Runtime,
    id: Uuid,
    approve: bool,
    reason: Option<&str>,
) -> Result<Submission, Error> {
    let reason = if approve {
        None
    } else {
        Some(clean_reason(reason)?)
    };
    let mut tx = db.scoped(scope).await?;
    let (current, by) = load(&mut tx, id, scope.user_id).await?;
    if current.status != "pending" {
        return Err(conflict("This submission is no longer waiting for review."));
    }
    if approve {
        let bytes = bytes_of(&mut tx, id).await?;
        let pkg = package::read(&bytes)?;
        let checks = run_checks(db, runtime, &pkg, bytes.len()).await?;
        let failures = failed(&checks);
        if !failures.is_empty() {
            return Err(conflict(format!(
                "The automatic checks fail now: {}. Reject it or ask for a new version.",
                failures.join(", ")
            )));
        }
        sqlx::query("UPDATE registry_submissions SET checks = $2 WHERE id = $1")
            .bind(id)
            .bind(serde_json::to_value(&checks).map_err(Error::internal)?)
            .execute(&mut *tx)
            .await
            .map_err(db_err)?;
    }
    let status = if approve { "published" } else { "rejected" };
    sqlx::query(
        "UPDATE registry_submissions
         SET status = $2, reason = $3, reviewed_by = $4, reviewed_at = now(),
             published_at = CASE WHEN $2 = 'published' THEN now() END
         WHERE id = $1 AND status = 'pending'",
    )
    .bind(id)
    .bind(status)
    .bind(&reason)
    .bind(scope.user_id)
    .execute(&mut *tx)
    .await
    .map_err(db_err)?;
    if approve {
        rebuild_index(&mut tx, signer).await?;
    }
    audit(
        &mut tx,
        AuditEntry {
            tenant_id: Some(scope.tenant_id),
            actor_type: "user",
            actor_id: Some(scope.user_id),
            target_type: Some("registry_submission"),
            target_id: Some(id.to_string()),
            metadata: json!({
                "app_id": current.app_id, "version": current.version, "checksum": current.checksum,
                "self_review": by == Some(scope.user_id),
            }),
            ..AuditEntry::new(
                if approve {
                    "registry.published"
                } else {
                    "registry.rejected"
                },
                "success",
            )
        },
    )
    .await?;
    let (s, _) = load(&mut tx, id, scope.user_id).await?;
    tx.commit().await.map_err(db_err)?;
    tell_submitter(db, &s, by, status).await?;
    Ok(s)
}

/// Removes a published version from the index (a problem found after publication). Instances
/// that read the registry stop offering it at their next refresh; to stop it where it is
/// installed, their administrators block it.
pub async fn unpublish(
    db: &Db,
    scope: Scope,
    signer: &Signer,
    id: Uuid,
    reason: &str,
) -> Result<Submission, Error> {
    let reason = clean_reason(Some(reason))?;
    let mut tx = db.scoped(scope).await?;
    let (current, by) = load(&mut tx, id, scope.user_id).await?;
    if current.status != "published" {
        return Err(conflict("Only published versions can be unpublished."));
    }
    sqlx::query(
        "UPDATE registry_submissions SET status = 'unpublished', reason = $2, reviewed_by = $3, reviewed_at = now()
         WHERE id = $1",
    )
    .bind(id)
    .bind(&reason)
    .bind(scope.user_id)
    .execute(&mut *tx)
    .await
    .map_err(db_err)?;
    rebuild_index(&mut tx, signer).await?;
    audit(
        &mut tx,
        AuditEntry {
            tenant_id: Some(scope.tenant_id),
            actor_type: "user",
            actor_id: Some(scope.user_id),
            target_type: Some("registry_submission"),
            target_id: Some(id.to_string()),
            metadata: json!({"app_id": current.app_id, "version": current.version, "checksum": current.checksum}),
            ..AuditEntry::new("registry.unpublished", "success")
        },
    )
    .await?;
    let (s, _) = load(&mut tx, id, scope.user_id).await?;
    tx.commit().await.map_err(db_err)?;
    tell_submitter(db, &s, by, "unpublished").await?;
    Ok(s)
}

/// Rebuilds and signs the index from the published submissions, with the next serial.
async fn rebuild_index(conn: &mut sqlx::PgConnection, signer: &Signer) -> Result<i64, Error> {
    let rows: Vec<(String, Option<String>, Value, i64, OffsetDateTime)> = sqlx::query_as(
        "SELECT checksum, signer, manifest, size, published_at FROM registry_submissions
         WHERE status = 'published' ORDER BY app_id",
    )
    .fetch_all(&mut *conn)
    .await
    .map_err(db_err)?;
    let mut manifests = Vec::with_capacity(rows.len());
    for (checksum, key, m, size, at) in &rows {
        let m: Manifest = serde_json::from_value(m.clone()).map_err(Error::internal)?;
        let key = key
            .clone()
            .ok_or_else(|| Error::new(ErrorKind::Internal, "a published package has no signer"))?;
        let at = at.format(&Rfc3339).map_err(Error::internal)?;
        manifests.push((m, checksum.clone(), key, *size, at));
    }
    let published = manifests
        .iter()
        .map(|(m, checksum, key, size, at)| Published {
            manifest: m,
            entry: registry::version_entry(m, checksum, key, (*size).max(0) as u64, at),
        })
        .collect();
    let serial: i64 = sqlx::query_scalar("SELECT coalesce(max(serial), 0) + 1 FROM registry_index")
        .fetch_one(&mut *conn)
        .await
        .map_err(db_err)?;
    let index = registry::build_index(&signer.name, serial as u64, &now_rfc3339()?, published);
    let (body, signature) = registry::sign(&index, &signer.key)?;
    sqlx::query(
        "INSERT INTO registry_index (singleton, serial, body, signature, updated_at) VALUES (true, $1, $2, $3, now())
         ON CONFLICT (singleton) DO UPDATE SET serial = $1, body = $2, signature = $3, updated_at = now()",
    )
    .bind(serial)
    .bind(body)
    .bind(signature)
    .execute(&mut *conn)
    .await
    .map_err(db_err)?;
    Ok(serial)
}

/// At start-up: makes sure the served index exists and is signed by the configured key under the
/// configured name (after a key rotation or a rename it is re-signed with the next serial).
pub async fn prepare(db: &Db, signer: &Signer) -> Result<(), Error> {
    let public = registry::public_key(&signer.key)?;
    let mut tx = db.system().begin().await.map_err(db_err)?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext('registry_index'))")
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    let current: Option<(Vec<u8>, String, i64)> =
        sqlx::query_as("SELECT body, signature, serial FROM registry_index")
            .fetch_optional(&mut *tx)
            .await
            .map_err(db_err)?;
    let fresh = current.is_some_and(|(body, sig, serial)| {
        registry::verify(&body, sig.as_bytes(), &public, Some(serial.max(0) as u64))
            .is_ok_and(|i| i.name == signer.name)
    });
    if !fresh {
        rebuild_index(&mut tx, signer).await?;
    }
    tx.commit().await.map_err(db_err)
}

/// The served index and its signature (public).
pub async fn served_index(db: &Db) -> Result<Option<(Vec<u8>, String)>, Error> {
    sqlx::query_as("SELECT body, signature FROM registry_index")
        .fetch_optional(db.system())
        .await
        .map_err(db_err)
}

/// A published package's bytes (public: it is listed in the index).
pub async fn published_package(db: &Db, checksum: &str) -> Result<Option<Vec<u8>>, Error> {
    sqlx::query_scalar(
        "SELECT bytes FROM registry_submissions WHERE checksum = $1 AND status = 'published' LIMIT 1",
    )
    .bind(checksum)
    .fetch_optional(db.system())
    .await
    .map_err(db_err)
}

/// What the Publish screen shows about this registry.
pub async fn info(db: &Db, signer: &Signer) -> Result<Info, Error> {
    let (serial, published, pending): (i64, i64, i64) = sqlx::query_as(
        "SELECT (SELECT coalesce(max(serial), 0) FROM registry_index),
                (SELECT count(*) FROM registry_submissions WHERE status = 'published'),
                (SELECT count(*) FROM registry_submissions WHERE status = 'pending')",
    )
    .fetch_one(db.system())
    .await
    .map_err(db_err)?;
    Ok(Info {
        name: signer.name.clone(),
        public_key: registry::public_key(&signer.key)?,
        serial,
        published,
        pending,
    })
}
