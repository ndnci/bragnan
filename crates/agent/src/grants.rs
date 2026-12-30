//! What the person allowed beyond one call, by answering an approval (ADR-0117).
//!
//! A grant is about a kind of request: opening addresses nobody gave (whatever the site and the tool), or
//! one tool, whatever makes it ask. It never touches the person's rules: when a time ends, what they had
//! chosen applies again. "Always" writes a rule as well (`tool_policies`), which Permissions shows on the
//! tool. Critical calls never look here, except those of a service the person connected (ADR-0225): these
//! are allowed by themselves, or with everything of their service, and never write a rule.
//!
//! A grant can also be about a doubt: no second look before a tool that runs without asking (ADR-0195). It
//! allows nothing that the rules do not.
//!
//! What an automation asks can be allowed in all its runs, or in every automation, and nowhere else (ADR-0268): each run is
//! another request, which "until this request ends" does not cover.
//!
//! "Everything" is for one request or a time, never for good: that is the autonomy of the instance (ADR-0097).

use bragnan_core::Error;
use bragnan_core::ids::new_id;
use bragnan_db::{Scope, Tx, db_err, sqlx};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::tools::Service;

const ADDRESSES: &str = "addresses";
const TOOL: &str = "tool:";
const SERVICE: &str = "service:";
const DOUBT: &str = "doubt:";
const EVERYTHING: &str = "everything";

/// What requests have in common.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kind {
    /// Opening an address that nobody gave.
    Addresses,
    /// Any call of this tool.
    Tool(String),
    /// Any call of any tool of this connected service.
    Service(Uuid),
    /// No second look before a call of this tool.
    Doubt(String),
    /// Whatever could be allowed one by one, and no second look.
    Everything,
}

impl Kind {
    fn key(&self) -> String {
        match self {
            Kind::Addresses => ADDRESSES.into(),
            Kind::Tool(name) => format!("{TOOL}{name}"),
            Kind::Service(id) => format!("{SERVICE}{id}"),
            Kind::Doubt(name) => format!("{DOUBT}{name}"),
            Kind::Everything => EVERYTHING.into(),
        }
    }

    fn parse(key: &str) -> Self {
        if let Some(id) = key.strip_prefix(SERVICE).and_then(|id| id.parse().ok()) {
            return Kind::Service(id);
        }
        if key == EVERYTHING {
            return Kind::Everything;
        }
        if let Some(name) = key.strip_prefix(DOUBT) {
            return Kind::Doubt(name.into());
        }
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
    /// Every run of this automation, until it is taken back (ADR-0268).
    Automation(Uuid),
    /// Every run of every automation, those to come included, until it is taken back.
    Automations,
    /// Every request, until then or until it is taken back.
    Everywhere(Option<OffsetDateTime>),
}

/// A grant that outlives its request, as Permissions lists it.
#[derive(Debug, Clone)]
pub struct Lasting {
    pub id: Uuid,
    pub kind: Kind,
    /// The title of the tool as it was when it was allowed; the name of the service now, for [`Kind::Service`].
    pub title: Option<String>,
    /// The name of the only automation it is for.
    pub automation: Option<String>,
    /// It is for every automation, and not for the person's own requests.
    pub automations: bool,
    pub expires_at: Option<OffsetDateTime>,
}

const ACTIVE: &str = "revoked_at IS NULL AND (expires_at IS NULL OR expires_at > now())";

/// Whether a grant is for the request rooted at `$2`: for this one alone, for all of them, or, when an automation started
/// it, for that one or for all automations.
const FOR_ROOT: &str =
    "((automation_id IS NULL AND NOT automations AND (root_run_id IS NULL OR root_run_id = $2))
      OR EXISTS (SELECT 1 FROM runs r
                  WHERE r.id = $2 AND r.automation_id IS NOT NULL
                    AND (approval_grants.automations OR approval_grants.automation_id = r.automation_id)))";

