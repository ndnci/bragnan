//! Files (S-001..S-005): folders, files with versions, favorites and tags, a trash, malware scan
//! state, quotas, expiring share links and short-lived signed URLs.
//!
//! - Access follows the workspace: members read, owners/admins/members write, viewers only read
//!   (RLS through `app_workspaces()` / `app_can_write()`).
//! - Bytes go to the tenant's active storage backend under an opaque key; the database records
//!   which backend holds each version. Removing a version queues its object for deletion
//!   (`storage_orphans`), so a database rollback never leaves a file without its bytes.
//! - The content type is sniffed from the bytes. Quarantined (infected) files are never served.

pub mod arrange;
pub mod backends;
pub mod comments;
pub mod links;
pub mod migrate;
pub mod names;
pub mod notes;
pub mod organize;
pub mod picture;
pub mod places;
pub mod scan;
pub mod sniff;
pub mod taken;
pub mod together;

use bragnan_core::blocks::{Blocked, Kind};
use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{Db, Scope, Tx, db_err, sqlx, tries};
use bragnan_storage::{SharedStore, Staged};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::PgPool;
use time::OffsetDateTime;
use uuid::Uuid;

pub use backends::Stores;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, sqlx::Type, utoipa::ToSchema)]
#[sqlx(type_name = "file_scan_status", rename_all = "snake_case")]
#[serde(rename_all = "snake_case")]
#[schema(as = FileScanStatus)]
pub enum ScanStatus {
    Pending,
    Clean,
    Infected,
    /// No scanner is configured.
    Skipped,
    Failed,
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow, utoipa::ToSchema)]
pub struct Folder {
    pub id: Uuid,
    pub workspace_id: Uuid,
    pub parent_id: Option<Uuid>,
    pub name: String,
    /// Files and folders in it, not counting what is inside those.
    pub items: i64,
    pub favorite: bool,
    pub can_edit: bool,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    pub updated_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339::option")]
    pub deleted_at: Option<OffsetDateTime>,
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow, utoipa::ToSchema)]
#[schema(as = FileEntry)]
pub struct File {
    pub id: Uuid,
    pub workspace_id: Uuid,
    pub folder_id: Option<Uuid>,
    pub name: String,
    pub mime: String,
    pub size: i64,
    pub sha256: String,
    pub current_version: i32,
    pub versions: i64,
    pub tags: Vec<String>,
    #[schema(value_type = Object)]
    pub provenance: Value,
    pub scan_status: ScanStatus,
    pub scan_detail: Option<String>,
    pub favorite: bool,
    pub can_edit: bool,
    pub created_by: Option<Uuid>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    pub updated_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339::option")]
    pub deleted_at: Option<OffsetDateTime>,
}

const FILE_COLUMNS: &str =
    "f.id, f.workspace_id, f.folder_id, f.name, f.mime, f.size, f.sha256, f.current_version,
    (SELECT count(*) FROM file_versions v WHERE v.file_id = f.id) AS versions,
    f.tags, f.provenance, f.scan_status, f.scan_detail,
    EXISTS (SELECT 1 FROM file_favorites ff WHERE ff.file_id = f.id AND ff.user_id = app_user()) AS favorite,
    app_can_write(f.workspace_id) AS can_edit,
    f.created_by, f.created_at, f.updated_at, f.deleted_at";

const FOLDER_COLUMNS: &str = "d.id, d.workspace_id, d.parent_id, d.name,
    (SELECT count(*) FROM files x WHERE x.folder_id = d.id AND x.deleted_at IS NOT DISTINCT FROM d.deleted_at)
      + (SELECT count(*) FROM folders x WHERE x.parent_id = d.id AND x.deleted_at IS NOT DISTINCT FROM d.deleted_at) AS items,
    EXISTS (SELECT 1 FROM folder_favorites df WHERE df.folder_id = d.id AND df.user_id = app_user()) AS favorite,
    app_can_write(d.workspace_id) AS can_edit,
    d.created_at, d.updated_at, d.deleted_at";

#[derive(Debug, Clone, Serialize, sqlx::FromRow, utoipa::ToSchema)]
#[schema(as = FileVersion)]
pub struct Version {
    pub id: Uuid,
    pub version: i32,
    pub size: i64,
    pub sha256: String,
    pub mime: String,
    pub created_by: Option<Uuid>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

// ── Workspaces and quotas ───────────────────────────────────────────────────

/// The workspace to use: the given one when the caller may write there, else their personal one.
pub async fn writable_workspace(tx: &mut Tx, ws: Option<Uuid>) -> Result<Uuid, Error> {
    let found: Option<Uuid> = match ws {
        Some(ws) => sqlx::query_scalar("SELECT id FROM workspaces WHERE id = $1 AND app_can_write(id)")
            .bind(ws)
            .fetch_optional(&mut **tx)
            .await
            .map_err(db_err)?,
        None => sqlx::query_scalar(
            // The only space the transaction is about, or the person's own.
            "SELECT w.id FROM workspaces w JOIN memberships m ON m.workspace_id = w.id
             WHERE m.user_id = app_user()
               AND CASE WHEN app_space() IS NULL THEN w.kind = 'personal'
                        ELSE w.id = app_space() AND app_can_write(w.id) END
             ORDER BY w.created_at LIMIT 1",
        )
        .fetch_optional(&mut **tx)
        .await
        .map_err(db_err)?,
    };
    found.ok_or_else(|| Error::field("workspace_id", "invalid"))
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
#[schema(as = StorageUsage)]
pub struct Usage {
    /// Bytes of every version the caller uploaded (trash included).
    pub used: i64,
    /// `None`: unlimited.
    pub quota: Option<i64>,
    /// Bytes in the caller's trash (freed when it is emptied).
    pub in_trash: i64,
}

pub async fn usage(tx: &mut Tx, default_quota: Option<u64>) -> Result<Usage, Error> {
    let (used, in_trash, own): (i64, i64, Option<i64>) = sqlx::query_as(
        "SELECT coalesce((SELECT sum(v.size) FROM file_versions v WHERE v.created_by = app_user()), 0)::bigint,
                coalesce((SELECT sum(v.size) FROM file_versions v JOIN files f ON f.id = v.file_id
                          WHERE v.created_by = app_user() AND f.deleted_at IS NOT NULL), 0)::bigint,
                (SELECT storage_quota_bytes FROM users WHERE id = app_user())",
    )
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(Usage {
        used,
        quota: own.or(default_quota.map(|q| q as i64)),
        in_trash,
    })
}

// ── Listing ─────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Default, Deserialize, utoipa::IntoParams)]
pub struct Query {
    /// Defaults to the personal workspace.
    pub workspace_id: Option<Uuid>,
    /// A folder; the workspace root when absent.
    pub folder_id: Option<Uuid>,
    /// Name search across the workspace (ignores the folder): every word, in any order.
    pub q: Option<String>,
    /// With `q`: in every workspace the caller can read.
    #[serde(default)]
    pub everywhere: bool,
    pub tag: Option<String>,
    /// Only the caller's favorites, across the workspace.
    #[serde(default)]
    pub favorites: bool,
    /// The files changed last, across the workspace, the latest first.
    #[serde(default)]
    pub recent: bool,
    /// The trash instead of live files.
    #[serde(default)]
    pub trash: bool,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
#[schema(as = FolderListing)]
pub struct Listing {
    pub workspace_id: Uuid,
    pub folder: Option<Folder>,
    /// From the root down to the folder's parent.
    pub path: Vec<Folder>,
    pub folders: Vec<Folder>,
    pub files: Vec<File>,
}

async fn readable_workspace(tx: &mut Tx, ws: Option<Uuid>) -> Result<Uuid, Error> {
    match ws {
        Some(ws) => sqlx::query_scalar::<_, Uuid>(
            "SELECT id FROM workspaces WHERE id = $1 AND id = ANY (app_workspaces())",
        )
        .bind(ws)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db_err)?
        .ok_or_else(Error::not_found),
        None => writable_workspace(tx, None).await,
    }
}

pub async fn folder(tx: &mut Tx, id: Uuid) -> Result<Folder, Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {FOLDER_COLUMNS} FROM folders d WHERE d.id = $1"
    )))
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?
    .ok_or_else(Error::not_found)
}

