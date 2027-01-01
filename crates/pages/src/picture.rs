//! A picture behind a page (ADR-0266).
//!
//! It is made from a file somebody who may change the page can read, and kept with the page, light: whoever sees the page sees it,
//! and nobody is given the file by it. When the file goes to the trash or is deleted, the page has its colour again.
//! Or it is one of those that come with Bragnan ([`backgrounds::READY`]): the web app serves them, and the page has only its name.

use bragnan_core::{
    backgrounds,
    error::{Error, ErrorKind},
};
use bragnan_db::{Db, Scope, Tx, db_err, sqlx};
use bragnan_files::{self as files, Stores, picture as made};
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use tokio::sync::Semaphore;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{Page, history, hold};

/// Pictures made at the same time: decoding a large photo takes a processor and memory.
static MAKING: Semaphore = Semaphore::const_new(2);

/// How a picture is placed: it covers the page, it is seen whole, or it is repeated.
pub const FITS: &[&str] = &["fill", "whole", "repeat"];
/// What is between the picture and the words of the page.
pub const VEILS: &[&str] = &["light", "medium", "strong"];

/// What a page has behind it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[schema(as = PagePicture)]
pub struct Picture {
    pub id: Uuid,
    /// One of those that come with Bragnan, served by the web app at `/backgrounds/{ready}.webp`.
    #[serde(default)]
    pub ready: Option<String>,
    /// `fill`, `whole` or `repeat`.
    pub fit: String,
    pub blurred: bool,
    /// How much it is covered so that the words on it are read: `light`, `medium` or `strong`.
    pub veil: String,
    /// Its file was deleted or is in the trash: the page has its colour again.
    #[serde(default)]
    pub gone: bool,
}

/// The picture of a page and how it is shown; what is left out stays as it is.
#[derive(Debug, Clone, Default, Deserialize, ToSchema)]
#[schema(as = PagePictureRequest)]
pub struct PictureRequest {
    /// A picture of Files, in PNG, JPEG or WebP. Without it nor `ready`, the one the page has.
    pub file_id: Option<Uuid>,
    /// One of those that come with Bragnan, instead of a file.
    pub ready: Option<String>,
    pub fit: Option<String>,
    pub blurred: Option<bool>,
    pub veil: Option<String>,
    /// The request of the assistant that asks for it: never said from outside.
    #[serde(skip)]
    #[schema(ignore)]
    pub by_run: Option<Uuid>,
}

/// One as it is served.
#[derive(Debug, sqlx::FromRow)]
pub struct Stored {
    pub content_type: String,
    pub bytes: Vec<u8>,
}

/// What a request of a page reads of its picture.
pub(crate) const OF_PAGE: &str =
    "(SELECT jsonb_build_object('id', b.id, 'ready', b.ready, 'fit', b.fit, 'blurred', b.blurred, 'veil', b.veil,
                                          'gone', NOT app_page_picture_there(b.id))
          FROM page_pictures b WHERE b.page_id = p.id AND b.current) AS picture";

fn one_of(field: &str, said: Option<&str>, known: &[&str]) -> Result<Option<String>, Error> {
    match said {
        None => Ok(None),
        Some(v) if known.contains(&v) => Ok(Some(v.to_owned())),
        Some(_) => Err(Error::field(field, "invalid")),
    }
}

/// The light picture of a file the caller can read.
async fn light(db: &Db, scope: Scope, stores: &Stores, file: Uuid) -> Result<made::Picture, Error> {
    let mut tx = db.scoped(scope).await?;
    let known = files::get(&mut tx, file).await.map_err(|e| match e.kind {
        ErrorKind::NotFound => Error::field("file_id", "invalid"),
        _ => e,
    })?;
    if known.deleted_at.is_some() {
        return Err(Error::field("file_id", "invalid"));
    }
    if usize::try_from(known.size).is_ok_and(|size| size > made::MAX_BEHIND_BYTES) {
        return Err(Error::field("picture", "too_large"));
    }
    let d = files::download(&mut tx, file, None).await?;
    tx.commit().await.map_err(db_err)?;
    let _permit = MAKING
        .acquire()
        .await
        .map_err(|_| Error::new(ErrorKind::Unavailable, "Try again in a moment."))?;
    let mut stream = files::open(stores, db.system(), &d).await?;
    let mut raw = Vec::new();
    while let Some(chunk) = stream.next().await {
        raw.extend_from_slice(&chunk.map_err(Error::internal)?);
        if raw.len() > made::MAX_BEHIND_BYTES {
            return Err(Error::field("picture", "too_large"));
        }
    }
    tokio::task::spawn_blocking(move || made::behind(&raw))
        .await
        .map_err(Error::internal)?
}

