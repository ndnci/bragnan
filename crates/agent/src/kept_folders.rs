//! Folders of a person's drives kept in their memory (ADR-0190).
//!
//! The person picks a folder; what it holds becomes documents of their memory, and stays up to date: every six hours
//! the folder is looked at again, what is new or changed is read, and what left it is forgotten a day later. Each look
//! reads a few documents and leaves the rest for the next one, a few minutes after. A folder that cannot be looked at
//! is tried later and later ([`tries::PATIENT`]), then no more until somebody asks for it.

use std::collections::{HashMap, HashSet, VecDeque};

use bragnan_core::error::{Error, ErrorKind};
use bragnan_core::ids::new_id;
use bragnan_db::{Db, Scope, Tx, db_err, sqlx, tries};
use bragnan_drives::{Entry, Service, google};
use bragnan_memory::extract::{Kind, MAX_INPUT_BYTES};
use bragnan_memory::ingest::{self, Added, NewSource};
use bragnan_memory::{forget, store};
use futures_util::StreamExt;
use serde::Serialize;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::memory::{MEMORY_QUEUE, request_ingest};

pub const FEATURE: &str = "kept_folders";
/// The job of a sweep: every few minutes, and at once when somebody chooses a folder or asks for a look.
pub const FOLDERS_KIND: &str = "memory.folders";
/// Folders of one person.
pub const MAX_FOLDERS: i64 = 20;
/// Documents of one folder, those of the folders inside it included, and what they weigh together.
pub const MAX_FILES: usize = 500;
pub const MAX_BYTES: i64 = 500 * 1024 * 1024;
/// How deep, and in how many folders, documents are looked for.
const DEPTH: usize = 8;
const LISTINGS: usize = 300;
/// Hours between two looks.
pub const EVERY_HOURS: i64 = 6;
/// Documents read in one look; the others wait for the next one.
const PER_LOOK: usize = 25;
const SOON: Duration = Duration::minutes(5);
/// How long what left a folder is kept, in case it comes back: a drive that answers half of the time, a file being moved.
pub const GONE_HOURS: i64 = 24;
/// Folders looked at in one sweep.
const PER_SWEEP: i64 = 10;
/// One look, whatever the folder holds.
const PATIENCE: std::time::Duration = std::time::Duration::from_secs(180);
/// How long a folder is left alone by the other sweeps once one has taken it: more than its patience.
const TAKEN: Duration = Duration::minutes(5);
/// What is remembered of the ones that failed.
const KIND: &str = "memory_folders";

#[derive(Debug, Clone, Serialize, sqlx::FromRow, utoipa::ToSchema)]
#[schema(as = MemoryFolder)]
pub struct Folder {
    pub id: Uuid,
    pub drive_id: Uuid,
    /// The name its owner gave to the drive; empty when it is no longer shared with the person.
    pub drive: String,
    pub folder: String,
    pub name: String,
    pub context_id: Option<Uuid>,
    /// Documents of it that are in the memory.
    pub documents: i64,
    /// Those that are too large, or that the drive does not give.
    pub skipped: i64,
    /// Those that wait to be read.
    pub waiting: i32,
    /// It holds more than is kept.
    pub truncated: bool,
    /// Why the last look failed: `needs_sign_in`, `not_found`, `unreachable`, `forgetting` (“Remember nothing for now” is
    /// on), or `failed`.
    pub error: Option<String>,
    /// It failed too many times: it is looked at again when somebody asks for it.
    pub stopped: bool,
    #[serde(with = "time::serde::rfc3339::option")]
    pub seen_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

const COLUMNS: &str = "f.id, f.drive_id, coalesce(d.label, '') AS drive, f.folder, f.name, f.context_id,
    (SELECT count(*) FROM memory_folder_files x WHERE x.folder_id = f.id AND x.source_id IS NOT NULL) AS documents,
    (SELECT count(*) FROM memory_folder_files x WHERE x.folder_id = f.id AND x.skipped IS NOT NULL) AS skipped,
    f.waiting, f.truncated, f.error, (f.next_at = 'infinity') AS stopped, f.seen_at, f.created_at";

pub async fn list(tx: &mut Tx) -> Result<Vec<Folder>, Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM memory_folders f LEFT JOIN drives d ON d.id = f.drive_id ORDER BY f.created_at, f.id"
    )))
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

