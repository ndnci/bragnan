//! The page of an app on the web, for people without an account (ADR-0202).
//!
//! - It is a copy of the page, made when the person puts it there. A later version of the app is shown once they say so.
//! - Nothing in it sends anything: its buttons lose where they went, before the page leaves the server.
//! - What its views read from the APIs of the person is written out, unless they chose to show it. Then the values are
//!   read as for them, and kept: any number of visitors asks an API once every few minutes at most.
//! - It opens as long as the person is here and may share by link, and the app is installed and on.

use bragnan_apps::{manifest::localized, page};
use bragnan_core::error::{Error, ErrorKind, FieldError};
use bragnan_db::{Db, Scope, Tx, db_err, sqlx};
pub use bragnan_identity::public_address::Key;
use bragnan_identity::public_address::{self, MAX_SLUG};
use bragnan_views::{Words, live};
use futures_util::{StreamExt, stream};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::live::{Live, Place, State, Why};

/// The switch of the instance (`contracts/features.json`).
pub const FEATURE: &str = "public_apps";
/// Pages of a person on the web, at once.
pub const MOST: i64 = 50;
/// Views read at the same time for a visitor.
const READ_AT_ONCE: usize = 4;

/// A page on the web, for the person who put it there.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Public {
    pub id: Uuid,
    pub app_id: String,
    pub slug: String,
    pub title: String,
    pub live: bool,
    /// It asks for a password.
    pub locked: bool,
    pub opened: i64,
    /// The app was changed since: the page still shows what it was.
    pub outdated: bool,
    pub created_at: OffsetDateTime,
    pub updated_at: OffsetDateTime,
}

/// How a page is shown.
#[derive(Debug, Clone, Default)]
pub struct Shared {
    /// What its views read from the APIs of the person is shown too.
    pub live: bool,
    /// It asks for a password: this one, or the one it has already.
    pub locked: bool,
    pub password: Option<String>,
}

/// What someone who has the address sees.
#[derive(Debug, Clone)]
pub enum Opened {
    /// The page asks for its password first, and says nothing else.
    Locked,
    Page(Shown),
}

#[derive(Debug, Clone)]
pub struct Shown {
    pub title: String,
    pub locale: String,
    pub markdown: String,
    pub updated_at: OffsetDateTime,
    /// When the oldest of the values it reads was read.
    pub read_at: Option<OffsetDateTime>,
    /// Opens it again without the password, as long as it is the same.
    pub pass: Option<String>,
}

const COLUMNS: &str =
    "p.id, p.app_id, p.slug, p.title, p.live, p.password_hash IS NOT NULL AS locked, p.opened,
    p.checksum <> i.checksum AS outdated, p.created_at, p.updated_at";
const FROM: &str = "public_apps p JOIN app_installs i USING (tenant_id, user_id, app_id)";

fn refused(code: &'static str, message: &'static str) -> Error {
    Error {
        fields: vec![FieldError {
            field: "app".into(),
            code: code.into(),
        }],
        ..Error::new(ErrorKind::Conflict, message)
    }
}

/// Puts the page of an app the person installed on the web, or what it is now in the place of what it was. Its address
/// stays the same.
pub async fn put(db: &Db, scope: Scope, app_id: &str, how: Shared) -> Result<Public, Error> {
    let installed = page::installed(db, scope, app_id).await?;
    let mut tx = db.scoped(scope).await?;
    let before: Option<(Option<String>,)> =
        sqlx::query_as("SELECT password_hash FROM public_apps WHERE app_id = $1 AND user_id = app_user()")
            .bind(app_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(db_err)?;
    let (there, locale): (i64, String) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM public_apps WHERE user_id = app_user()), locale FROM users WHERE id = app_user()",
    )
    .fetch_one(&mut *tx)
    .await
    .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    if before.is_none() && there >= MOST {
        return Err(refused("too_many", "Take a page off the web first."));
    }
    let hash = public_address::locked(how.locked, how.password, before.and_then(|(hash,)| hash)).await?;
    let title = localized(&installed.name, &locale);
    let mut tx = db.scoped(scope).await?;
    sqlx::query(
        "INSERT INTO public_apps (id, tenant_id, user_id, app_id, slug, title, locale, checksum, markdown, live, password_hash)
         VALUES ($1, app_tenant(), app_user(), $2, $3, $4, $9, $5, $6, $7, $8)
         ON CONFLICT (tenant_id, user_id, app_id) DO UPDATE
            SET title = EXCLUDED.title, locale = EXCLUDED.locale, checksum = EXCLUDED.checksum,
                markdown = EXCLUDED.markdown, live = EXCLUDED.live, password_hash = EXCLUDED.password_hash,
                updated_at = now()",
    )
    .bind(Uuid::now_v7())
    .bind(app_id)
    .bind(public_address::slug(title)?)
    .bind(title)
    .bind(&installed.checksum)
    .bind(&installed.markdown)
    .bind(how.live && !installed.connections.is_empty())
    .bind(hash)
    .bind(&locale)
    .execute(&mut *tx)
    .await
    .map_err(db_err)?;
    let public = one(&mut tx, app_id).await?.ok_or_else(Error::not_found)?;
    tx.commit().await.map_err(db_err)?;
    Ok(public)
}