/// Puts a picture behind a page, or changes how the one it has is shown.
pub async fn put(
    db: &Db,
    scope: Scope,
    stores: &Stores,
    page: Uuid,
    req: &PictureRequest,
) -> Result<Page, Error> {
    let fit = one_of("fit", req.fit.as_deref(), FITS)?;
    let veil = one_of("veil", req.veil.as_deref(), VEILS)?;
    let ready = one_of("ready", req.ready.as_deref(), backgrounds::READY)?;
    if ready.is_some() && req.file_id.is_some() {
        return Err(Error::field("ready", "invalid"));
    }
    // Refused before a large file is read for nothing.
    let mut tx = db.scoped(scope).await?;
    hold(&mut tx, page).await?;
    tx.rollback().await.map_err(db_err)?;
    let new = match req.file_id {
        Some(file) => Some((file, light(db, scope, stores, file).await?)),
        None => None,
    };
    let mut tx = db.scoped(scope).await?;
    if let Some(run) = req.by_run {
        history::by_run(&mut tx, run).await?;
    }
    history::begin(&mut tx, page).await?;
    if new.is_some() || ready.is_some() {
        let (file, picture) = new.unzip();
        // A new one is shown as the one before was.
        let before: Option<(String, bool, String)> = sqlx::query_as(
            "UPDATE page_pictures SET current = false WHERE page_id = $1 AND current RETURNING fit, blurred, veil",
        )
        .bind(page)
        .fetch_optional(&mut *tx)
        .await
        .map_err(db_err)?;
        let (was_fit, was_blurred, was_veil) = before.unwrap_or(("fill".into(), false, "medium".into()));
        sqlx::query(
            "INSERT INTO page_pictures (page_id, tenant_id, user_id, file_id, content_type, bytes, fit, blurred, veil, ready)
             SELECT p.id, p.tenant_id, p.user_id, $2, $3, $4, $5, $6, $7, $8 FROM pages p WHERE p.id = $1",
        )
        .bind(page)
        .bind(file)
        .bind(picture.as_ref().map(|p| p.content_type))
        .bind(picture.as_ref().map(|p| p.bytes.as_slice()))
        .bind(fit.unwrap_or(was_fit))
        .bind(req.blurred.unwrap_or(was_blurred))
        .bind(veil.unwrap_or(was_veil))
        .bind(ready)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
        tidy(&mut tx, page).await?;
    } else {
        let there = sqlx::query(
            "UPDATE page_pictures SET fit = coalesce($2, fit), blurred = coalesce($3, blurred), veil = coalesce($4, veil)
             WHERE page_id = $1 AND current",
        )
        .bind(page)
        .bind(fit)
        .bind(req.blurred)
        .bind(veil)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
        if there.rows_affected() == 0 {
            return Err(Error::field("file_id", "required"));
        }
    }
    let now = crate::get(&mut tx, page).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(now)
}

/// Takes the picture off a page: its colour is behind it again.
pub async fn remove(tx: &mut Tx, page: Uuid) -> Result<Page, Error> {
    history::begin(tx, page).await?;
    sqlx::query("UPDATE page_pictures SET current = false WHERE page_id = $1 AND current")
        .bind(page)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    tidy(tx, page).await?;
    crate::get(tx, page).await
}

/// The picture of an earlier version, behind the page again; one whose file is gone stays away.
pub(crate) async fn back(tx: &mut Tx, page: Uuid, was: Option<&Picture>) -> Result<(), Error> {
    sqlx::query("UPDATE page_pictures SET current = false WHERE page_id = $1 AND current")
        .bind(page)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    if let Some(p) = was {
        sqlx::query(
            "UPDATE page_pictures SET current = true, fit = $3, blurred = $4, veil = $5 WHERE id = $1 AND page_id = $2",
        )
        .bind(p.id)
        .bind(page)
        .bind(&p.fit)
        .bind(p.blurred)
        .bind(&p.veil)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    }
    tidy(tx, page).await
}

/// Deletes the pictures a page no longer has, but those of its earlier versions, and the one that the visitors of its copy on the web still see.
pub(crate) async fn tidy(tx: &mut Tx, page: Uuid) -> Result<(), Error> {
    sqlx::query("SELECT app_tidy_page_pictures($1)")
        .bind(page)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    Ok(())
}

/// The picture of a page, for whoever sees the page; those of its earlier versions, for who may go back to them.
pub async fn read(tx: &mut Tx, page: Uuid, id: Uuid) -> Result<Stored, Error> {
    sqlx::query_as(
        "SELECT content_type, bytes FROM page_pictures
         WHERE id = $2 AND page_id = $1 AND bytes IS NOT NULL
           AND (current OR EXISTS (SELECT 1 FROM page_versions v WHERE v.page_id = $1 AND v.was #>> '{picture,id}' = $2::text))
           AND app_page_picture_there(id)",
    )
    .bind(page)
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?
    .ok_or_else(Error::not_found)
}

/// The picture of a page on the web, for who was given its signed address.
pub async fn read_public(db: &Db, id: Uuid) -> Result<Stored, Error> {
    sqlx::query_as(
        "SELECT b.content_type, b.bytes FROM page_pictures b JOIN public_pages w ON w.page_id = b.page_id
         WHERE b.id = $1 AND w.shown #>> '{picture,id}' = b.id::text AND b.bytes IS NOT NULL
           AND app_page_picture_there(b.id)",
    )
    .bind(id)
    .fetch_optional(db.system())
    .await
    .map_err(db_err)?
    .ok_or_else(Error::not_found)
}