/// Ancestors of a folder, root first.
async fn path_of(tx: &mut Tx, id: Uuid) -> Result<Vec<Folder>, Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "WITH RECURSIVE up AS (
             SELECT d.*, 0 AS depth FROM folders d WHERE d.id = (SELECT parent_id FROM folders WHERE id = $1)
             UNION ALL SELECT p.*, up.depth + 1 FROM folders p JOIN up ON p.id = up.parent_id WHERE up.depth < 64)
         SELECT {FOLDER_COLUMNS} FROM up d ORDER BY depth DESC"
    )))
    .bind(id)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

pub async fn list(tx: &mut Tx, q: &Query) -> Result<Listing, Error> {
    let current = match q.folder_id {
        Some(id) => Some(folder(tx, id).await?),
        None => None,
    };
    // A folder says its space itself: a page or a field that shows one knows nothing else of it.
    let asked = q.workspace_id.or(current.as_ref().map(|f| f.workspace_id));
    let ws = readable_workspace(tx, asked).await?;
    if current.as_ref().is_some_and(|f| f.workspace_id != ws) {
        return Err(Error::not_found());
    }
    let path = match &current {
        Some(f) => path_of(tx, f.id).await?,
        None => Vec::new(),
    };
    let search = q.q.as_deref().map(str::trim).filter(|s| !s.is_empty());
    let across = search.is_some() || q.tag.is_some() || q.favorites || q.recent || q.trash;
    let patterns: Option<Vec<String>> = search.map(|s| {
        s.to_lowercase()
            .replace('\\', "\\\\")
            .replace('%', "\\%")
            .replace('_', "\\_")
            .split_whitespace()
            .map(|word| format!("%{word}%"))
            .collect()
    });
    let folders: Vec<Folder> = if q.recent || (across && !q.trash && !q.favorites && search.is_none()) {
        Vec::new()
    } else {
        sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT {FOLDER_COLUMNS} FROM folders d WHERE d.workspace_id = $1
               AND CASE WHEN $3 THEN d.deleted_at IS NOT NULL
                          AND (d.parent_id IS NULL OR NOT EXISTS (SELECT 1 FROM folders p WHERE p.id = d.parent_id AND p.deleted_at IS NOT NULL))
                        ELSE d.deleted_at IS NULL AND ($4 OR d.parent_id IS NOT DISTINCT FROM $2) END
               AND ($5::text[] IS NULL OR lower(d.name) LIKE ALL ($5))
               AND (NOT $6 OR EXISTS (SELECT 1 FROM folder_favorites df WHERE df.folder_id = d.id AND df.user_id = app_user()))
             ORDER BY lower(d.name) LIMIT 1000"
        )))
        .bind(ws)
        .bind(q.folder_id)
        .bind(q.trash)
        .bind(across)
        .bind(&patterns)
        .bind(q.favorites)
        .fetch_all(&mut **tx)
        .await
        .map_err(db_err)?
    };
    let files: Vec<File> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {FILE_COLUMNS} FROM files f WHERE (f.workspace_id = $1 OR ($8 AND f.workspace_id = ANY (app_workspaces())))
           AND CASE WHEN $3 THEN f.deleted_at IS NOT NULL
                      AND (f.folder_id IS NULL OR NOT EXISTS (SELECT 1 FROM folders p WHERE p.id = f.folder_id AND p.deleted_at IS NOT NULL))
                    ELSE f.deleted_at IS NULL END
           AND ($4 OR $3 OR f.folder_id IS NOT DISTINCT FROM $2)
           AND ($5::text[] IS NULL OR lower(f.name) LIKE ALL ($5))
           AND ($6::text IS NULL OR $6 = ANY (f.tags))
           AND (NOT $7 OR EXISTS (SELECT 1 FROM file_favorites ff WHERE ff.file_id = f.id AND ff.user_id = app_user()))
         ORDER BY {} LIMIT {}",
        if q.trash {
            "f.deleted_at DESC"
        } else if q.recent {
            "f.updated_at DESC"
        } else {
            "lower(f.name)"
        },
        if q.recent { 100 } else { 2000 }
    )))
    .bind(ws)
    .bind(q.folder_id)
    .bind(q.trash)
    .bind(across)
    .bind(patterns)
    .bind(q.tag.as_deref())
    .bind(q.favorites)
    .bind(q.everywhere && search.is_some())
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(Listing {
        workspace_id: ws,
        folder: current,
        path,
        folders,
        files,
    })
}