/// The page of one app, when it is on the web.
pub async fn one(tx: &mut Tx, app_id: &str) -> Result<Option<Public>, Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM {FROM} WHERE p.app_id = $1 AND p.user_id = app_user()"
    )))
    .bind(app_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)
}

/// The pages of the person on the web, the latest first.
pub async fn list(tx: &mut Tx) -> Result<Vec<Public>, Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM {FROM} WHERE p.user_id = app_user() ORDER BY p.created_at DESC"
    )))
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

/// Takes a page off the web: its address opens nothing any more, and its copy is gone.
pub async fn remove(tx: &mut Tx, app_id: &str) -> Result<Uuid, Error> {
    sqlx::query_scalar("DELETE FROM public_apps WHERE app_id = $1 AND user_id = app_user() RETURNING id")
        .bind(app_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db_err)?
        .ok_or_else(Error::not_found)
}

/// A page somebody asks for.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Found {
    id: Uuid,
    tenant_id: Uuid,
    user_id: Uuid,
    app_id: String,
    title: String,
    locale: String,
    markdown: String,
    live: bool,
    password_hash: Option<String>,
    updated_at: OffsetDateTime,
}

/// The page at an address, to anyone. An unknown one, one taken off, and one whose person may no longer share this way
/// all answer "not found".
pub async fn find(db: &Db, slug: &str) -> Result<Found, Error> {
    if slug.len() > MAX_SLUG {
        return Err(Error::not_found());
    }
    sqlx::query_as(
        "SELECT p.id, p.tenant_id, p.user_id, p.app_id, p.title, p.locale, p.markdown, p.live, p.password_hash, p.updated_at
         FROM public_apps p
         JOIN app_installs i USING (tenant_id, user_id, app_id)
         JOIN users u ON u.id = p.user_id
         JOIN roles r ON r.id = u.role_id
         WHERE p.slug = $1 AND i.enabled AND u.disabled_at IS NULL
           AND 'share_links' = ANY (r.capabilities)
           AND NOT EXISTS (SELECT 1 FROM app_blocks b LEFT JOIN app_packages k ON k.checksum = p.checksum
                            WHERE b.app_id = p.app_id OR b.checksum = p.checksum OR b.signer = k.signer)",
    )
    .bind(slug)
    .fetch_optional(db.system())
    .await
    .map_err(db_err)?
    .ok_or_else(Error::not_found)
}

impl Found {
    /// Whose APIs its views read.
    pub fn scope(&self) -> Scope {
        Scope {
            tenant_id: self.tenant_id,
            user_id: self.user_id,
        }
    }

    /// The language the page is written in.
    pub fn locale(&self) -> &str {
        &self.locale
    }

    /// Whether a password is tried: it costs the server something, and is counted.
    pub fn tries(&self, key: &Key) -> bool {
        self.password_hash.is_some() && key.password.is_some()
    }

    /// What the visitor sees. `reads`: what reads the APIs of the person.
    pub async fn open(self, reads: Live<'_>, key: Key, words: &Words) -> Result<Opened, Error> {
        let Some(pass) =
            public_address::opens(self.id, self.password_hash.as_deref(), key, "public-app").await?
        else {
            return Ok(Opened::Locked);
        };
        let views = if self.live {
            live::all(&self.markdown)
        } else {
            Vec::new()
        };
        let app = self.app_id.as_str();
        // A view that cannot be read is written out like those that are not shown: the visitor can do nothing about it.
        let values: Vec<_> = stream::iter(views)
            .map(|v| async move {
                let shown = reads
                    .read(Place::App(app), &v.name, &v.body, Why::Visited, false)
                    .await;
                let shown = shown.ok().filter(|s| s.state == State::Ready)?;
                Some((v, shown.data?, shown.read_at))
            })
            .buffer_unordered(READ_AT_ONCE)
            .filter_map(std::future::ready)
            .collect()
            .await;
        let markdown = bragnan_views::for_visitors(
            &self.markdown,
            |v| {
                values
                    .iter()
                    .find(|(seen, _, _)| seen.name == v.name && seen.body == v.body)
                    .map(|(_, data, _)| data.clone())
            },
            words,
            &self.locale,
        );
        sqlx::query("UPDATE public_apps SET opened = opened + 1 WHERE id = $1")
            .bind(self.id)
            .execute(reads.db.system())
            .await
            .map_err(db_err)?;
        Ok(Opened::Page(Shown {
            title: self.title,
            locale: self.locale,
            markdown,
            updated_at: self.updated_at,
            read_at: values.iter().filter_map(|(_, _, at)| *at).min(),
            pass,
        }))
    }
}