pub async fn give(
    tx: &mut Tx,
    scope: Scope,
    kind: &Kind,
    title: Option<&str>,
    reach: Reach,
) -> Result<(), Error> {
    // One at a time beyond a request: the last answer counts.
    let (root, automation, expires_at) = match reach {
        Reach::Request(root) => (Some(root), None, None),
        Reach::Automation(id) => {
            end(tx, kind, "automation_id = $2", Some(id)).await?;
            (None, Some(id), None)
        }
        // Those of one automation are in it.
        Reach::Automations => {
            end(
                tx,
                kind,
                "$2::uuid IS NULL AND (automations OR automation_id IS NOT NULL)",
                None,
            )
            .await?;
            (None, None, None)
        }
        Reach::Everywhere(expires_at) => {
            end(
                tx,
                kind,
                "$2::uuid IS NULL AND NOT automations AND automation_id IS NULL",
                None,
            )
            .await?;
            (None, None, expires_at)
        }
    };
    sqlx::query(
        "INSERT INTO approval_grants (id, tenant_id, user_id, kind, root_run_id, expires_at, title, automation_id, automations)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
    )
    .bind(new_id())
    .bind(scope.tenant_id)
    .bind(scope.user_id)
    .bind(kind.key())
    .bind(root)
    .bind(expires_at)
    .bind(title)
    .bind(automation)
    .bind(reach == Reach::Automations)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(())
}

/// Whether the person allowed this kind for the request rooted at `root`, for its automation, or for all of them.
pub async fn covers(tx: &mut Tx, root: Uuid, kind: &Kind) -> Result<bool, Error> {
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT EXISTS (SELECT 1 FROM approval_grants
                         WHERE kind = $1 AND {FOR_ROOT} AND {ACTIVE})"
    )))
    .bind(kind.key())
    .bind(root)
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)
}

/// Whether the person allowed everything of this service for the request rooted at `root`, for its automation, or for
/// all of them.
/// "Always" leaves out what the service says destroys something: that is allowed by itself.
pub async fn covers_service(tx: &mut Tx, root: Uuid, service: &Service) -> Result<bool, Error> {
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT EXISTS (SELECT 1 FROM approval_grants
                         WHERE kind = $1 AND {FOR_ROOT} AND {ACTIVE}
                           AND (root_run_id IS NOT NULL OR expires_at IS NOT NULL OR NOT $3))"
    )))
    .bind(Kind::Service(service.id).key())
    .bind(root)
    .bind(service.destroys)
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)
}

pub async fn lasting(tx: &mut Tx) -> Result<Vec<Lasting>, Error> {
    type Row = (
        Uuid,
        String,
        Option<OffsetDateTime>,
        Option<String>,
        Option<String>,
        bool,
    );
    let rows: Vec<Row> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT g.id, g.kind, g.expires_at,
                coalesce((SELECT s.name FROM mcp_servers s WHERE g.kind = 'service:' || s.id::text), g.title),
                (SELECT a.name FROM automations a WHERE a.id = g.automation_id),
                g.automations
           FROM approval_grants g WHERE g.root_run_id IS NULL AND {ACTIVE}
          ORDER BY g.kind, g.created_at"
    )))
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(rows
        .into_iter()
        .map(|(id, kind, expires_at, title, automation, automations)| Lasting {
            id,
            kind: Kind::parse(&kind),
            title,
            automation,
            automations,
            expires_at,
        })
        .collect())
}

/// Ends what was allowed for this kind beyond a request. `which` says where; it may name the automation, `$2`.
async fn end(tx: &mut Tx, kind: &Kind, which: &'static str, automation: Option<Uuid>) -> Result<(), Error> {
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "UPDATE approval_grants SET revoked_at = now()
          WHERE kind = $1 AND root_run_id IS NULL AND ({which}) AND revoked_at IS NULL"
    )))
    .bind(kind.key())
    .bind(automation)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(())
}

/// Takes back what was allowed beyond a request for this kind, in the automations too.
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
