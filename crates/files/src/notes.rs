//! Notes that name each other (ADR-0218): a Markdown file writes the name of another between double brackets, as in
//! `[[Trip to Porto]]`, and each file knows which ones name it.
//!
//! - The names of a version are read once, when it is saved. A version from before is read by the worker.
//! - A name leads to the file of the same space that has it, or had it: renaming a file breaks nothing.
//! - What is between quotes of code is code, not a name.

use std::collections::BTreeSet;

use bragnan_core::error::Error;
use bragnan_db::{Tx, db_err, sqlx, tries};
use serde::Serialize;
use sqlx::{PgConnection, PgPool};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::{MAX_EDIT_BYTES, Stores, backends};

/// The feature of `contracts/features.json`.
pub const FEATURE: &str = "linked_notes";
/// The type whose names are read.
pub const MARKDOWN: &str = "text/markdown";
/// Names kept of one version: a file with more is an index made by a program.
pub const MAX_NAMES: usize = 1_000;
/// Files that name another, shown at once.
const MOST_SHOWN: i64 = 200;
/// Versions read in one turn of the worker.
const AT_ONCE: i64 = 100;

/// A file, as a link to it needs it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, sqlx::FromRow, utoipa::ToSchema)]
#[schema(as = NoteRef)]
pub struct Ref {
    pub id: Uuid,
    pub name: String,
    pub folder_id: Option<Uuid>,
    #[serde(with = "time::serde::rfc3339")]
    pub updated_at: OffsetDateTime,
}

/// A name a file writes, and where it leads: nowhere while no file has it.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
#[schema(as = NoteName)]
pub struct Named {
    /// The name as it is compared: in lower case, without `.md`.
    pub key: String,
    /// As the file writes it.
    pub name: String,
    pub file: Option<Ref>,
}

/// What a file names, and what names it.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
#[schema(as = NoteLinks)]
pub struct Around {
    pub names: Vec<Named>,
    /// The last changed first, 200 at most.
    pub from: Vec<Ref>,
}

/// The names written between double brackets, each once: `[[Name]]`, `[[Name|other words]]`, `[[Name#A heading]]`,
/// `[[Folder/Name]]`.
pub fn names(text: &str) -> Vec<String> {
    let mut found = BTreeSet::new();
    let mut fence: Option<(char, usize)> = None;
    for line in text.lines() {
        let start = line.trim_start();
        let mark = start.chars().next().filter(|c| matches!(c, '`' | '~'));
        let length = mark.map_or(0, |m| start.chars().take_while(|c| *c == m).count());
        match (fence, mark) {
            (Some((open, n)), Some(m)) if m == open && length >= n && start[length..].trim().is_empty() => {
                fence = None;
                continue;
            }
            (Some(_), _) => continue,
            (None, Some(m)) if length >= 3 => {
                fence = Some((m, length));
                continue;
            }
            _ => {}
        }
        for part in outside_code(line) {
            let mut rest = part;
            while let Some(at) = rest.find("[[") {
                rest = &rest[at + 2..];
                let Some(end) = rest.find("]]") else { break };
                // `[[one [[Two]]`: the last opening counts.
                let inner = rest[..end].rsplit("[[").next().unwrap_or_default();
                rest = &rest[end + 2..];
                if let Some(name) = name_of(inner) {
                    found.insert(name.to_owned());
                    if found.len() == MAX_NAMES {
                        return found.into_iter().collect();
                    }
                }
            }
        }
    }
    found.into_iter().collect()
}

/// The name in what is between the brackets.
fn name_of(inner: &str) -> Option<&str> {
    // In a table, the bar is written `\|`.
    let name = inner.split('|').next().unwrap_or_default().trim_end_matches('\\');
    let name = name.split('#').next().unwrap_or_default();
    let name = name.rsplit('/').next().unwrap_or_default().trim();
    (!name.is_empty() && name.chars().count() <= 255).then_some(name)
}