pub async fn get(tx: &mut Tx, id: Uuid) -> Result<File, Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {FILE_COLUMNS} FROM files f WHERE f.id = $1"
    )))
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?
    .ok_or_else(Error::not_found)
}

pub async fn versions(tx: &mut Tx, id: Uuid) -> Result<Vec<Version>, Error> {
    get(tx, id).await?;
    sqlx::query_as(
        "SELECT id, version, size, sha256, mime, created_by, created_at FROM file_versions
         WHERE file_id = $1 ORDER BY version DESC",
    )
    .bind(id)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

// ── Folders ─────────────────────────────────────────────────────────────────

/// Every live folder of a workspace, flat (pickers build paths from `parent_id`).
pub async fn all_folders(tx: &mut Tx, ws: Option<Uuid>) -> Result<Vec<Folder>, Error> {
    let ws = readable_workspace(tx, ws).await?;
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {FOLDER_COLUMNS} FROM folders d WHERE d.workspace_id = $1 AND d.deleted_at IS NULL
         ORDER BY lower(d.name) LIMIT 5000"
    )))
    .bind(ws)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

fn unique_violation(e: &sqlx::Error) -> bool {
    matches!(e, sqlx::Error::Database(d) if d.code().as_deref() == Some("23505"))
}

pub async fn create_folder(
    tx: &mut Tx,
    ws: Option<Uuid>,
    parent: Option<Uuid>,
    name: &str,
) -> Result<Folder, Error> {
    let name = names::clean(name).ok_or_else(|| Error::field("name", "invalid"))?;
    let ws = match parent {
        Some(p) => {
            let p = folder(tx, p).await?;
            if p.deleted_at.is_some() {
                return Err(Error::field("parent_id", "invalid"));
            }
            writable_workspace(tx, Some(p.workspace_id)).await?
        }
        None => writable_workspace(tx, ws).await?,
    };
    let id = Uuid::now_v7();
    sqlx::query("SAVEPOINT folder_insert")
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    let r = sqlx::query(
        "INSERT INTO folders (id, tenant_id, workspace_id, parent_id, name, created_by)
         VALUES ($1, app_tenant(), $2, $3, $4, app_user())",
    )
    .bind(id)
    .bind(ws)
    .bind(parent)
    .bind(&name)
    .execute(&mut **tx)
    .await;
    match r {
        Ok(_) => {}
        Err(e) if unique_violation(&e) => {
            sqlx::query("ROLLBACK TO SAVEPOINT folder_insert")
                .execute(&mut **tx)
                .await
                .map_err(db_err)?;
            return Err(Error::field("name", "taken"));
        }
        Err(e) => return Err(db_err(e)),
    }
    folder(tx, id).await
}

/// Renames and/or moves a folder (never into itself or one of its subfolders).
pub async fn update_folder(
    tx: &mut Tx,
    id: Uuid,
    name: Option<&str>,
    parent: Option<Option<Uuid>>,
) -> Result<Folder, Error> {
    let f = folder(tx, id).await?;
    writable_workspace(tx, Some(f.workspace_id))
        .await
        .map_err(|_| Error::forbidden())?;
    let name = match name {
        Some(n) => names::clean(n).ok_or_else(|| Error::field("name", "invalid"))?,
        None => f.name.clone(),
    };
    let parent = parent.unwrap_or(f.parent_id);
    if let Some(p) = parent {
        let target = folder(tx, p).await?;
        if target.workspace_id != f.workspace_id || target.deleted_at.is_some() {
            return Err(Error::field("parent_id", "invalid"));
        }
        let mut chain = path_of(tx, p).await?;
        chain.push(target);
        if chain.iter().any(|c| c.id == id) {
            return Err(Error::field("parent_id", "cycle"));
        }
    }
    sqlx::query("SAVEPOINT folder_update")
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    let r = sqlx::query("UPDATE folders SET name = $2, parent_id = $3, updated_at = now() WHERE id = $1")
        .bind(id)
        .bind(&name)
        .bind(parent)
        .execute(&mut **tx)
        .await;
    match r {
        Ok(_) => {}
        Err(e) if unique_violation(&e) => {
            sqlx::query("ROLLBACK TO SAVEPOINT folder_update")
                .execute(&mut **tx)
                .await
                .map_err(db_err)?;
            return Err(Error::field("name", "taken"));
        }
        Err(e) => return Err(db_err(e)),
    }
    folder(tx, id).await
}

/// Moves a folder and everything inside it to the trash (one timestamp, so it is restored whole).
pub async fn trash_folder(tx: &mut Tx, id: Uuid) -> Result<(), Error> {
    let f = folder(tx, id).await?;
    if f.deleted_at.is_some() {
        return Ok(());
    }
    writable_workspace(tx, Some(f.workspace_id))
        .await
        .map_err(|_| Error::forbidden())?;
    sqlx::query(
        "WITH RECURSIVE tree AS (SELECT id FROM folders WHERE id = $1
                                 UNION ALL SELECT c.id FROM folders c JOIN tree t ON c.parent_id = t.id WHERE c.deleted_at IS NULL),
              f AS (UPDATE files SET deleted_at = now(), deleted_by = app_user()
                    WHERE folder_id IN (SELECT id FROM tree) AND deleted_at IS NULL)
         UPDATE folders SET deleted_at = now(), role = NULL WHERE id IN (SELECT id FROM tree)",
    )
    .bind(id)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(())
}

