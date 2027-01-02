//! Who else may open a home: people, and whole shared spaces, each with what they may do there.

use bragnan_core::error::{Error, ErrorKind, FieldError};
use bragnan_db::{Tx, db_err, sqlx};
use bragnan_identity::avatar;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{Role, at_least, full, role};

/// People and spaces of one home.
const MAX_SHARES: i64 = 100;

/// What shows somebody: their picture, else a drawn avatar, else their initials (neither set).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, ToSchema)]
#[schema(as = PersonLook)]
pub struct Look {
    pub drawn: Option<String>,
    pub picture_url: Option<String>,
}

/// Somebody, or a space, who may open a home.
#[derive(Debug, Clone, Serialize, ToSchema)]
#[schema(as = HomeShare)]
pub struct Share {
    pub id: Uuid,
    /// One of the two.
    pub user_id: Option<Uuid>,
    pub workspace_id: Option<Uuid>,
    pub name: String,
    /// Of a person.
    pub avatar: Option<Look>,
    pub role: Role,
}

/// Who can still be let in.
#[derive(Debug, Clone, Serialize, ToSchema)]
#[schema(as = HomeShareCandidate)]
pub struct Candidate {
    pub user_id: Option<Uuid>,
    pub workspace_id: Option<Uuid>,
    pub name: String,
    /// Of a person.
    pub avatar: Option<Look>,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
#[schema(as = HomeShares)]
pub struct Shares {
    pub shares: Vec<Share>,
    /// The shared spaces of the caller, then the people of those spaces.
    pub candidates: Vec<Candidate>,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
#[schema(as = HomeShareRequest)]
pub struct ShareRequest {
    /// One of the two.
    #[serde(default)]
    pub user_id: Option<Uuid>,
    #[serde(default)]
    pub workspace_id: Option<Uuid>,
    /// `see`, `command` or `manage`.
    pub role: Role,
}

/// A share as it is kept: itself, the person or the space, its name and its role.
type Kept = (Uuid, Option<Uuid>, Option<Uuid>, String, String);

pub async fn shares(tx: &mut Tx, home: Uuid) -> Result<Shares, Error> {
    at_least(tx, home, Role::Manage).await?;
    let rows: Vec<Kept> = sqlx::query_as(
        "SELECT s.id, s.user_id, s.workspace_id, coalesce(u.display_name, w.name, '') AS name, s.role
         FROM home_shares s
         LEFT JOIN users u ON u.id = s.user_id
         LEFT JOIN workspaces w ON w.id = s.workspace_id
         WHERE s.home_id = $1
         ORDER BY s.workspace_id IS NULL, name, s.id",
    )
    .bind(home)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    let found: Vec<(Option<Uuid>, Option<Uuid>, String)> = sqlx::query_as(
        "SELECT * FROM (
             SELECT NULL::uuid AS user_id, w.id AS workspace_id, w.name FROM workspaces w
             WHERE w.kind <> 'personal' AND w.id = ANY (app_workspaces())
               AND NOT EXISTS (SELECT 1 FROM home_shares s WHERE s.home_id = $1 AND s.workspace_id = w.id)
             UNION ALL
             SELECT u.id, NULL::uuid, u.display_name FROM users u
             WHERE u.id <> app_user() AND u.disabled_at IS NULL
               AND u.id <> (SELECT h.user_id FROM homes h WHERE h.id = $1)
               AND EXISTS (SELECT 1 FROM memberships m WHERE m.user_id = u.id AND m.workspace_id = ANY (app_workspaces()))
               AND NOT EXISTS (SELECT 1 FROM home_shares s WHERE s.home_id = $1 AND s.user_id = u.id)
         ) c
         ORDER BY workspace_id IS NULL, name",
    )
    .bind(home)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    let people = rows.iter().filter_map(|r| r.1);
    let people: Vec<Uuid> = people.chain(found.iter().filter_map(|c| c.0)).collect();
    let mut looks = avatar::of_users(tx, &people).await?;
    let mut look = |user: Option<Uuid>| {
        user.map(|u| {
            looks.remove(&u).map_or_else(Look::default, |a| Look {
                drawn: a.drawn,
                picture_url: a.picture_url,
            })
        })
    };
    let shares = rows
        .into_iter()
        .filter_map(|(id, user_id, workspace_id, name, role)| {
            Some(Share {
                id,
                user_id,
                workspace_id,
                name,
                avatar: look(user_id),
                role: Role::read(&role)?,
            })
        })
        .collect();
    let candidates = found
        .into_iter()
        .map(|(user_id, workspace_id, name)| Candidate {
            user_id,
            workspace_id,
            name,
            avatar: look(user_id),
        })
        .collect();
    Ok(Shares { shares, candidates })
}

/// Lets somebody in, or changes what they may do. Only the owner of the home makes somebody manage it, or no longer.
pub async fn share(tx: &mut Tx, home: Uuid, req: &ShareRequest) -> Result<Uuid, Error> {
    let mine = at_least(tx, home, Role::Manage).await?;
    if req.role == Role::Own {
        return Err(Error::field("role", "invalid"));
    }
    if req.role == Role::Manage {
        at_least(tx, home, Role::Own).await?;
    }
    let near: bool = match (req.user_id, req.workspace_id) {
        (Some(user), None) => sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM memberships m JOIN users u ON u.id = m.user_id
                            WHERE m.user_id = $1 AND m.user_id <> app_user() AND u.disabled_at IS NULL
                              AND m.workspace_id = ANY (app_workspaces())
                              AND m.user_id <> (SELECT h.user_id FROM homes h WHERE h.id = $2))",
        )
        .bind(user)
        .bind(home),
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
    if !near {
        return Err(Error::field("with", "invalid"));
    }
    let known: Option<(Uuid, String)> = sqlx::query_as(
        "SELECT id, role FROM home_shares
         WHERE home_id = $1 AND user_id IS NOT DISTINCT FROM $2 AND workspace_id IS NOT DISTINCT FROM $3",
    )
    .bind(home)
    .bind(req.user_id)
    .bind(req.workspace_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?;
    if let Some((id, was)) = known {
        if Role::read(&was) == Some(Role::Manage) && mine != Role::Own {
            at_least(tx, home, Role::Own).await?;
        }
        sqlx::query("UPDATE home_shares SET role = $2 WHERE id = $1")
            .bind(id)
            .bind(req.role.as_str())
            .execute(&mut **tx)
            .await
            .map_err(db_err)?;
        return Ok(id);
    }
    let many: i64 = sqlx::query_scalar("SELECT count(*) FROM home_shares WHERE home_id = $1")
        .bind(home)
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)?;
    if many >= MAX_SHARES {
        return Err(full("with", "This home is open to as many people as it can be."));
    }
    sqlx::query_scalar(
        "INSERT INTO home_shares (home_id, tenant_id, owner_id, user_id, workspace_id, role)
         SELECT h.id, h.tenant_id, h.user_id, $2, $3, $4 FROM homes h WHERE h.id = $1
         RETURNING id",
    )
    .bind(home)
    .bind(req.user_id)
    .bind(req.workspace_id)
    .bind(req.role.as_str())
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)
}

