//! How a person looks in the app: their own picture, one of the drawn avatars, or their initials
//! (ADR-0067). Only the person changes theirs; whoever sees the person sees their picture.

use std::collections::HashMap;

use bragnan_core::Error;
use bragnan_core::config::PeopleFound;
use bragnan_db::{AuditEntry, Db, Scope, Tx, audit, db_err};
use serde::Serialize;
use time::OffsetDateTime;
use uuid::Uuid;

/// The drawn avatars shipped with the web app (`/avatars/<id>.svg`): five feminine, five masculine.
pub const DRAWN: [&str; 10] = ["f1", "f2", "f3", "f4", "f5", "m1", "m2", "m3", "m4", "m5"];

/// The largest stored picture (the database refuses more).
pub const MAX_PICTURE_BYTES: usize = 512 * 1024;

/// What shows a person. Neither field set: their initials.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Avatar {
    /// One of [`DRAWN`].
    pub drawn: Option<String>,
    /// Where their picture is read; it changes with every new picture.
    pub picture_url: Option<String>,
}

impl Avatar {
    pub fn new(user_id: Uuid, drawn: Option<String>, picture_at: Option<OffsetDateTime>) -> Self {
        match picture_at {
            Some(at) => Avatar {
                drawn: None,
                picture_url: Some(format!("/api/v1/users/{user_id}/picture?v={}", version(at))),
            },
            None => Avatar {
                drawn,
                picture_url: None,
            },
        }
    }
}

impl Avatar {
    /// The same for somebody found when inviting into `space`, who shares none with the person yet: their picture is read
    /// with the name of that space (ADR-0302).
    pub fn of_found(
        user_id: Uuid,
        space: Uuid,
        drawn: Option<String>,
        picture_at: Option<OffsetDateTime>,
    ) -> Self {
        let mut avatar = Avatar::new(user_id, drawn, picture_at);
        if let Some(url) = &mut avatar.picture_url {
            url.push_str(&format!("&space={space}"));
        }
        avatar
    }
}

/// A short token that changes when the picture does.
pub(crate) fn version(at: OffsetDateTime) -> String {
    format!("{:x}", at.unix_timestamp_nanos() / 1_000)
}

/// A stored picture, as served.
#[derive(Debug, Clone)]
pub struct StoredPicture {
    pub content_type: String,
    pub bytes: Vec<u8>,
}

pub(crate) fn check_picture(content_type: &str, bytes: &[u8]) -> Result<(), Error> {
    if !matches!(content_type, "image/png" | "image/jpeg") || bytes.is_empty() {
        return Err(Error::field("picture", "not_image"));
    }
    if bytes.len() > MAX_PICTURE_BYTES {
        return Err(Error::field("picture", "too_large"));
    }
    Ok(())
}

/// The avatars of the people among `ids` the caller may see (the others are left out).
pub async fn of_users(tx: &mut Tx, ids: &[Uuid]) -> Result<HashMap<Uuid, Avatar>, Error> {
    let rows: Vec<(Uuid, Option<String>, Option<OffsetDateTime>)> = sqlx::query_as(
        "SELECT u.id, u.avatar_drawn, p.updated_at FROM users u
         LEFT JOIN user_pictures p ON p.user_id = u.id
         WHERE u.id = ANY ($1)",
    )
    .bind(ids)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(rows
        .into_iter()
        .map(|(id, drawn, at)| (id, Avatar::new(id, drawn, at)))
        .collect())
}

async fn record(tx: &mut Tx, scope: Scope, kind: &str) -> Result<(), Error> {
    audit(
        tx,
        AuditEntry {
            tenant_id: Some(scope.tenant_id),
            actor_type: "user",
            actor_id: Some(scope.user_id),
            target_type: Some("user"),
            target_id: Some(scope.user_id.to_string()),
            metadata: serde_json::json!({ "avatar": kind }),
            ..AuditEntry::new("profile.avatar", "success")
        },
    )
    .await
}