pub async fn get(tx: &mut Tx, id: Uuid) -> Result<Folder, Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM memory_folders f LEFT JOIN drives d ON d.id = f.drive_id WHERE f.id = $1"
    )))
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?
    .ok_or_else(Error::not_found)
}

/// A sweep as soon as the worker is free. Asked again within ten seconds, it is the same one.
async fn soon(tx: &mut Tx, scope: Scope, id: Uuid) -> Result<(), Error> {
    let when = OffsetDateTime::now_utc().unix_timestamp() / 10;
    let job = bragnan_queue::NewJob::new(MEMORY_QUEUE, FOLDERS_KIND, serde_json::json!({}))
        .tenant(scope.tenant_id)
        .max_attempts(1)
        .idempotency_key(format!("{FOLDERS_KIND}:{id}:{when}"));
    bragnan_queue::Queue::enqueue_in(tx, job).await?;
    Ok(())
}

pub struct New<'a> {
    pub drive_id: Uuid,
    /// `""`: the whole drive.
    pub folder: &'a str,
    pub context_id: Option<Uuid>,
}

/// Follows a folder. It is opened first: one that cannot be read is not added.
pub async fn add(db: &Db, drives: &Service, scope: Scope, new: New<'_>) -> Result<Folder, Error> {
    drives.list(db, scope, new.drive_id, new.folder).await?;
    let name = match new.folder {
        "" => None,
        folder => Some(drives.item_name(db, scope, new.drive_id, folder).await?),
    };
    let mut tx = db.scoped(scope).await?;
    let drive = bragnan_drives::store::get(&mut tx, new.drive_id).await?;
    let name: String = name.unwrap_or(drive.label).chars().take(300).collect();
    if let Some(context) = new.context_id {
        bragnan_memory::contexts::get(&mut tx, context).await?;
    }
    let there: i64 = sqlx::query_scalar("SELECT count(*) FROM memory_folders")
        .fetch_one(&mut *tx)
        .await
        .map_err(db_err)?;
    if there >= MAX_FOLDERS {
        return Err(Error::field("folder", "folders_full"));
    }
    let id: Option<Uuid> = sqlx::query_scalar(
        "INSERT INTO memory_folders (id, tenant_id, user_id, drive_id, folder, name, context_id)
         VALUES ($1, $2, $3, $4, $5, $6, $7)
         ON CONFLICT (user_id, drive_id, folder) DO NOTHING RETURNING id",
    )
    .bind(new_id())
    .bind(scope.tenant_id)
    .bind(scope.user_id)
    .bind(new.drive_id)
    .bind(new.folder)
    .bind(&name)
    .bind(new.context_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(db_err)?;
    let folder = get(&mut tx, id.ok_or_else(|| Error::field("folder", "folder_kept"))?).await?;
    soon(&mut tx, scope, folder.id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(folder)
}

/// Looks at a folder now, also one that was given up.
pub async fn check(db: &Db, scope: Scope, id: Uuid) -> Result<Folder, Error> {
    let mut tx = db.scoped(scope).await?;
    sqlx::query("UPDATE memory_folders SET next_at = now(), error = NULL WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    let folder = get(&mut tx, id).await?;
    // Before the sweep can start: it leaves out what waits after a failure.
    tries::forget(db.system(), &key(id)).await?;
    soon(&mut tx, scope, id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(folder)
}

/// No longer follows a folder. `forget`: what came from it leaves the memory too.
pub async fn remove(db: &Db, scope: Scope, id: Uuid, forget: bool) -> Result<(), Error> {
    let mut tx = db.scoped(scope).await?;
    get(&mut tx, id).await?;
    if forget {
        let sources: Vec<Uuid> = sqlx::query_scalar(
            "SELECT DISTINCT source_id FROM memory_folder_files f WHERE folder_id = $1 AND ours AND source_id IS NOT NULL
               AND NOT EXISTS (SELECT 1 FROM memory_folder_files o WHERE o.source_id = f.source_id AND o.folder_id <> $1)",
        )
        .bind(id)
        .fetch_all(&mut *tx)
        .await
        .map_err(db_err)?;
        for source in sources {
            forget::forget_source(&mut tx, source).await?;
        }
    }
    sqlx::query("DELETE FROM memory_folders WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    tries::forget(db.system(), &key(id)).await
}

fn key(id: Uuid) -> String {
    format!("{KIND}:{id}")
}

#[derive(sqlx::FromRow)]
struct Due {
    id: Uuid,
    tenant_id: Uuid,
    user_id: Uuid,
    drive_id: Uuid,
    folder: String,
    context_id: Option<Uuid>,
}

/// Looks at the folders whose time has come, those that wait after a failure left out. Returns how many documents were read.
pub async fn sweep(db: &Db, drives: &Service) -> Result<usize, Error> {
    let pool = db.system();
    let due: Vec<Due> = sqlx::query_as(
        "SELECT f.id, f.tenant_id, f.user_id, f.drive_id, f.folder, f.context_id
         FROM memory_folders f JOIN users u ON u.id = f.user_id
         WHERE f.next_at <= now() AND u.disabled_at IS NULL
           AND NOT EXISTS (SELECT 1 FROM tries t WHERE t.key = $2 || ':' || f.id AND t.version = $3
                             AND (t.next_at IS NULL OR t.next_at > now()))
         ORDER BY f.next_at LIMIT $1",
    )
    .bind(PER_SWEEP)
    .bind(KIND)
    .bind(tries::VERSION)
    .fetch_all(pool)
    .await
    .map_err(db_err)?;
    let mut read = 0;
    for f in due {
        // Two sweeps may run side by side: the first one to take a folder looks at it.
        let mine = sqlx::query("UPDATE memory_folders SET next_at = $2 WHERE id = $1 AND next_at <= now()")
            .bind(f.id)
            .bind(OffsetDateTime::now_utc() + TAKEN)
            .execute(pool)
            .await
            .map_err(db_err)?;
        if mine.rows_affected() == 0 {
            continue;
        }
        let went = tokio::time::timeout(PATIENCE, look(db, drives, &f))
            .await
            .unwrap_or_else(|_| Err(Error::new(ErrorKind::Unavailable, "the folder took too long")));
        match went {
            Ok(n) => {
                read += n;
                tries::worked(pool, &key(f.id)).await?;
            }
            Err(e) => failed(db, &f, &e).await?,
        }
    }
    Ok(read)
}

async fn failed(db: &Db, f: &Due, e: &Error) -> Result<(), Error> {
    let pool = db.system();
    let code = match e.kind {
        ErrorKind::NotFound => "not_found",
        ErrorKind::Conflict => "needs_sign_in",
        ErrorKind::Unavailable => "unreachable",
        _ => "failed",
    };
    tracing::info!(folder = %f.id, code, error = %e.message, "a folder kept in the memory was not looked at");
    let last = tries::failed(pool, &key(f.id), code, tries::PATIENT).await?;
    sqlx::query(
        "UPDATE memory_folders SET error = $2, next_at = CASE WHEN $3 THEN 'infinity'::timestamptz ELSE now() END
         WHERE id = $1",
    )
    .bind(f.id)
    .bind(code)
    .bind(last)
    .execute(pool)
    .await
    .map_err(db_err)?;
    if last {
        // Its card says so to its owner, who alone can do something about it.
        tries::forget(pool, &key(f.id)).await?;
    }
    Ok(())
}

/// A document of a folder, as the drive lists it.
struct Found {
    item: String,
    name: String,
    stamp: String,
    bytes: i64,
    /// Not read, and why.
    skipped: Option<&'static str>,
}

/// What tells that a file changed.
fn stamp(e: &Entry) -> String {
    let at = e.modified.map_or(0, OffsetDateTime::unix_timestamp);
    format!("{}:{at}", e.size.unwrap_or(-1))
}

/// Whether the memory reads such a file. Pictures are left out: each would be read by a model, and folders are full of them.
fn readable(e: &Entry) -> bool {
    let mime = e.mime.as_deref().unwrap_or_default();
    let (mime, name) = match google::export_format(mime) {
        Some((mime, ext)) => (mime, format!("{}.{ext}", e.name)),
        None => (mime, e.name.clone()),
    };
    Kind::detect(mime, Some(&name)).is_some()
}

/// Everything a folder holds that can be read, and whether some was left out.
async fn walk(db: &Db, drives: &Service, scope: Scope, f: &Due) -> Result<(Vec<Found>, bool), Error> {
    let mut found = Vec::new();
    let (mut truncated, mut weight, mut listed) = (false, 0i64, 0);
    let mut folders = VecDeque::from([(f.folder.clone(), 0)]);
    let mut seen: HashSet<String> = HashSet::from([f.folder.clone()]);
    while let Some((folder, depth)) = folders.pop_front() {
        if listed == LISTINGS {
            truncated = true;
            break;
        }
        listed += 1;
        let here = drives.list(db, scope, f.drive_id, &folder).await?;
        truncated |= here.truncated;
        for e in here.entries {
            // Hidden files and folders are those of programs.
            if e.name.starts_with('.') || e.id.chars().count() > 1500 {
                continue;
            }
            if e.folder {
                if depth + 1 >= DEPTH {
                    truncated = true;
                } else if seen.insert(e.id.clone()) {
                    folders.push_back((e.id, depth + 1));
                }
                continue;
            }
            if !readable(&e) {
                continue;
            }
            let bytes = e.size.unwrap_or(0).max(0);
            let skipped = if bytes > MAX_INPUT_BYTES as i64 {
                Some("too_large")
            } else if e.size == Some(0) {
                Some("empty")
            } else {
                None
            };
            if skipped.is_none() {
                weight += bytes;
            }
            if found.len() == MAX_FILES || weight > MAX_BYTES {
                return Ok((found, true));
            }
            found.push(Found {
                stamp: stamp(&e),
                item: e.id,
                name: e.name,
                bytes,
                skipped,
            });
        }
    }
    Ok((found, truncated))
}

#[derive(sqlx::FromRow)]
struct Known {
    item: String,
    stamp: String,
    source_id: Option<Uuid>,
    ours: bool,
    skipped: Option<String>,
}

/// Looks at a folder once: reads what is new or changed, notes what is gone.
async fn look(db: &Db, drives: &Service, f: &Due) -> Result<usize, Error> {
    let scope = Scope {
        tenant_id: f.tenant_id,
        user_id: f.user_id,
    };
    let mut tx = db.scoped(scope).await?;
    let nothing = store::private_mode(&mut tx).await?;
    let known: Vec<Known> = sqlx::query_as(
        "SELECT item, stamp, source_id, ours, skipped FROM memory_folder_files WHERE folder_id = $1",
    )
    .bind(f.id)
    .fetch_all(&mut *tx)
    .await
    .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    if nothing {
        // Not a failure: the person wants nothing new in their memory for now.
        return settle(db, f, 0, None, Some("forgetting")).await.map(|()| 0);
    }
    let known: HashMap<String, Known> = known.into_iter().map(|k| (k.item.clone(), k)).collect();
    let (found, truncated) = walk(db, drives, scope, f).await?;
    let here: Vec<&str> = found.iter().map(|x| x.item.as_str()).collect();
    leave(db, scope, f, &here, truncated).await?;

    let fresh: Vec<&Found> = found
        .iter()
        .filter(|x| {
            known.get(&x.item).is_none_or(|k| {
                // Forgotten by the person: it does not come back by itself, even when it changes.
                let forgotten = k.source_id.is_none() && k.skipped.is_none();
                !forgotten && k.stamp != x.stamp
            })
        })
        .collect();
    let mut read = 0;
    for x in fresh.iter().take(PER_LOOK) {
        read += usize::from(take(db, drives, scope, f, x, known.get(&x.item)).await?);
    }
    let waiting = fresh.len().saturating_sub(PER_LOOK);
    settle(db, f, waiting, Some(truncated), None).await?;
    Ok(read)
}

/// Notes how the look went, and when the next one is.
async fn settle(
    db: &Db,
    f: &Due,
    waiting: usize,
    truncated: Option<bool>,
    error: Option<&str>,
) -> Result<(), Error> {
    let wait = if waiting > 0 {
        SOON
    } else {
        Duration::hours(EVERY_HOURS)
    };
    sqlx::query(
        "UPDATE memory_folders SET waiting = $2, truncated = coalesce($3, truncated), error = $4, next_at = $5,
                seen_at = CASE WHEN $3 IS NULL THEN seen_at ELSE now() END
         WHERE id = $1",
    )
    .bind(f.id)
    .bind(i32::try_from(waiting).unwrap_or(i32::MAX))
    .bind(truncated)
    .bind(error)
    .bind(OffsetDateTime::now_utc() + wait)
    .execute(db.system())
    .await
    .map_err(db_err)?;
    Ok(())
}

/// What is no longer in the folder is forgotten after a day. When some of it was left out, nothing says what is gone.
async fn leave(db: &Db, scope: Scope, f: &Due, here: &[&str], truncated: bool) -> Result<(), Error> {
    let mut tx = db.scoped(scope).await?;
    sqlx::query(
        "UPDATE memory_folder_files SET gone_at = CASE WHEN item = ANY($2) OR $3 THEN NULL ELSE coalesce(gone_at, now()) END
         WHERE folder_id = $1",
    )
    .bind(f.id)
    .bind(here)
    .bind(truncated)
    .execute(&mut *tx)
    .await
    .map_err(db_err)?;
    let gone: Vec<(String, Option<Uuid>, bool)> = sqlx::query_as(
        "SELECT item, source_id, ours AND NOT EXISTS (
                    SELECT 1 FROM memory_folder_files o WHERE o.source_id = f.source_id AND (o.folder_id, o.item) <> (f.folder_id, f.item)
                )
         FROM memory_folder_files f WHERE folder_id = $1 AND gone_at < now() - make_interval(hours => $2)",
    )
    .bind(f.id)
    .bind(GONE_HOURS as i32)
    .fetch_all(&mut *tx)
    .await
    .map_err(db_err)?;
    for (item, source, alone) in gone {
        if let Some(source) = source
            && alone
        {
            forget::forget_source(&mut tx, source).await?;
        }
        sqlx::query("DELETE FROM memory_folder_files WHERE folder_id = $1 AND item = $2")
            .bind(f.id)
            .bind(item)
            .execute(&mut *tx)
            .await
            .map_err(db_err)?;
    }
    tx.commit().await.map_err(db_err)?;
    Ok(())
}

/// The bytes of a file; an error code when it is not to be read.
async fn bytes_of(
    db: &Db,
    drives: &Service,
    scope: Scope,
    f: &Due,
    x: &Found,
) -> Result<Result<(Entry, Vec<u8>), &'static str>, Error> {
    let got = match drives.download(db, scope, f.drive_id, &x.item).await {
        Ok(got) => got,
        // Gone since it was listed, or a kind that has no file: the others go on.
        Err(e) if matches!(e.kind, ErrorKind::NotFound | ErrorKind::BadRequest) => {
            return Ok(Err("not_given"));
        }
        Err(e) => return Err(e),
    };
    let mut body = got.body;
    let mut bytes = Vec::new();
    while let Some(part) = body.next().await {
        let part = part
            .map_err(|e| Error::new(ErrorKind::Unavailable, "the drive stopped answering").with_source(e))?;
        if bytes.len() + part.len() > MAX_INPUT_BYTES {
            return Ok(Err("too_large"));
        }
        bytes.extend_from_slice(&part);
    }
    Ok(if bytes.is_empty() {
        Err("empty")
    } else {
        Ok((got.entry, bytes))
    })
}

async fn replaces(tx: &mut Tx, new: Uuid, old: Uuid) -> Result<bool, Error> {
    sqlx::query_scalar("SELECT replaces_id IS NOT DISTINCT FROM $2 FROM sources WHERE id = $1")
        .bind(new)
        .bind(old)
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)
}

/// Reads one document. Whether it became one of the memory.
async fn take(
    db: &Db,
    drives: &Service,
    scope: Scope,
    f: &Due,
    x: &Found,
    before: Option<&Known>,
) -> Result<bool, Error> {
    let got = match x.skipped {
        Some(why) => Err(why),
        None => bytes_of(db, drives, scope, f, x).await?,
    };
    let mut tx = db.scoped(scope).await?;
    let old = before.and_then(|k| k.source_id);
    let (source, ours, skipped) = match got {
        Err(why) => (old, before.is_none_or(|k| k.ours), Some(why)),
        Ok((entry, bytes)) => {
            let added = ingest::add(
                &mut tx,
                scope,
                NewSource {
                    workspace_id: None,
                    context_id: f.context_id,
                    kind: "document".into(),
                    title: Some(entry.name.chars().take(300).collect()),
                    // The same for each version of it, with its name last: its ending says what it is.
                    origin: Some(format!("drive:{}/{}/{}", f.drive_id, x.item, entry.name)),
                    mime: entry.mime.unwrap_or_default(),
                    bytes,
                    shared: false,
                    knowledge: false,
                },
            )
            .await;
            match added {
                Ok(Added::Queued { source }) => {
                    request_ingest(&mut tx, scope, source.id).await?;
                    // Renamed too: nothing else tells that this one takes its place.
                    if let Some(old) = old
                        && before.is_some_and(|k| k.ours)
                        && !replaces(&mut tx, source.id, old).await?
                    {
                        forget::forget_source(&mut tx, old).await?;
                    }
                    (Some(source.id), true, None)
                }
                // Saved again without a change, or the same content as a document that was there before.
                Ok(Added::Unchanged { source }) => {
                    let same = old == Some(source.id);
                    (Some(source.id), same && before.is_some_and(|k| k.ours), None)
                }
                Err(e) if e.kind == ErrorKind::Validation => {
                    (old, before.is_none_or(|k| k.ours), Some("not_read"))
                }
                Err(e) => return Err(e),
            }
        }
    };
    sqlx::query(
        "INSERT INTO memory_folder_files (folder_id, tenant_id, user_id, item, name, stamp, bytes, source_id, ours, skipped)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)
         ON CONFLICT (folder_id, item) DO UPDATE SET name = excluded.name, stamp = excluded.stamp,
            bytes = excluded.bytes, source_id = excluded.source_id, ours = excluded.ours, skipped = excluded.skipped",
    )
    .bind(f.id)
    .bind(scope.tenant_id)
    .bind(scope.user_id)
    .bind(&x.item)
    .bind(&x.name)
    .bind(&x.stamp)
    .bind(x.bytes)
    .bind(source)
    .bind(ours)
    .bind(skipped)
    .execute(&mut *tx)
    .await
    .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    Ok(skipped.is_none() && source != old)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(name: &str, mime: Option<&str>) -> Entry {
        Entry {
            id: name.into(),
            name: name.into(),
            folder: false,
            size: Some(12),
            mime: mime.map(str::to_owned),
            modified: Some(OffsetDateTime::UNIX_EPOCH),
        }
    }

    #[test]
    fn documents_are_read_and_pictures_are_not() {
        assert!(readable(&entry("Contract.pdf", None)));
        assert!(readable(&entry(
            "Budget",
            Some("application/vnd.google-apps.spreadsheet")
        )));
        assert!(!readable(&entry(
            "Sketch",
            Some("application/vnd.google-apps.drawing")
        )));
        assert!(!readable(&entry("Holidays.jpg", Some("image/jpeg"))));
        assert!(!readable(&entry("Film.mp4", Some("video/mp4"))));
    }

    #[test]
    fn a_file_changed_when_its_size_or_its_date_did() {
        let a = entry("a.md", None);
        let mut b = a.clone();
        assert_eq!(stamp(&a), stamp(&b));
        b.size = Some(13);
        assert_ne!(stamp(&a), stamp(&b));
    }
}