/// They no longer open it.
pub async fn stop(tx: &mut Tx, home: Uuid, share: Uuid) -> Result<(), Error> {
    at_least(tx, home, Role::Manage).await?;
    let role: Option<String> =
        sqlx::query_scalar("SELECT role FROM home_shares WHERE id = $1 AND home_id = $2")
            .bind(share)
            .bind(home)
            .fetch_optional(&mut **tx)
            .await
            .map_err(db_err)?;
    if Role::read(&role.ok_or_else(Error::not_found)?) == Some(Role::Manage) {
        at_least(tx, home, Role::Own).await?;
    }
    sqlx::query("DELETE FROM home_shares WHERE id = $1")
        .bind(share)
        .execute(&mut **tx)
        .await
        .map(drop)
        .map_err(db_err)
}

/// The caller no longer wants a home somebody let them in. One open to a whole space stays: it is for everybody there.
pub async fn leave(tx: &mut Tx, home: Uuid) -> Result<(), Error> {
    let gone = sqlx::query("DELETE FROM home_shares WHERE home_id = $1 AND user_id = app_user()")
        .bind(home)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    if gone.rows_affected() > 0 {
        return Ok(());
    }
    let why = if role(tx, home).await? == Role::Own {
        ("yours", "This home is yours: delete it instead.")
    } else {
        ("of_a_space", "This home is open to a whole space.")
    };
    Err(Error {
        fields: vec![FieldError {
            field: "home".into(),
            code: why.0.into(),
        }],
        ..Error::new(ErrorKind::Conflict, why.1)
    })
}
