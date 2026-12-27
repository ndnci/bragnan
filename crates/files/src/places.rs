//! Files kept tidy (ADR-0228): a folder for what Bragnan makes and one for what people send it, used when nothing
//! else says where a file goes; and where a file is used, for who is about to delete it for good.
//!
//! - Only in a person's own space: in a shared one, how files are arranged is everyone's business.
//! - The person's rules come first, then what they taught by moving files; these folders come last.
//! - A folder is known by its role: it can be renamed or moved. In the trash it loses it, and another is made when it
//!   is needed.

use bragnan_core::error::Error;
use bragnan_db::{Tx, db_err, sqlx};
use serde::Serialize;
use uuid::Uuid;

use crate::{File, Folder, get, organize, readable_workspace, writable_workspace};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// What Bragnan makes.
    Made,
    /// What is sent to it with a message.
    Sent,
}

impl Place {
    fn role(self) -> &'static str {
        match self {
            Place::Made => "made",
            Place::Sent => "sent",
        }
    }

    fn name(self, locale: &str) -> &'static str {
        let t = &bragnan_notify::text::texts(locale).files;
        match self {
            Place::Made => t.made_folder,
            Place::Sent => t.sent_folder,
        }
    }
}

/// Where the files Bragnan makes come from, as their provenance says it.
const MADE: &[&str] = &["agent", "created", "browser", "browser_download"];

/// Whether the person has their files sorted: yes, until they say otherwise.
async fn sorted(tx: &mut Tx) -> Result<bool, Error> {
    sqlx::query_scalar(
        "SELECT coalesce((preferences ->> 'sort_files')::boolean, true) FROM users WHERE id = app_user()",
    )
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)
}

async fn known(tx: &mut Tx, ws: Uuid, place: Place) -> Result<Option<Folder>, Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {} FROM folders d WHERE d.workspace_id = $1 AND d.role = $2 AND d.deleted_at IS NULL",
        crate::FOLDER_COLUMNS
    )))
    .bind(ws)
    .bind(place.role())
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)
}

/// The folder of a place, made the first time in the person's language. One they already have under that name is taken.
async fn folder_of(tx: &mut Tx, ws: Uuid, place: Place) -> Result<Folder, Error> {
    // Two files that arrive together make one folder.
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('bragnan.places.' || $1::text, 0))")
        .bind(ws)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    if let Some(f) = known(tx, ws, place).await? {
        return Ok(f);
    }
    let locale: String = sqlx::query_scalar("SELECT locale FROM users WHERE id = app_user()")
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)?;
    let name = place.name(&locale);
    let same: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM folders WHERE workspace_id = $1 AND parent_id IS NULL AND lower(name) = lower($2)
           AND role IS NULL AND deleted_at IS NULL",
    )
    .bind(ws)
    .bind(name)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?;
    let id = match same {
        Some(id) => id,
        None => {
            let name = crate::free_folder_name(tx, ws, None, name).await?;
            crate::create_folder(tx, Some(ws), None, &name).await?.id
        }
    };
    sqlx::query("UPDATE folders SET role = $2 WHERE id = $1")
        .bind(id)
        .bind(place.role())
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    crate::folder(tx, id).await
}

/// Puts a file that nothing else sorted in its folder. Nothing, when it stays where it is.
pub async fn put(tx: &mut Tx, file: Uuid, place: Place) -> Result<Option<Folder>, Error> {
    let f = get(tx, file).await?;
    let own = writable_workspace(tx, None).await?;
    if f.folder_id.is_some() || f.deleted_at.is_some() || f.workspace_id != own || !sorted(tx).await? {
        return Ok(None);
    }
    let folder = folder_of(tx, own, place).await?;
    organize::move_file(tx, &f, Some(folder.id), &f.name, &[], &[]).await?;
    Ok(Some(folder))
}

/// The two folders, and what they do not hold yet.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
#[schema(as = FilePlaces)]
pub struct Places {
    /// The folder of what Bragnan makes, once there is one.
    pub made: Option<Folder>,
    /// The folder of what is sent with messages, once there is one.
    pub sent: Option<Folder>,
    /// How many files made or sent earlier are in no folder.
    pub loose: i64,
}

/// The files of the space in no folder that Bragnan made (`true`) or was sent. Those a rule waits an answer for are
/// left to it.
const LOOSE: &str = "FROM files f
     CROSS JOIN LATERAL (SELECT f.provenance ->> 'source' = ANY ($2) AS made) k
     WHERE f.workspace_id = $1 AND f.folder_id IS NULL AND f.deleted_at IS NULL
       AND (k.made OR EXISTS (SELECT 1 FROM message_attachments a WHERE a.file_id = f.id))
       AND NOT EXISTS (SELECT 1 FROM file_organize_actions o WHERE o.file_id = f.id AND o.status = 'suggested')";