/// Restores a trashed folder with what was trashed with it. A name taken meanwhile gets a number.
pub async fn restore_folder(tx: &mut Tx, id: Uuid) -> Result<Folder, Error> {
    let f = folder(tx, id).await?;
    let Some(at) = f.deleted_at else { return Ok(f) };
    writable_workspace(tx, Some(f.workspace_id))
        .await
        .map_err(|_| Error::forbidden())?;
    let parent_ok = match f.parent_id {
        Some(p) => folder(tx, p).await?.deleted_at.is_none(),
        None => true,
    };
    let parent = if parent_ok { f.parent_id } else { None };
    let name = free_folder_name(tx, f.workspace_id, parent, &f.name).await?;
    sqlx::query("UPDATE folders SET name = $2, parent_id = $3 WHERE id = $1")
        .bind(id)
        .bind(&name)
        .bind(parent)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    sqlx::query(
        "WITH RECURSIVE tree AS (SELECT id FROM folders WHERE id = $1
                                 UNION ALL SELECT c.id FROM folders c JOIN tree t ON c.parent_id = t.id WHERE c.deleted_at = $2),
              f AS (UPDATE files SET deleted_at = NULL, deleted_by = NULL
                    WHERE folder_id IN (SELECT id FROM tree) AND deleted_at = $2)
         UPDATE folders SET deleted_at = NULL WHERE id IN (SELECT id FROM tree)",
    )
    .bind(id)
    .bind(at)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    folder(tx, id).await
}

async fn free_folder_name(tx: &mut Tx, ws: Uuid, parent: Option<Uuid>, name: &str) -> Result<String, Error> {
    for n in 1..=100u32 {
        let candidate = if n == 1 {
            name.to_owned()
        } else {
            names::numbered(name, n)
        };
        let taken: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM folders WHERE workspace_id = $1 AND parent_id IS NOT DISTINCT FROM $2
                              AND lower(name) = lower($3) AND deleted_at IS NULL)",
        )
        .bind(ws)
        .bind(parent)
        .bind(&candidate)
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)?;
        if !taken {
            return Ok(candidate);
        }
    }
    Err(Error::field("name", "taken"))
}

async fn free_file_name(
    tx: &mut Tx,
    ws: Uuid,
    folder: Option<Uuid>,
    name: &str,
    except: Option<Uuid>,
) -> Result<String, Error> {
    for n in 1..=1000u32 {
        let candidate = if n == 1 {
            name.to_owned()
        } else {
            names::numbered(name, n)
        };
        let taken: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM files WHERE workspace_id = $1 AND folder_id IS NOT DISTINCT FROM $2
                              AND lower(name) = lower($3) AND deleted_at IS NULL AND id IS DISTINCT FROM $4)",
        )
        .bind(ws)
        .bind(folder)
        .bind(&candidate)
        .bind(except)
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)?;
        if !taken {
            return Ok(candidate);
        }
    }
    Err(Error::field("name", "taken"))
}

// ── Uploads ─────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Default)]
pub struct Upload {
    pub workspace_id: Option<Uuid>,
    pub folder_id: Option<Uuid>,
    pub name: String,
    /// Upload a new version of this file instead of a new file.
    pub replace: Option<Uuid>,
    /// The version the new one was written from: refused when the file has another one by now, so
    /// that nobody erases what someone else just wrote without knowing.
    pub base: Option<i32>,
    /// `{"source": "upload"}` by default.
    pub provenance: Option<Value>,
    /// It is sent with a message: without a folder of its own nor a rule, it goes with the others that were
    /// ([`places`]).
    pub for_message: bool,
    /// It goes where it is said, even without a folder: no sorting rule moves it.
    pub as_it_is: bool,
}

/// The largest text people and the assistant change in place, in bytes; past it, a file is changed
/// on a computer and uploaded again.
pub const MAX_EDIT_BYTES: i64 = 1024 * 1024;

/// Limits applied to an upload.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub default_quota: Option<u64>,
    /// A scanner is configured in the environment (`BRAGNAN_CLAMAV_ADDR`); what an administrator
    /// chose in the interface comes first ([`scan::address`]). With one, new versions wait for it
    /// (`pending`); else they are `skipped`.
    pub scanning: bool,
}

/// The file has another version than the one a change was written from.
fn changed_since(file: &File, base: Option<i32>) -> Result<(), Error> {
    if base.is_none_or(|b| b == file.current_version) {
        return Ok(());
    }
    let mut e = Error::new(ErrorKind::Conflict, "This file has changed since it was opened.");
    e.fields.push(bragnan_core::error::FieldError {
        field: "base".into(),
        code: "changed".into(),
    });
    Err(e)
}

/// Whole megabytes, as limits are shown.
fn mb(bytes: i64) -> u32 {
    u32::try_from(bytes / (1024 * 1024)).unwrap_or(0)
}

/// Refuses `bytes` more than the caller's quota has room for.
async fn room_for(tx: &mut Tx, default_quota: Option<u64>, bytes: i64) -> Result<(), Error> {
    let u = usage(tx, default_quota).await?;
    if let Some(q) = u.quota
        && u.used + bytes > q
    {
        let mut e = Error::new(ErrorKind::PayloadTooLarge, "Your storage is full.");
        e.fields.push(bragnan_core::error::FieldError {
            field: "file".into(),
            code: "quota".into(),
        });
        return Err(e.blocked(Blocked::new(Kind::StorageQuota).at(mb(u.used), mb(q))));
    }
    Ok(())
}