/// Shows one of the drawn avatars, or the initials (`None`). A picture is deleted.
pub async fn choose(db: &Db, scope: Scope, drawn: Option<&str>) -> Result<(), Error> {
    let drawn = match drawn {
        Some(d) if DRAWN.contains(&d) => Some(d.to_owned()),
        Some(_) => return Err(Error::field("drawn", "unsupported")),
        None => None,
    };
    let mut tx = db.scoped(scope).await?;
    sqlx::query("UPDATE users SET avatar_drawn = $1, updated_at = now() WHERE id = app_user()")
        .bind(&drawn)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    sqlx::query("DELETE FROM user_pictures WHERE user_id = app_user()")
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    record(&mut tx, scope, if drawn.is_some() { "drawn" } else { "initials" }).await?;
    tx.commit().await.map_err(db_err)
}

/// Shows the caller's own picture, already checked and re-encoded (`bragnan_files::picture`).
pub async fn set_picture(db: &Db, scope: Scope, content_type: &str, bytes: &[u8]) -> Result<(), Error> {
    check_picture(content_type, bytes)?;
    let mut tx = db.scoped(scope).await?;
    sqlx::query(
        "INSERT INTO user_pictures (user_id, tenant_id, content_type, bytes) VALUES (app_user(), app_tenant(), $1, $2)
         ON CONFLICT (user_id) DO UPDATE SET content_type = excluded.content_type, bytes = excluded.bytes,
                                             updated_at = clock_timestamp()",
    )
    .bind(content_type)
    .bind(bytes)
    .execute(&mut *tx)
    .await
    .map_err(db_err)?;
    sqlx::query("UPDATE users SET avatar_drawn = NULL, updated_at = now() WHERE id = app_user()")
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    record(&mut tx, scope, "picture").await?;
    tx.commit().await.map_err(db_err)
}

/// A person's picture, when the caller may see that person.
pub async fn picture(db: &Db, scope: Scope, user_id: Uuid) -> Result<StoredPicture, Error> {
    let mut tx = db.scoped(scope).await?;
    let row: Option<(String, Vec<u8>)> =
        sqlx::query_as("SELECT content_type, bytes FROM user_pictures WHERE user_id = $1")
            .bind(user_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    let (content_type, bytes) = row.ok_or_else(Error::not_found)?;
    Ok(StoredPicture { content_type, bytes })
}

/// The same for somebody the person finds when inviting into `space` (ADR-0302).
pub async fn picture_of_found(
    db: &Db,
    scope: Scope,
    space: Uuid,
    among: PeopleFound,
    user_id: Uuid,
) -> Result<StoredPicture, Error> {
    let mut tx = db.scoped(scope).await?;
    let row: Option<(String, Vec<u8>)> =
        sqlx::query_as("SELECT content_type, bytes FROM app_found_picture($1, $2, $3)")
            .bind(space)
            .bind(among.as_str())
            .bind(user_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    let (content_type, bytes) = row.ok_or_else(Error::not_found)?;
    Ok(StoredPicture { content_type, bytes })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_wins_over_a_drawn_avatar_and_its_address_changes_with_it() {
        let id = Uuid::nil();
        assert_eq!(Avatar::new(id, None, None), Avatar::default());
        assert_eq!(
            Avatar::new(id, Some("f2".into()), None).drawn.as_deref(),
            Some("f2")
        );
        let at = OffsetDateTime::UNIX_EPOCH + time::Duration::seconds(10);
        let a = Avatar::new(id, Some("f2".into()), Some(at));
        assert_eq!(a.drawn, None);
        let url = a.picture_url.unwrap_or_default();
        assert!(url.starts_with(&format!("/api/v1/users/{id}/picture?v=")));
        let later = Avatar::new(id, None, Some(at + time::Duration::milliseconds(1)));
        assert_ne!(Some(url), later.picture_url);
    }

    #[test]
    fn only_small_png_and_jpeg_pictures_are_stored() {
        assert!(check_picture("image/png", b"x").is_ok());
        assert!(check_picture("image/svg+xml", b"<svg/>").is_err());
        assert!(check_picture("image/jpeg", b"").is_err());
        assert!(check_picture("image/jpeg", &vec![0; MAX_PICTURE_BYTES + 1]).is_err());
    }
}
