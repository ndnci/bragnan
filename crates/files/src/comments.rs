//! What people write beside a file (ADR-0218): a comment, on the whole or on some words of it, and the answers under it.
//! Whoever reads the file reads them; whoever may change it writes them, and says when one is settled.

use bragnan_core::error::{Error, ErrorKind, FieldError};
use bragnan_db::{Tx, db_err, sqlx};
use bragnan_notify::Priority;
use serde::{Deserialize, Serialize};
use serde_json::json;
use time::OffsetDateTime;
use uuid::Uuid;

/// The kind of notification of a comment.
pub const NOTIFIED_AS: &str = "file.comment";
/// Characters of one comment, and of the words it is about.
pub const MAX_BODY: usize = 4_000;
pub const MAX_QUOTE: usize = 500;
/// Comments of one file, answers included.
pub const MAX_COMMENTS: i64 = 1_000;

#[derive(Debug, Clone, Serialize, sqlx::FromRow, utoipa::ToSchema)]
#[schema(as = FileComment)]
pub struct Comment {
    pub id: Uuid,
    pub file_id: Uuid,
    /// The comment this one answers.
    pub parent_id: Option<Uuid>,
    /// `null` once the account is gone.
    pub author: Option<String>,
    /// The caller wrote it, or their assistant did.
    pub mine: bool,
    pub by_assistant: bool,
    /// The words of the file it is about, as they were.
    pub quote: Option<String>,
    pub body: String,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339::option")]
    pub edited_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub resolved_at: Option<OffsetDateTime>,
    pub resolved_by: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize, utoipa::ToSchema)]
#[schema(as = NewFileComment)]
pub struct New {
    /// 1 to 4,000 characters.
    pub body: String,
    /// The words of the file it is about, 500 characters at most.
    pub quote: Option<String>,
    /// The comment this one answers.
    pub parent_id: Option<Uuid>,
}

#[derive(Debug, Clone, Default, Deserialize, utoipa::ToSchema)]
#[schema(as = FileCommentPatch)]
pub struct Patch {
    /// Only its author changes it.
    pub body: Option<String>,
    /// Settled, or open again: a comment that answers none.
    pub resolved: Option<bool>,
}

const COLUMNS: &str = "c.id, c.file_id, c.parent_id, a.display_name AS author, c.author_id IS NOT DISTINCT FROM app_user() AS mine,
    c.by_assistant, c.quote, c.body, c.created_at, c.edited_at, c.resolved_at, r.display_name AS resolved_by";
const FROM: &str =
    "file_comments c LEFT JOIN users a ON a.id = c.author_id LEFT JOIN users r ON r.id = c.resolved_by";

/// The comments of a file, the first written first.
pub async fn list(tx: &mut Tx, file: Uuid) -> Result<Vec<Comment>, Error> {
    crate::get(tx, file).await?;
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM {FROM} WHERE c.file_id = $1 ORDER BY c.created_at, c.id LIMIT {MAX_COMMENTS}"
    )))
    .bind(file)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

pub async fn get(tx: &mut Tx, id: Uuid) -> Result<Comment, Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM {FROM} WHERE c.id = $1"
    )))
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?
    .ok_or_else(Error::not_found)
}

fn words(said: &str, field: &'static str, max: usize) -> Result<String, Error> {
    let said = said.trim();
    if said.is_empty() {
        return Err(Error::field(field, "required"));
    }
    if said.chars().count() > max {
        return Err(Error::field(field, "too_long"));
    }
    Ok(said.to_owned())
}