/// Stores a staged upload and records it. The staged file is left for the caller to discard.
pub async fn store_upload(
    db: &Db,
    stores: &Stores,
    scope: Scope,
    up: &Upload,
    staged: &Staged,
    limits: Limits,
) -> Result<File, Error> {
    let name = names::clean(&up.name).ok_or_else(|| Error::field("name", "invalid"))?;
    let mime = sniff::sniff(&staged.head, &name);

    // Checks first (cheap, and before any bytes move).
    let mut tx = db.scoped(scope).await?;
    room_for(&mut tx, limits.default_quota, staged.size as i64).await?;
    let target = match up.replace {
        Some(id) => {
            let f = get(&mut tx, id).await?;
            if !f.can_edit || f.deleted_at.is_some() {
                return Err(Error::forbidden());
            }
            changed_since(&f, up.base)?;
            Some(f)
        }
        None => None,
    };
    let ws = match (&target, up.folder_id) {
        (Some(f), _) => f.workspace_id,
        (None, Some(fid)) => {
            let d = folder(&mut tx, fid).await?;
            if d.deleted_at.is_some() {
                return Err(Error::field("folder_id", "invalid"));
            }
            writable_workspace(&mut tx, Some(d.workspace_id)).await?
        }
        (None, None) => writable_workspace(&mut tx, up.workspace_id).await?,
    };
    tx.commit().await.map_err(db_err)?;

    let (backend, store) = stores.active(db.system(), scope.tenant_id).await?;
    let key = format!("{}/{}/{}", scope.tenant_id, ws, Uuid::now_v7());
    store.put(&key, staged).await.map_err(backends::store_err)?;

    let recorded = record(
        db,
        scope,
        up,
        target.as_ref(),
        ws,
        &name,
        mime,
        staged,
        backend,
        &key,
        limits,
    )
    .await;
    if recorded.is_err() {
        // Nothing points at the object: remove it now (or leave it to the orphan sweep).
        if store.delete(&key).await.is_err() {
            let _ = sqlx::query("INSERT INTO storage_orphans (backend_id, object_key) VALUES ($1, $2)")
                .bind(backend)
                .bind(&key)
                .execute(db.system())
                .await;
        }
    }
    recorded
}

#[allow(clippy::too_many_arguments)]
async fn record(
    db: &Db,
    scope: Scope,
    up: &Upload,
    target: Option<&File>,
    ws: Uuid,
    name: &str,
    mime: &str,
    staged: &Staged,
    backend: Uuid,
    key: &str,
    limits: Limits,
) -> Result<File, Error> {
    let mut tx = db.scoped(scope).await?;
    let scan = if scan::enabled(&mut tx, limits.scanning).await? {
        ScanStatus::Pending
    } else {
        ScanStatus::Skipped
    };
    let id = match target {
        Some(f) => {
            // Two people saving at once wait for each other here, and the second one is told.
            sqlx::query("SELECT 1 FROM files WHERE id = $1 FOR UPDATE")
                .bind(f.id)
                .execute(&mut *tx)
                .await
                .map_err(db_err)?;
            changed_since(&get(&mut tx, f.id).await?, up.base)?;
            let next: i32 = sqlx::query_scalar(
                "SELECT coalesce(max(version), 0) + 1 FROM file_versions WHERE file_id = $1",
            )
            .bind(f.id)
            .fetch_one(&mut *tx)
            .await
            .map_err(db_err)?;
            insert_version(&mut tx, f.id, next, backend, key, staged, mime).await?;
            sqlx::query(
                "UPDATE files SET mime = $2, size = $3, sha256 = $4, current_version = $5, scan_status = $6,
                        scan_detail = NULL, updated_at = now() WHERE id = $1",
            )
            .bind(f.id)
            .bind(mime)
            .bind(staged.size as i64)
            .bind(&staged.sha256)
            .bind(next)
            .bind(scan)
            .execute(&mut *tx)
            .await
            .map_err(db_err)?;
            f.id
        }
        None => {
            let name = free_file_name(&mut tx, ws, up.folder_id, name, None).await?;
            let id = Uuid::now_v7();
            sqlx::query(
                "INSERT INTO files (id, tenant_id, workspace_id, folder_id, name, mime, size, sha256, provenance,
                                    scan_status, created_by)
                 VALUES ($1, app_tenant(), $2, $3, $4, $5, $6, $7, $8, $9, app_user())",
            )
            .bind(id)
            .bind(ws)
            .bind(up.folder_id)
            .bind(&name)
            .bind(mime)
            .bind(staged.size as i64)
            .bind(&staged.sha256)
            .bind(up.provenance.clone().unwrap_or_else(|| json!({ "source": "upload" })))
            .bind(scan)
            .execute(&mut *tx)
            .await
            .map_err(db_err)?;
            insert_version(&mut tx, id, 1, backend, key, staged, mime).await?;
            if up.folder_id.is_none() && !up.as_it_is {
                // Opt-in sorting rules of the workspace (S-005): a suggestion, or a move to undo.
                organize::on_new_file(&mut tx, id).await?;
                if up.for_message {
                    places::put(&mut tx, id, places::Place::Sent).await?;
                }
            }
            id
        }
    };
    let f = get(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(f)
}

async fn insert_version(
    tx: &mut Tx,
    file: Uuid,
    version: i32,
    backend: Uuid,
    key: &str,
    staged: &Staged,
    mime: &str,
) -> Result<(), Error> {
    sqlx::query(
        "INSERT INTO file_versions (id, tenant_id, file_id, version, backend_id, object_key, size, sha256, mime, created_by)
         VALUES ($1, app_tenant(), $2, $3, $4, $5, $6, $7, $8, app_user())",
    )
    .bind(Uuid::now_v7())
    .bind(file)
    .bind(version)
    .bind(backend)
    .bind(key)
    .bind(staged.size as i64)
    .bind(&staged.sha256)
    .bind(mime)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    if mime == notes::MARKDOWN && staged.size as i64 <= MAX_EDIT_BYTES {
        let text = notes::text_at(&staged.path).await?;
        notes::keep(tx, file, version, &text).await?;
    }
    Ok(())
}

// ── Changes ─────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Default, Deserialize, utoipa::ToSchema)]
#[schema(as = FilePatch)]
pub struct Patch {
    pub name: Option<String>,
    /// Move to this folder (`null`: the workspace root).
    #[serde(default, deserialize_with = "serde_with_option::deserialize")]
    #[schema(value_type = Option<Uuid>)]
    pub folder_id: Option<Option<Uuid>>,
    pub tags: Option<Vec<String>>,
}

/// `Option<Option<T>>` from JSON: absent → `None`, `null` → `Some(None)`.
mod serde_with_option {
    use serde::{Deserialize, Deserializer};
    pub fn deserialize<'de, D, T>(d: D) -> Result<Option<Option<T>>, D::Error>
    where
        D: Deserializer<'de>,
        T: Deserialize<'de>,
    {
        Option::<T>::deserialize(d).map(Some)
    }
}