pub async fn places(tx: &mut Tx) -> Result<Places, Error> {
    let ws = writable_workspace(tx, None).await?;
    Ok(Places {
        made: known(tx, ws, Place::Made).await?,
        sent: known(tx, ws, Place::Sent).await?,
        loose: sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT count(*) {LOOSE}")))
            .bind(ws)
            .bind(MADE)
            .fetch_one(&mut **tx)
            .await
            .map_err(db_err)?,
    })
}

/// How many files are put away at once: the button is there again for what is left.
const AT_ONCE: i64 = 2000;

/// Puts away what was made and sent before, when the person asks for it. How many files moved.
pub async fn tidy(tx: &mut Tx) -> Result<u64, Error> {
    let ws = writable_workspace(tx, None).await?;
    let loose: Vec<(Uuid, bool)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT f.id, coalesce(k.made, false) {LOOSE} ORDER BY f.created_at LIMIT {AT_ONCE}"
    )))
    .bind(ws)
    .bind(MADE)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    for (id, made) in &loose {
        let place = if *made { Place::Made } else { Place::Sent };
        let folder = folder_of(tx, ws, place).await?;
        let f: File = get(tx, *id).await?;
        organize::move_file(tx, &f, Some(folder.id), &f.name, &[], &[]).await?;
    }
    Ok(loose.len() as u64)
}

/// Where files are used, among what the caller sees.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, sqlx::FromRow, utoipa::ToSchema)]
#[schema(as = FileUses)]
pub struct Uses {
    /// The caller's conversations where they were sent or made.
    pub conversations: i64,
    /// The rows of tables that name them.
    pub rows: i64,
    /// The robots that work with them.
    pub robots: i64,
}

/// Where a file is used.
pub async fn uses(tx: &mut Tx, file: Uuid) -> Result<Uses, Error> {
    get(tx, file).await?;
    count(tx, vec![file]).await
}

/// Where the files in the trash of a space are used.
pub async fn trash_uses(tx: &mut Tx, ws: Option<Uuid>) -> Result<Uses, Error> {
    let ws = readable_workspace(tx, ws).await?;
    let files: Vec<Uuid> =
        sqlx::query_scalar("SELECT id FROM files WHERE workspace_id = $1 AND deleted_at IS NOT NULL")
            .bind(ws)
            .fetch_all(&mut **tx)
            .await
            .map_err(db_err)?;
    count(tx, files).await
}

async fn count(tx: &mut Tx, files: Vec<Uuid>) -> Result<Uses, Error> {
    if files.is_empty() {
        return Ok(Uses::default());
    }
    sqlx::query_as(
        "SELECT (SELECT count(*) FROM (
                    SELECT m.conversation_id FROM message_attachments a JOIN messages m ON m.id = a.message_id
                    WHERE a.file_id = ANY ($1)
                    UNION
                    SELECT r.conversation_id FROM files f JOIN runs r ON r.id =
                        CASE WHEN f.provenance ->> 'run_id' ~ '^[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$'
                             THEN (f.provenance ->> 'run_id')::uuid END
                    WHERE f.id = ANY ($1)) c) AS conversations,
                (SELECT count(DISTINCT r.id) FROM data_fields d JOIN data_rows r ON r.table_id = d.table_id
                 WHERE d.kind = 'file' AND r.cells -> d.key ?| $2) AS rows,
                (SELECT count(*) FROM robots WHERE scene_file_id = ANY ($1) OR policy_file_id = ANY ($1)) AS robots",
    )
    .bind(&files)
    .bind(files.iter().map(Uuid::to_string).collect::<Vec<_>>())
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)
}

/// A file that was deleted for good, as a conversation remembers it.
#[derive(Debug, Clone, Serialize, sqlx::FromRow, utoipa::ToSchema)]
#[schema(as = GoneFile)]
pub struct Gone {
    pub id: Uuid,
    pub name: String,
    pub mime: String,
    #[serde(with = "time::serde::rfc3339")]
    pub deleted_at: time::OffsetDateTime,
}

/// What a request of the caller remembers of a file that is no more.
pub async fn gone(tx: &mut Tx, file: Uuid) -> Result<Gone, Error> {
    sqlx::query_as(
        "SELECT file_id AS id, name, mime, deleted_at FROM run_files_gone g
         WHERE file_id = $1 AND NOT EXISTS (SELECT 1 FROM files f WHERE f.id = g.file_id) LIMIT 1",
    )
    .bind(file)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?
    .ok_or_else(Error::not_found)
}
