//! Workspaces: shared ones (family, team) are created here, the personal one with the user.
//! Their owners and administrators rename them and choose their icon (ADR-0067).

use bragnan_core::Error;
use bragnan_db::{AuditEntry, Db, Scope, Tx, audit, db_err};
use serde::Serialize;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::avatar::{StoredPicture, check_picture, version};
use crate::validate;

/// The name a personal workspace is created with. While it keeps it, apps show the word in the
/// reader's language instead.
pub const PERSONAL_NAME: &str = "Personal";

/// Symbols a workspace may show (names of Tabler icons, drawn by the web app).
pub const SYMBOLS: [&str; 24] = [
    "home",
    "briefcase",
    "users",
    "heart",
    "star",
    "rocket",
    "book",
    "code",
    "palette",
    "music",
    "camera",
    "plane",
    "leaf",
    "coffee",
    "school",
    "building",
    "flask",
    "chart-bar",
    "bulb",
    "paw",
    "ball-football",
    "tool",
    "shopping-cart",
    "world",
];

/// Colours of a workspace's symbol or letter; each app picks the shades that suit its theme.
pub const COLORS: [&str; 10] = [
    "gray", "red", "orange", "yellow", "green", "teal", "blue", "indigo", "violet", "pink",
];

/// What shows a workspace: its picture, else its symbol, else the first letter of its name; the
/// symbol and the letter take its colour (gray when none was chosen).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Icon {
    /// One of [`SYMBOLS`].
    pub symbol: Option<String>,
    /// One of [`COLORS`].
    pub color: Option<String>,
    /// Where its picture is read; it changes with every new picture.
    pub picture_url: Option<String>,
}

impl Icon {
    pub fn new(
        workspace_id: Uuid,
        symbol: Option<String>,
        color: Option<String>,
        picture_at: Option<OffsetDateTime>,
    ) -> Self {
        Icon {
            symbol,
            color,
            picture_url: picture_at
                .map(|at| format!("/api/v1/workspaces/{workspace_id}/picture?v={}", version(at))),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SharedKind {
    Family,
    Team,
}

pub async fn create_shared(db: &Db, scope: Scope, kind: SharedKind, name: &str) -> Result<Uuid, Error> {
    let name = validate::workspace_name(name)?;
    let id = bragnan_core::ids::new_id();
    let kind_str = match kind {
        SharedKind::Family => "family",
        SharedKind::Team => "team",
    };
    let mut tx = db.scoped(scope).await?;
    sqlx::query("SELECT create_shared_workspace($1, $2::workspace_kind, $3)")
        .bind(id)
        .bind(kind_str)
        .bind(&name)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    audit(
        &mut tx,
        AuditEntry {
            tenant_id: Some(scope.tenant_id),
            actor_type: "user",
            actor_id: Some(scope.user_id),
            target_type: Some("workspace"),
            target_id: Some(id.to_string()),
            metadata: serde_json::json!({ "kind": kind_str }),
            ..AuditEntry::new("workspace.create", "success")
        },
    )
    .await?;
    tx.commit().await.map_err(db_err)?;
    Ok(id)
}

/// The caller's role in a workspace they may change: not found when they are not a member,
/// forbidden when they are not one of its owners or administrators.
async fn managed(tx: &mut Tx, id: Uuid) -> Result<(), Error> {
    let role: Option<String> = sqlx::query_scalar("SELECT app_workspace_role($1)::text")
        .bind(id)
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)?;
    match role.as_deref() {
        Some("owner" | "admin") => Ok(()),
        Some(_) => Err(Error::forbidden()),
        None => Err(Error::not_found()),
    }
}

async fn record(
    tx: &mut Tx,
    scope: Scope,
    id: Uuid,
    action: &str,
    metadata: serde_json::Value,
) -> Result<(), Error> {
    audit(
        tx,
        AuditEntry {
            tenant_id: Some(scope.tenant_id),
            actor_type: "user",
            actor_id: Some(scope.user_id),
            target_type: Some("workspace"),
            target_id: Some(id.to_string()),
            metadata,
            ..AuditEntry::new(action, "success")
        },
    )
    .await
}

/// Fails unless the caller may change the workspace (checked before a picture is decoded).
pub async fn check_managed(db: &Db, scope: Scope, id: Uuid) -> Result<(), Error> {
    let mut tx = db.scoped(scope).await?;
    managed(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)
}

/// Renames a workspace (its owners and administrators).
pub async fn rename(db: &Db, scope: Scope, id: Uuid, name: &str) -> Result<(), Error> {
    let name = validate::workspace_name(name)?;
    let mut tx = db.scoped(scope).await?;
    managed(&mut tx, id).await?;
    sqlx::query("UPDATE workspaces SET name = $2 WHERE id = $1")
        .bind(id)
        .bind(&name)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    record(&mut tx, scope, id, "workspace.rename", serde_json::json!({})).await?;
    tx.commit().await.map_err(db_err)
}

/// Shows a symbol (or the first letter, `None`) in a colour; a picture is deleted.
pub async fn set_icon(
    db: &Db,
    scope: Scope,
    id: Uuid,
    symbol: Option<&str>,
    color: Option<&str>,
) -> Result<(), Error> {
    if symbol.is_some_and(|s| !SYMBOLS.contains(&s)) {
        return Err(Error::field("symbol", "unsupported"));
    }
    if color.is_some_and(|c| !COLORS.contains(&c)) {
        return Err(Error::field("color", "unsupported"));
    }
    let mut tx = db.scoped(scope).await?;
    managed(&mut tx, id).await?;
    sqlx::query("UPDATE workspaces SET icon = $2, icon_color = $3 WHERE id = $1")
        .bind(id)
        .bind(symbol)
        .bind(color)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    sqlx::query("DELETE FROM workspace_pictures WHERE workspace_id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    record(
        &mut tx,
        scope,
        id,
        "workspace.icon",
        serde_json::json!({ "icon": "symbol" }),
    )
    .await?;
    tx.commit().await.map_err(db_err)
}

/// Shows a picture, already checked and re-encoded (`bragnan_files::picture`).
pub async fn set_picture(
    db: &Db,
    scope: Scope,
    id: Uuid,
    content_type: &str,
    bytes: &[u8],
) -> Result<(), Error> {
    check_picture(content_type, bytes)?;
    let mut tx = db.scoped(scope).await?;
    managed(&mut tx, id).await?;
    sqlx::query(
        "INSERT INTO workspace_pictures (workspace_id, tenant_id, content_type, bytes) VALUES ($1, app_tenant(), $2, $3)
         ON CONFLICT (workspace_id) DO UPDATE SET content_type = excluded.content_type, bytes = excluded.bytes,
                                                  updated_at = clock_timestamp()",
    )
    .bind(id)
    .bind(content_type)
    .bind(bytes)
    .execute(&mut *tx)
    .await
    .map_err(db_err)?;
    record(
        &mut tx,
        scope,
        id,
        "workspace.icon",
        serde_json::json!({ "icon": "picture" }),
    )
    .await?;
    tx.commit().await.map_err(db_err)
}

/// A workspace's picture, for its members.
pub async fn picture(db: &Db, scope: Scope, id: Uuid) -> Result<StoredPicture, Error> {
    let mut tx = db.scoped(scope).await?;
    let row: Option<(String, Vec<u8>)> =
        sqlx::query_as("SELECT content_type, bytes FROM workspace_pictures WHERE workspace_id = $1")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    let (content_type, bytes) = row.ok_or_else(Error::not_found)?;
    Ok(StoredPicture { content_type, bytes })
}