fn clean_tags(tags: &[String]) -> Result<Vec<String>, Error> {
    let mut out: Vec<String> = Vec::new();
    for t in tags {
        let t = t.trim().to_lowercase();
        if t.is_empty() {
            continue;
        }
        if t.chars().count() > 40 || t.chars().any(char::is_control) {
            return Err(Error::field("tags", "invalid"));
        }
        if !out.contains(&t) {
            out.push(t);
        }
    }
    if out.len() > 20 {
        return Err(Error::field("tags", "too_many"));
    }
    Ok(out)
}

pub async fn update(tx: &mut Tx, id: Uuid, p: &Patch) -> Result<File, Error> {
    let f = get(tx, id).await?;
    if !f.can_edit {
        return Err(Error::forbidden());
    }
    if f.deleted_at.is_some() {
        return Err(Error::new(
            ErrorKind::Conflict,
            "Restore the file from the trash first.",
        ));
    }
    let folder_id = match p.folder_id {
        Some(Some(fid)) => {
            let d = folder(tx, fid).await?;
            if d.workspace_id != f.workspace_id || d.deleted_at.is_some() {
                return Err(Error::field("folder_id", "invalid"));
            }
            Some(fid)
        }
        Some(None) => None,
        None => f.folder_id,
    };
    let name = match &p.name {
        Some(n) => names::clean(n).ok_or_else(|| Error::field("name", "invalid"))?,
        None => f.name.clone(),
    };
    if (name.to_lowercase() != f.name.to_lowercase() || folder_id != f.folder_id)
        && free_file_name(tx, f.workspace_id, folder_id, &name, Some(id)).await? != name
    {
        return Err(Error::field("name", "taken"));
    }
    let tags = match &p.tags {
        Some(t) => clean_tags(t)?,
        None => f.tags.clone(),
    };
    sqlx::query("UPDATE files SET name = $2, folder_id = $3, tags = $4, updated_at = now() WHERE id = $1")
        .bind(id)
        .bind(&name)
        .bind(folder_id)
        .bind(&tags)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    get(tx, id).await
}

pub async fn set_favorite(tx: &mut Tx, id: Uuid, favorite: bool) -> Result<File, Error> {
    get(tx, id).await?;
    if favorite {
        sqlx::query(
            "INSERT INTO file_favorites (user_id, file_id, tenant_id) VALUES (app_user(), $1, app_tenant())
             ON CONFLICT DO NOTHING",
        )
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    } else {
        sqlx::query("DELETE FROM file_favorites WHERE user_id = app_user() AND file_id = $1")
            .bind(id)
            .execute(&mut **tx)
            .await
            .map_err(db_err)?;
    }
    get(tx, id).await
}

pub async fn set_folder_favorite(tx: &mut Tx, id: Uuid, favorite: bool) -> Result<Folder, Error> {
    folder(tx, id).await?;
    let sql = if favorite {
        "INSERT INTO folder_favorites (user_id, folder_id, tenant_id) VALUES (app_user(), $1, app_tenant())
         ON CONFLICT DO NOTHING"
    } else {
        "DELETE FROM folder_favorites WHERE user_id = app_user() AND folder_id = $1"
    };
    sqlx::query(sql)
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    folder(tx, id).await
}

pub async fn trash(tx: &mut Tx, id: Uuid) -> Result<File, Error> {
    let f = get(tx, id).await?;
    if !f.can_edit {
        return Err(Error::forbidden());
    }
    sqlx::query(
        "UPDATE files SET deleted_at = now(), deleted_by = app_user() WHERE id = $1 AND deleted_at IS NULL",
    )
    .bind(id)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    get(tx, id).await
}

/// Moves files to the trash at once, with the folders that this leaves empty.
pub async fn trash_many(tx: &mut Tx, ids: &[Uuid]) -> Result<u64, Error> {
    let left: Vec<Option<Uuid>> = sqlx::query_scalar(
        "UPDATE files SET deleted_at = now(), deleted_by = app_user() WHERE id = ANY ($1) AND deleted_at IS NULL
         RETURNING folder_id",
    )
    .bind(ids)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    let n = left.len() as u64;
    let mut folders: Vec<Uuid> = left.into_iter().flatten().collect();
    // From the deepest up: a folder empties when those it held did.
    while !folders.is_empty() {
        folders.sort_unstable();
        folders.dedup();
        let above: Vec<Option<Uuid>> = sqlx::query_scalar(
            "UPDATE folders d SET deleted_at = now(), role = NULL WHERE d.id = ANY ($1) AND d.deleted_at IS NULL
               AND NOT EXISTS (SELECT 1 FROM files f WHERE f.folder_id = d.id AND f.deleted_at IS NULL)
               AND NOT EXISTS (SELECT 1 FROM folders c WHERE c.parent_id = d.id AND c.deleted_at IS NULL)
             RETURNING d.parent_id",
        )
        .bind(&folders)
        .fetch_all(&mut **tx)
        .await
        .map_err(db_err)?;
        folders = above.into_iter().flatten().collect();
    }
    Ok(n)
}

/// Restores a file from the trash, to its folder when that still exists (else the root).
pub async fn restore(tx: &mut Tx, id: Uuid) -> Result<File, Error> {
    let f = get(tx, id).await?;
    if !f.can_edit {
        return Err(Error::forbidden());
    }
    if f.deleted_at.is_none() {
        return Ok(f);
    }
    let folder_id = match f.folder_id {
        Some(d) if folder(tx, d).await?.deleted_at.is_none() => Some(d),
        _ => None,
    };
    let name = free_file_name(tx, f.workspace_id, folder_id, &f.name, Some(id)).await?;
    sqlx::query("UPDATE files SET deleted_at = NULL, deleted_by = NULL, folder_id = $2, name = $3, updated_at = now() WHERE id = $1")
        .bind(id)
        .bind(folder_id)
        .bind(&name)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    get(tx, id).await
}

/// Deletes a trashed file for good: its versions' bytes are queued for removal.
pub async fn delete_forever(tx: &mut Tx, id: Uuid) -> Result<(), Error> {
    let f = get(tx, id).await?;
    if !f.can_edit {
        return Err(Error::forbidden());
    }
    if f.deleted_at.is_none() {
        return Err(Error::new(
            ErrorKind::Conflict,
            "Move the file to the trash first.",
        ));
    }
    sqlx::query("DELETE FROM files WHERE id = $1")
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    Ok(())
}

