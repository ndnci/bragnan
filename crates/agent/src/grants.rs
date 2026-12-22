//! What the person allowed beyond one call, by answering an approval (ADR-0117).
//!
//! A grant is about a kind of request: opening addresses nobody gave (whatever the site and the tool), or
//! one tool, whatever makes it ask. It never touches the person's rules: when a time ends, what they had
//! chosen applies again. "Always" writes a rule as well (`tool_policies`), which Permissions shows on the
//! tool. Critical calls never look here.

use bragnan_core::Error;
use bragnan_core::ids::new_id;
use bragnan_db::{Scope, Tx, db_err, sqlx};
use time::OffsetDateTime;
use uuid::Uuid;

const ADDRESSES: &str = "addresses";
const TOOL: &str = "tool:";

/// What requests have in common.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kind {
    /// Opening an address that nobody gave.
    Addresses,
    /// Any call of this tool.
    Tool(String),
}

impl Kind {
    fn key(&self) -> String {
        match self {
            Kind::Addresses => ADDRESSES.into(),
            Kind::Tool(name) => format!("{TOOL}{name}"),
        }
    }

    fn parse(key: &str) -> Self {
        match key.strip_prefix(TOOL) {
            Some(name) => Kind::Tool(name.into()),
            None => Kind::Addresses,
        }
    }
}

/// How far a grant goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reach {
    /// The request with this root, and its helpers.
    Request(Uuid),
    /// Every request, until then or until it is taken back.
    Everywhere(Option<OffsetDateTime>),
}

/// A grant that outlives its request, as Permissions lists it.
#[derive(Debug, Clone)]
pub struct Lasting {
    pub id: Uuid,
    pub kind: Kind,
    pub expires_at: Option<OffsetDateTime>,
}

const ACTIVE: &str = "revoked_at IS NULL AND (expires_at IS NULL OR expires_at > now())";

pub async fn give(tx: &mut Tx, scope: Scope, kind: &Kind, reach: Reach) -> Result<(), Error> {
    let (root, expires_at) = match reach {
        Reach::Request(root) => (Some(root), None),
        Reach::Everywhere(expires_at) => {
            // One at a time: the last answer counts.
            take_back(tx, kind).await?;
            (None, expires_at)
        }
    };
    sqlx::query(
        "INSERT INTO approval_grants (id, tenant_id, user_id, kind, root_run_id, expires_at)
         VALUES ($1, $2, $3, $4, $5, $6)",
    )
    .bind(new_id())
    .bind(scope.tenant_id)
    .bind(scope.user_id)
    .bind(kind.key())
    .bind(root)
    .bind(expires_at)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(())
}

/// Whether the person allowed this kind for the request rooted at `root`, or for all of them.
pub async fn covers(tx: &mut Tx, root: Uuid, kind: &Kind) -> Result<bool, Error> {
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT EXISTS (SELECT 1 FROM approval_grants
                         WHERE kind = $1 AND (root_run_id IS NULL OR root_run_id = $2) AND {ACTIVE})"
    )))
    .bind(kind.key())
    .bind(root)
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)
}

pub async fn lasting(tx: &mut Tx) -> Result<Vec<Lasting>, Error> {
    let rows: Vec<(Uuid, String, Option<OffsetDateTime>)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT id, kind, expires_at FROM approval_grants
          WHERE root_run_id IS NULL AND {ACTIVE} ORDER BY kind"
    )))
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(rows
        .into_iter()
        .map(|(id, kind, expires_at)| Lasting {
            id,
            kind: Kind::parse(&kind),
            expires_at,
        })
        .collect())
}

/// Takes back what was allowed beyond a request for this kind.
pub async fn take_back(tx: &mut Tx, kind: &Kind) -> Result<(), Error> {
    sqlx::query(
        "UPDATE approval_grants SET revoked_at = now()
          WHERE kind = $1 AND root_run_id IS NULL AND revoked_at IS NULL",
    )
    .bind(kind.key())
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(())
}

/// Takes one back by its id.
pub async fn revoke(tx: &mut Tx, id: Uuid) -> Result<(), Error> {
    let gone = sqlx::query(
        "UPDATE approval_grants SET revoked_at = now()
          WHERE id = $1 AND root_run_id IS NULL AND revoked_at IS NULL",
    )
    .bind(id)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?
    .rows_affected();
    if gone == 0 {
        return Err(Error::not_found());
    }
    Ok(())
}
