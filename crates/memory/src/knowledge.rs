//! The knowledge base of a shared space (ADR-0073).
//!
//! Its documents are ordinary sources marked `knowledge`, in the space and always shared with it:
//! the space's administrators add and remove them, every member reads and searches them, and
//! their assistants find and cite them through the usual search. Row-level security enforces it;
//! the checks here only turn a refusal into a clear answer.

use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{Scope, Tx, db_err, sqlx};
use serde::Serialize;
use uuid::Uuid;

use crate::ingest::{self, Added, COLUMNS, NewSource, Source};

/// What the person may do with a space's knowledge base.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum Access {
    /// A member: reads and searches.
    Read,
    /// An owner or administrator of the space: also adds and removes documents.
    Manage,
}

/// The person's access to a shared space's knowledge base. Someone outside the space gets "not
/// found", as if it did not exist; a personal space has no knowledge base.
pub async fn access(tx: &mut Tx, workspace_id: Uuid) -> Result<Access, Error> {
    let row: Option<(String, Option<String>)> = sqlx::query_as(
        "SELECT w.kind::text, app_workspace_role(w.id)::text FROM workspaces w WHERE w.id = $1",
    )
    .bind(workspace_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?;
    match row {
        Some((kind, Some(role))) if kind != "personal" => Ok(match role.as_str() {
            "owner" | "admin" => Access::Manage,
            _ => Access::Read,
        }),
        _ => Err(Error::not_found()),
    }
}

async fn manage(tx: &mut Tx, workspace_id: Uuid) -> Result<(), Error> {
    match access(tx, workspace_id).await? {
        Access::Manage => Ok(()),
        Access::Read => Err(Error::new(
            ErrorKind::Forbidden,
            "Only the administrators of this space manage its knowledge base.",
        )),
    }
}

/// The documents of a space's knowledge base, newest first (the latest version of each).
pub async fn list(tx: &mut Tx, workspace_id: Uuid, limit: i64) -> Result<Vec<Source>, Error> {
    access(tx, workspace_id).await?;
    sqlx::query_as::<_, Source>(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM sources s
         WHERE s.workspace_id = $1 AND s.knowledge
           AND NOT EXISTS (SELECT 1 FROM sources n WHERE n.replaces_id = s.id AND n.status = 'indexed')
         ORDER BY s.created_at DESC LIMIT $2"
    )))
    .bind(workspace_id)
    .bind(limit.clamp(1, 500))
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

/// A new document for the knowledge base (administrators of the space only). The same file twice
/// is one document; a new file with the same name is its next version.
pub async fn add(
    tx: &mut Tx,
    scope: Scope,
    workspace_id: Uuid,
    file_name: String,
    title: Option<String>,
    mime: String,
    bytes: Vec<u8>,
) -> Result<Added, Error> {
    manage(tx, workspace_id).await?;
    ingest::add(
        tx,
        scope,
        NewSource {
            workspace_id: Some(workspace_id),
            context_id: None,
            kind: "document".into(),
            title: title.or_else(|| Some(file_name.clone())),
            origin: Some(file_name),
            mime,
            bytes,
            shared: true,
            knowledge: true,
        },
    )
    .await
}

/// Removes a document of the knowledge base with its earlier versions (administrators only).
pub async fn remove(tx: &mut Tx, workspace_id: Uuid, id: Uuid) -> Result<Source, Error> {
    manage(tx, workspace_id).await?;
    let source = sqlx::query_as::<_, Source>(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM sources s WHERE s.id = $1 AND s.workspace_id = $2 AND s.knowledge"
    )))
    .bind(id)
    .bind(workspace_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?
    .ok_or_else(Error::not_found)?;
    // Passages and vectors go with it (cascade and trigger).
    sqlx::query(
        "WITH RECURSIVE chain(id, replaces_id) AS (
             SELECT id, replaces_id FROM sources WHERE id = $1
             UNION SELECT s.id, s.replaces_id FROM sources s JOIN chain c ON s.id = c.replaces_id
         ) DELETE FROM sources WHERE id IN (SELECT id FROM chain) AND knowledge AND workspace_id = $2",
    )
    .bind(id)
    .bind(workspace_id)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(source)
}