/// Empties the trash of a workspace (what the caller may delete). Returns the number of files.
pub async fn empty_trash(tx: &mut Tx, ws: Option<Uuid>) -> Result<u64, Error> {
    let ws = writable_workspace(tx, ws).await?;
    let n = sqlx::query("DELETE FROM files WHERE workspace_id = $1 AND deleted_at IS NOT NULL")
        .bind(ws)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?
        .rows_affected();
    sqlx::query("DELETE FROM folders WHERE workspace_id = $1 AND deleted_at IS NOT NULL")
        .bind(ws)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    Ok(n)
}

/// Makes an earlier version current again (no bytes are copied).
pub async fn restore_version(tx: &mut Tx, id: Uuid, version: i32) -> Result<File, Error> {
    let f = get(tx, id).await?;
    if !f.can_edit || f.deleted_at.is_some() {
        return Err(Error::forbidden());
    }
    let v: Option<(i64, String, String)> =
        sqlx::query_as("SELECT size, sha256, mime FROM file_versions WHERE file_id = $1 AND version = $2")
            .bind(id)
            .bind(version)
            .fetch_optional(&mut **tx)
            .await
            .map_err(db_err)?;
    let (size, sha, mime) = v.ok_or_else(Error::not_found)?;
    sqlx::query(
        "UPDATE files SET current_version = $2, size = $3, sha256 = $4, mime = $5, updated_at = now() WHERE id = $1",
    )
    .bind(id)
    .bind(version)
    .bind(size)
    .bind(sha)
    .bind(mime)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    get(tx, id).await
}

/// Deletes an old version (never the current one).
pub async fn delete_version(tx: &mut Tx, id: Uuid, version: i32) -> Result<(), Error> {
    let f = get(tx, id).await?;
    if !f.can_edit {
        return Err(Error::forbidden());
    }
    if version == f.current_version {
        return Err(Error::new(
            ErrorKind::Conflict,
            "The current version cannot be deleted.",
        ));
    }
    let n = sqlx::query("DELETE FROM file_versions WHERE file_id = $1 AND version = $2")
        .bind(id)
        .bind(version)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?
        .rows_affected();
    if n == 0 {
        return Err(Error::not_found());
    }
    Ok(())
}

// ── Reading bytes ───────────────────────────────────────────────────────────

/// What to send for a download.
#[derive(Debug, Clone)]
pub struct Download {
    pub file_id: Uuid,
    pub name: String,
    pub mime: String,
    pub size: i64,
    pub sha256: String,
    pub backend: Uuid,
    pub key: String,
}

fn refuse_quarantined(status: ScanStatus) -> Result<(), Error> {
    if status == ScanStatus::Infected {
        return Err(Error::new(
            ErrorKind::Forbidden,
            "This file was quarantined: a malware scan flagged it.",
        ));
    }
    Ok(())
}

/// A version the caller may read (the current one by default).
pub async fn download(tx: &mut Tx, id: Uuid, version: Option<i32>) -> Result<Download, Error> {
    let f = get(tx, id).await?;
    refuse_quarantined(f.scan_status)?;
    let v = version.unwrap_or(f.current_version);
    let row: Option<(Uuid, String, i64, String, String)> = sqlx::query_as(
        "SELECT backend_id, object_key, size, sha256, mime FROM file_versions WHERE file_id = $1 AND version = $2",
    )
    .bind(id)
    .bind(v)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?;
    let (backend, key, size, sha256, mime) = row.ok_or_else(Error::not_found)?;
    Ok(Download {
        file_id: id,
        name: f.name,
        mime,
        size,
        sha256,
        backend,
        key,
    })
}

/// The version that a file had at `then`: what a person agreed to is what they saw.
pub async fn version_at(tx: &mut Tx, id: Uuid, then: OffsetDateTime) -> Result<i32, Error> {
    sqlx::query_scalar("SELECT max(version) FROM file_versions WHERE file_id = $1 AND created_at <= $2")
        .bind(id)
        .bind(then)
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)
        .and_then(|v: Option<i32>| v.ok_or_else(Error::not_found))
}

/// A version of a file (the current one by default) through the system path: share links, signed
/// URLs and jobs, after their own checks. Trashed and quarantined files are refused.
pub async fn download_system<'e, E>(exec: E, id: Uuid, version: Option<i32>) -> Result<Download, Error>
where
    E: sqlx::Executor<'e, Database = sqlx::Postgres>,
{
    type Row = (
        String,
        ScanStatus,
        Option<OffsetDateTime>,
        Uuid,
        String,
        i64,
        String,
        String,
    );
    let row: Option<Row> = sqlx::query_as(
        "SELECT f.name, f.scan_status, f.deleted_at, v.backend_id, v.object_key, v.size, v.sha256, v.mime
         FROM files f JOIN file_versions v ON v.file_id = f.id AND v.version = coalesce($2, f.current_version)
         WHERE f.id = $1",
    )
    .bind(id)
    .bind(version)
    .fetch_optional(exec)
    .await
    .map_err(db_err)?;
    let (name, status, deleted, backend, key, size, sha256, mime) = row.ok_or_else(Error::not_found)?;
    if deleted.is_some() {
        return Err(Error::not_found());
    }
    refuse_quarantined(status)?;
    Ok(Download {
        file_id: id,
        name,
        mime,
        size,
        sha256,
        backend,
        key,
    })
}

pub async fn open(
    stores: &Stores,
    pool: &PgPool,
    d: &Download,
) -> Result<bragnan_storage::ByteStream, Error> {
    let store: SharedStore = stores.open(pool, d.backend).await?;
    store.get(&d.key).await.map_err(backends::store_err)
}

/// The bytes `from..=to` of a file, both inside it.
pub async fn open_range(
    stores: &Stores,
    pool: &PgPool,
    d: &Download,
    from: u64,
    to: u64,
) -> Result<bragnan_storage::ByteStream, Error> {
    let store: SharedStore = stores.open(pool, d.backend).await?;
    store
        .get_range(&d.key, from, to)
        .await
        .map_err(backends::store_err)
}