/// The pieces of a line that are not between back quotes.
fn outside_code(line: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut from = 0;
    let bytes = line.as_bytes();
    let run = |at: usize| bytes[at..].iter().take_while(|b| **b == b'`').count();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] != b'`' {
            i += 1;
            continue;
        }
        let n = run(i);
        let mut j = i + n;
        let mut close = None;
        while j < bytes.len() {
            if bytes[j] == b'`' {
                let m = run(j);
                if m == n {
                    close = Some(j);
                    break;
                }
                j += m;
            } else {
                j += 1;
            }
        }
        match close {
            Some(end) => {
                out.push(&line[from..i]);
                i = end + n;
                from = i;
            }
            None => i += n,
        }
    }
    out.push(&line[from..]);
    out
}

/// Keeps the names a version writes.
pub(crate) async fn keep(db: &mut PgConnection, file: Uuid, version: i32, text: &str) -> Result<(), Error> {
    sqlx::query(
        "INSERT INTO note_links (tenant_id, file_id, version, key, name)
         SELECT DISTINCT ON (note_key(n)) f.tenant_id, f.id, $2::integer, note_key(n), n
         FROM files f, unnest($3::text[]) n
         WHERE f.id = $1 AND note_key(n) <> '' ORDER BY note_key(n), n ON CONFLICT DO NOTHING",
    )
    .bind(file)
    .bind(version)
    .bind(names(text))
    .execute(&mut *db)
    .await
    .map_err(db_err)?;
    read(db, file, version).await
}

async fn read(db: &mut PgConnection, file: Uuid, version: i32) -> Result<(), Error> {
    sqlx::query("UPDATE file_versions SET links_read_at = now() WHERE file_id = $1 AND version = $2")
        .bind(file)
        .bind(version)
        .execute(db)
        .await
        .map_err(db_err)?;
    Ok(())
}

/// What a file names, and what names it.
pub async fn around(tx: &mut Tx, id: Uuid) -> Result<Around, Error> {
    let f = crate::get(tx, id).await?;
    type Row = (
        String,
        String,
        Option<Uuid>,
        Option<String>,
        Option<Uuid>,
        Option<OffsetDateTime>,
    );
    let names: Vec<Row> = sqlx::query_as(
        "SELECT l.key, l.name, t.id, t.name, t.folder_id, t.updated_at
         FROM note_links l LEFT JOIN files t ON t.id = note_target($3, $4, l.key)
         WHERE l.file_id = $1 AND l.version = $2 ORDER BY l.key",
    )
    .bind(id)
    .bind(f.current_version)
    .bind(f.workspace_id)
    .bind(f.folder_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    let from = sqlx::query_as(
        "WITH own AS (SELECT note_key(name) AS key FROM files WHERE id = $1
                      UNION SELECT key FROM note_names WHERE file_id = $1)
         SELECT DISTINCT f.id, f.name, f.folder_id, f.updated_at
         FROM own JOIN note_links l USING (key) JOIN files f ON f.id = l.file_id AND f.current_version = l.version
         WHERE f.workspace_id = $2 AND f.deleted_at IS NULL AND f.id <> $1
           AND note_target(f.workspace_id, f.folder_id, l.key) = $1
         ORDER BY f.updated_at DESC, f.id LIMIT $3",
    )
    .bind(id)
    .bind(f.workspace_id)
    .bind(MOST_SHOWN)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(Around {
        names: names
            .into_iter()
            .map(|(key, written, id, name, folder_id, updated_at)| Named {
                key,
                name: written,
                file: id.zip(name).zip(updated_at).map(|((id, name), updated_at)| Ref {
                    id,
                    name,
                    folder_id,
                    updated_at,
                }),
            })
            .collect(),
        from,
    })
}