/// Writes a comment, and tells whoever put the file there and whoever is in the same discussion.
pub async fn add(tx: &mut Tx, file: Uuid, n: &New, by_assistant: bool) -> Result<Comment, Error> {
    let f = crate::get(tx, file).await?;
    if !f.can_edit || f.deleted_at.is_some() {
        return Err(Error::forbidden());
    }
    let body = words(&n.body, "body", MAX_BODY)?;
    let quote = match n.quote.as_deref().filter(|q| !q.trim().is_empty()) {
        Some(q) if n.parent_id.is_none() => Some(words(q, "quote", MAX_QUOTE)?),
        _ => None,
    };
    if let Some(parent) = n.parent_id {
        let p = get(tx, parent).await?;
        if p.file_id != file || p.parent_id.is_some() {
            return Err(Error::field("parent_id", "invalid"));
        }
    }
    let there: i64 = sqlx::query_scalar("SELECT count(*) FROM file_comments WHERE file_id = $1")
        .bind(file)
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)?;
    if there >= MAX_COMMENTS {
        let mut e = Error::new(ErrorKind::Conflict, "This file has too many comments.");
        e.fields.push(FieldError {
            field: "body".into(),
            code: "too_many".into(),
        });
        return Err(e);
    }
    let id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO file_comments (id, tenant_id, file_id, parent_id, author_id, by_assistant, quote, body)
         VALUES ($1, app_tenant(), $2, $3, app_user(), $4, $5, $6)",
    )
    .bind(id)
    .bind(file)
    .bind(n.parent_id)
    .bind(by_assistant)
    .bind(&quote)
    .bind(&body)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    let written = get(tx, id).await?;
    tell(tx, &f, &written).await?;
    Ok(written)
}

/// Those who are still in the space, never whoever wrote it.
async fn tell(tx: &mut Tx, f: &crate::File, c: &Comment) -> Result<(), Error> {
    let who: Vec<Uuid> = sqlx::query_scalar(
        "SELECT DISTINCT m.user_id FROM memberships m
         WHERE m.workspace_id = $1 AND m.user_id <> app_user()
           AND (m.user_id = $2 OR ($3::uuid IS NOT NULL AND m.user_id IN
                (SELECT o.author_id FROM file_comments o WHERE o.id = $3 OR o.parent_id = $3)))",
    )
    .bind(f.workspace_id)
    .bind(f.created_by)
    .bind(c.parent_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    for user_id in who {
        let body = match &c.author {
            Some(name) => format!("{name}: {}", c.body),
            None => c.body.clone(),
        };
        bragnan_notify::notify(
            tx,
            bragnan_notify::New {
                user_id,
                kind: NOTIFIED_AS,
                title: f.name.clone(),
                body: Some(body),
                subject: json!({ "kind": "file", "id": f.id }),
                priority: Priority::Normal,
                group_key: Some(format!("{NOTIFIED_AS}:{}", f.id)),
                dedup_key: Some(format!("{NOTIFIED_AS}:{}", c.id)),
            },
        )
        .await?;
    }
    Ok(())
}

/// Changes the words of one's own comment, or says that one is settled.
pub async fn update(tx: &mut Tx, id: Uuid, p: &Patch) -> Result<Comment, Error> {
    let c = get(tx, id).await?;
    if !crate::get(tx, c.file_id).await?.can_edit {
        return Err(Error::forbidden());
    }
    if let Some(body) = &p.body {
        if !c.mine {
            return Err(Error::forbidden());
        }
        let body = words(body, "body", MAX_BODY)?;
        if body != c.body {
            sqlx::query("UPDATE file_comments SET body = $2, edited_at = now() WHERE id = $1")
                .bind(id)
                .bind(&body)
                .execute(&mut **tx)
                .await
                .map_err(db_err)?;
        }
    }
    if let Some(resolved) = p.resolved {
        if c.parent_id.is_some() {
            return Err(Error::field("resolved", "invalid"));
        }
        sqlx::query(
            "UPDATE file_comments SET resolved_at = CASE WHEN $2 THEN coalesce(resolved_at, now()) END,
                    resolved_by = CASE WHEN $2 THEN coalesce(resolved_by, app_user()) END WHERE id = $1",
        )
        .bind(id)
        .bind(resolved)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    }
    get(tx, id).await
}

/// Deletes one's own comment, with the answers under it.
pub async fn delete(tx: &mut Tx, id: Uuid) -> Result<(), Error> {
    if !get(tx, id).await?.mine {
        return Err(Error::forbidden());
    }
    sqlx::query("DELETE FROM file_comments WHERE id = $1")
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    Ok(())
}