// ── Jobs ────────────────────────────────────────────────────────────────────

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Purged {
    pub files: u64,
    pub folders: u64,
    pub objects: u64,
    pub failed: u64,
}

/// Empties trash older than `trash_days`, then deletes queued objects from their stores.
pub async fn purge(
    pool: &PgPool,
    stores: &Stores,
    now: OffsetDateTime,
    trash_days: u32,
) -> Result<Purged, Error> {
    let cutoff = now - time::Duration::days(i64::from(trash_days));
    let mut out = Purged {
        files: sqlx::query("DELETE FROM files WHERE deleted_at < $1")
            .bind(cutoff)
            .execute(pool)
            .await
            .map_err(db_err)?
            .rows_affected(),
        folders: sqlx::query("DELETE FROM folders WHERE deleted_at < $1")
            .bind(cutoff)
            .execute(pool)
            .await
            .map_err(db_err)?
            .rows_affected(),
        ..Purged::default()
    };
    let due: Vec<(i64, Uuid, String)> = sqlx::query_as(
        "SELECT id, backend_id, object_key FROM storage_orphans WHERE next_attempt_at <= $1 ORDER BY id LIMIT 500",
    )
    .bind(now)
    .fetch_all(pool)
    .await
    .map_err(db_err)?;
    for (id, backend, key) in due {
        // A key may be in use again (a migration copied it back): never delete a live object.
        let live: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM stored_objects WHERE backend_id = $1 AND object_key = $2)",
        )
        .bind(backend)
        .bind(&key)
        .fetch_one(pool)
        .await
        .map_err(db_err)?;
        let result = if live {
            Ok(())
        } else {
            match stores.open(pool, backend).await {
                Ok(store) => store.delete(&key).await.map_err(backends::store_err),
                Err(e) => Err(e),
            }
        };
        match result {
            Ok(()) => {
                sqlx::query("DELETE FROM storage_orphans WHERE id = $1")
                    .bind(id)
                    .execute(pool)
                    .await
                    .map_err(db_err)?;
                out.objects += u64::from(!live);
            }
            Err(e) => {
                tracing::warn!(error = %e.message, "could not delete a stored object; will retry");
                sqlx::query(
                    "UPDATE storage_orphans SET attempts = attempts + 1,
                            next_attempt_at = $2 + least(interval '1 day', interval '5 minutes' * power(2, attempts))
                     WHERE id = $1",
                )
                .bind(id)
                .bind(now)
                .execute(pool)
                .await
                .map_err(db_err)?;
                out.failed += 1;
            }
        }
    }
    Ok(out)
}

/// Scans pending versions with clamd. Infected files are quarantined and their owner notified.
pub async fn scan_pending(pool: &PgPool, stores: &Stores, clamd: &str) -> Result<u64, Error> {
    let pending: Vec<(Uuid, Option<Uuid>, String)> = sqlx::query_as(
        "SELECT id, created_by, name FROM files WHERE scan_status = 'pending' AND deleted_at IS NULL ORDER BY created_at LIMIT 20",
    )
    .fetch_all(pool)
    .await
    .map_err(db_err)?;
    let mut done = 0;
    if pending.is_empty() {
        return Ok(0);
    }
    // Files are copied for the scan: not for a scanner that is not there.
    if !scan::alive(clamd).await {
        tracing::debug!("the malware scanner does not answer; files wait");
        return Ok(0);
    }
    for (id, owner, name) in pending {
        let key = format!("scan:{id}");
        if !tries::may(pool, &key).await? {
            continue;
        }
        let d = match download_system(pool, id, None).await {
            Ok(d) => d,
            Err(_) => continue,
        };
        let staged = match open(stores, pool, &d).await {
            Ok(stream) => bragnan_storage::stage(&stores.staging_dir(), stream, u64::MAX)
                .await
                .map_err(backends::store_err),
            Err(e) => Err(e),
        };
        let staged = match staged {
            Ok(s) => s,
            // This one cannot be read: the others do not wait for it.
            Err(e) => {
                if tries::failed(pool, &key, &e.message, tries::SOON).await? {
                    sqlx::query(
                        "UPDATE files SET scan_status = 'failed', scan_detail = 'unreadable'
                         WHERE id = $1 AND sha256 = $2 AND scan_status = 'pending'",
                    )
                    .bind(id)
                    .bind(&d.sha256)
                    .execute(pool)
                    .await
                    .map_err(db_err)?;
                    tries::forget(pool, &key).await?;
                }
                continue;
            }
        };
        let verdict = scan::clamd(clamd, &staged.path).await;
        staged.discard().await;
        let (status, detail) = match verdict {
            Ok(scan::Verdict::Clean) => (ScanStatus::Clean, None),
            Ok(scan::Verdict::Infected(sig)) => (ScanStatus::Infected, Some(sig)),
            Err(scan::ScanError::Unavailable(why)) => {
                tracing::warn!(error = %why, "malware scanner unavailable; will retry");
                return Ok(done);
            }
            Err(e) => (ScanStatus::Failed, Some(e.to_string())),
        };
        // Only if the file did not get a new version meanwhile.
        let updated = sqlx::query(
            "UPDATE files SET scan_status = $2, scan_detail = $3 WHERE id = $1 AND sha256 = $4 AND scan_status = 'pending'",
        )
        .bind(id)
        .bind(status)
        .bind(&detail)
        .bind(&d.sha256)
        .execute(pool)
        .await
        .map_err(db_err)?
        .rows_affected();
        if updated == 1
            && status == ScanStatus::Infected
            && let Some(owner) = owner
        {
            bragnan_notify::notify_system(
                pool,
                bragnan_notify::New {
                    user_id: owner,
                    kind: "file.quarantined",
                    title: name,
                    body: detail,
                    subject: json!({ "kind": "file", "id": id }),
                    priority: bragnan_notify::Priority::High,
                    group_key: None,
                    dedup_key: Some(format!("file.quarantined:{id}:{}", d.sha256)),
                },
            )
            .await?;
        }
        done += 1;
    }
    Ok(done)
}