/// The file a name written in another leads to.
pub async fn follow(tx: &mut Tx, from: Uuid, written: &str) -> Result<Option<Ref>, Error> {
    let f = crate::get(tx, from).await?;
    let Some(name) = name_of(written) else {
        return Ok(None);
    };
    sqlx::query_as(
        "SELECT id, name, folder_id, updated_at FROM files WHERE id = note_target($1, $2, note_key($3))",
    )
    .bind(f.workspace_id)
    .bind(f.folder_id)
    .bind(name)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)
}

/// Reads the names of files saved before they were kept, a few at a time. One that cannot be read is tried again later, then
/// left: it has no names until it is saved again.
pub async fn read_old(pool: &PgPool, stores: &Stores) -> Result<u64, Error> {
    let old: Vec<(Uuid, i32)> = sqlx::query_as(
        "SELECT v.file_id, v.version FROM file_versions v
         JOIN files f ON f.id = v.file_id AND f.current_version = v.version
         WHERE v.links_read_at IS NULL AND v.mime = 'text/markdown' AND v.size <= $1
           AND f.deleted_at IS NULL AND f.scan_status <> 'infected'
         ORDER BY v.created_at LIMIT $2",
    )
    .bind(MAX_EDIT_BYTES)
    .bind(AT_ONCE)
    .fetch_all(pool)
    .await
    .map_err(db_err)?;
    let mut done = 0;
    for (id, version) in old {
        let key = format!("note_links:{id}");
        if !tries::may(pool, &key).await? {
            continue;
        }
        let mut db = pool.acquire().await.map_err(db_err)?;
        match text_of(pool, stores, id, version).await {
            Ok(text) => {
                keep(&mut db, id, version, &text).await?;
                tries::forget(pool, &key).await?;
                done += 1;
            }
            Err(e) => {
                if tries::failed(pool, &key, &e.message, tries::SOON).await? {
                    read(&mut db, id, version).await?;
                    tries::forget(pool, &key).await?;
                }
            }
        }
    }
    Ok(done)
}

async fn text_of(pool: &PgPool, stores: &Stores, id: Uuid, version: i32) -> Result<String, Error> {
    let d = crate::download_system(pool, id, Some(version)).await?;
    let stream = crate::open(stores, pool, &d).await?;
    let staged = bragnan_storage::stage(&stores.staging_dir(), stream, MAX_EDIT_BYTES as u64)
        .await
        .map_err(backends::store_err)?;
    let text = text_at(&staged.path).await;
    staged.discard().await;
    text
}

/// The text of a staged file, whatever its bytes.
pub(crate) async fn text_at(path: &std::path::Path) -> Result<String, Error> {
    let bytes = tokio::fs::read(path)
        .await
        .map_err(|e| Error::new(bragnan_core::error::ErrorKind::Internal, e.to_string()))?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_read_in_every_form() {
        let text = "See [[Trip to Porto]], [[Budget.md|the money]] and [[Work/Plan#Dates]].\n\
                    | a | b |\n| [[Hotel\\|where]] | [[Trip to Porto]] |\n[[]] [[ | nothing]] [not one] [[never closed";
        assert_eq!(names(text), ["Budget.md", "Hotel", "Plan", "Trip to Porto"]);
        assert_eq!(names("[[one [[Two]]"), ["Two"]);
    }

    #[test]
    fn code_names_nothing() {
        let text = "`[[a]]` and ``[[b]] ` [[c]]`` then [[d]]\n```sh\nif [[ -f x ]]; then\n[[e]]\n```\n~~~\n[[f]]\n```\n~~~\n\
                    [[g]] a ` alone [[h]]";
        assert_eq!(names(text), ["d", "g", "h"]);
    }

    #[test]
    fn a_file_made_by_a_program_has_an_end() {
        let text: String = (0..MAX_NAMES + 50).map(|i| format!("[[n{i}]] ")).collect();
        assert_eq!(names(&text).len(), MAX_NAMES);
    }
}
