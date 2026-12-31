//! Pages shown to people and to shared spaces of the instance (ADR-0270).
//!
//! What is shared is the page: how it is arranged, and the words written on it. A widget that shows what somebody has, such
//! as their tasks or their emails, shows each person their own. A table, an app or a picture shows where the person who looks
//! may open it too.

use bragnan_core::error::{Error, ErrorKind, FieldError};
use bragnan_db::{Tx, db_err, sqlx};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

/// People and spaces of one page.
const MAX_SHARES: i64 = 100;

/// Somebody, or a space, a page is shared with.
#[derive(Debug, Clone, Serialize, sqlx::FromRow, ToSchema)]
#[schema(as = PageShare)]
pub struct Share {
    pub id: Uuid,
    /// One of the two.
    pub user_id: Option<Uuid>,
    pub workspace_id: Option<Uuid>,
    pub name: String,
    /// They may change the page, and not only see it.
    pub can_change: bool,
}

/// Who a page can still be shared with.
#[derive(Debug, Clone, Serialize, sqlx::FromRow, ToSchema)]
#[schema(as = PageShareCandidate)]
pub struct Candidate {
    pub user_id: Option<Uuid>,
    pub workspace_id: Option<Uuid>,
    pub name: String,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
#[schema(as = PageShares)]
pub struct Shares {
    pub shares: Vec<Share>,
    /// The shared spaces of the owner, then the people of those spaces.
    pub candidates: Vec<Candidate>,
}

#[derive(Debug, Clone, Default, Deserialize, ToSchema)]
#[schema(as = PageShareRequest)]
pub struct ShareRequest {
    /// One of the two.
    pub user_id: Option<Uuid>,
    pub workspace_id: Option<Uuid>,
    #[serde(default)]
    pub can_change: bool,
}

/// Only its owner decides who sees a page.
pub(crate) async fn owned(tx: &mut Tx, page: Uuid) -> Result<(), Error> {
    let access: Option<String> = sqlx::query_scalar("SELECT app_page_access($1)")
        .bind(page)
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)?;
    match access.as_deref() {
        Some("own") => Ok(()),
        Some(_) => Err(Error::new(
            ErrorKind::Forbidden,
            "Only the person who made this page can share it.",
        )),
        None => Err(Error::not_found()),
    }
}

pub async fn list(tx: &mut Tx, page: Uuid) -> Result<Shares, Error> {
    owned(tx, page).await?;
    let shares = sqlx::query_as(
        "SELECT s.id, s.user_id, s.workspace_id, coalesce(u.display_name, w.name, '') AS name, s.can_change
         FROM page_shares s
         LEFT JOIN users u ON u.id = s.user_id
         LEFT JOIN workspaces w ON w.id = s.workspace_id
         WHERE s.page_id = $1
         ORDER BY s.workspace_id IS NULL, name, s.id",
    )
    .bind(page)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    let candidates = sqlx::query_as(
        "SELECT * FROM (
             SELECT NULL::uuid AS user_id, w.id AS workspace_id, w.name FROM workspaces w
             WHERE w.kind <> 'personal' AND w.id = ANY (app_workspaces())
               AND NOT EXISTS (SELECT 1 FROM page_shares s WHERE s.page_id = $1 AND s.workspace_id = w.id)
             UNION ALL
             SELECT u.id, NULL::uuid, u.display_name FROM users u
             WHERE u.id <> app_user() AND u.disabled_at IS NULL
               AND EXISTS (SELECT 1 FROM memberships m WHERE m.user_id = u.id AND m.workspace_id = ANY (app_workspaces()))
               AND NOT EXISTS (SELECT 1 FROM page_shares s WHERE s.page_id = $1 AND s.user_id = u.id)
         ) c
         ORDER BY workspace_id IS NULL, name",
    )
    .bind(page)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(Shares { shares, candidates })
}

/// Shares a page, or changes what they may do with it.
pub async fn put(tx: &mut Tx, page: Uuid, req: &ShareRequest) -> Result<Uuid, Error> {
    owned(tx, page).await?;
    let there: bool = match (req.user_id, req.workspace_id) {
        (Some(user), None) => sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM memberships m JOIN users u ON u.id = m.user_id
                            WHERE m.user_id = $1 AND m.user_id <> app_user() AND u.disabled_at IS NULL
                              AND m.workspace_id = ANY (app_workspaces()))",
        )
        .bind(user),
        (None, Some(space)) => sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM workspaces
                            WHERE id = $1 AND kind <> 'personal' AND id = ANY (app_workspaces()))",
        )
        .bind(space),
        _ => return Err(Error::field("with", "required")),
    }
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)?;
    if !there {
        return Err(Error::field("with", "invalid"));
    }
    let known: Option<Uuid> = sqlx::query_scalar(
        "UPDATE page_shares SET can_change = $4
         WHERE page_id = $1 AND user_id IS NOT DISTINCT FROM $2 AND workspace_id IS NOT DISTINCT FROM $3 RETURNING id",
    )
    .bind(page)
    .bind(req.user_id)
    .bind(req.workspace_id)
    .bind(req.can_change)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?;
    if let Some(id) = known {
        return Ok(id);
    }
    let many: i64 = sqlx::query_scalar("SELECT count(*) FROM page_shares WHERE page_id = $1")
        .bind(page)
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)?;
    if many >= MAX_SHARES {
        return Err(Error {
            fields: vec![FieldError {
                field: "with".into(),
                code: "too_many".into(),
            }],
            ..Error::new(
                ErrorKind::Conflict,
                "This page is shared with as many people as it can be.",
            )
        });
    }
    sqlx::query_scalar(
        "INSERT INTO page_shares (page_id, tenant_id, owner_id, user_id, workspace_id, can_change)
         VALUES ($1, app_tenant(), app_user(), $2, $3, $4)
         RETURNING id",
    )
    .bind(page)
    .bind(req.user_id)
    .bind(req.workspace_id)
    .bind(req.can_change)
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)
}

/// Stops sharing it with them.
pub async fn stop(tx: &mut Tx, page: Uuid, share: Uuid) -> Result<(), Error> {
    owned(tx, page).await?;
    let gone = sqlx::query("DELETE FROM page_shares WHERE id = $1 AND page_id = $2")
        .bind(share)
        .bind(page)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    if gone.rows_affected() == 0 {
        return Err(Error::not_found());
    }
    Ok(())
}

/// The caller no longer wants a page somebody shared with them. One shared with a whole space stays: it is for everybody there.
pub async fn leave(tx: &mut Tx, page: Uuid) -> Result<(), Error> {
    let gone = sqlx::query("DELETE FROM page_shares WHERE page_id = $1 AND user_id = app_user()")
        .bind(page)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    if gone.rows_affected() > 0 {
        return Ok(());
    }
    // Not theirs to leave, or not there at all.
    crate::get(tx, page).await?;
    Err(Error {
        fields: vec![FieldError {
            field: "page".into(),
            code: "of_a_space".into(),
        }],
        ..Error::new(ErrorKind::Conflict, "This page is shared with a whole space.")
    })
}
