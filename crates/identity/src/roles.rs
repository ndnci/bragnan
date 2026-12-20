//! Roles (ADR-0096): what each person may do on the instance, and what they may spend.
//!
//! Bragnan provides six, which nobody changes; an instance adds its own. The database decides:
//! policies and `app_holds` refuse a role, given or written, that allows more than the role of who
//! is asking, and nobody changes their own.

use bragnan_core::access::{Capabilities, Capability};
use bragnan_core::{Error, ErrorKind};
use bragnan_db::{AuditEntry, Scope, Tx, audit, db_err, sqlx};
use serde::{Deserialize, Serialize};
use sqlx::postgres::PgDatabaseError;
use uuid::Uuid;

/// More than an instance needs; it keeps the list readable.
const MAX_ROLES: i64 = 100;

/// What each person with a role may spend and run. Absent: no limit of their role.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, sqlx::FromRow, utoipa::ToSchema)]
#[schema(as = RoleLimits)]
pub struct Limits {
    /// In millionths of the instance's currency, over `period`.
    pub limit_micros: Option<i64>,
    /// `day`, `week` or `month`.
    pub limit_period: String,
    /// The most one request may cost, its helpers included, in millionths of the currency.
    pub run_micros: Option<i64>,
    /// Requests in progress at once (1 to 50).
    pub runs_at_once: Option<i16>,
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow, utoipa::ToSchema)]
pub struct Role {
    pub id: Uuid,
    /// `owner`, `administrator`, `manager`, `member`, `restricted` or `guest` for a role Bragnan
    /// provides (clients have their names and descriptions in every language); none for a role of
    /// the instance.
    pub key: Option<String>,
    pub name: String,
    pub description: String,
    pub capabilities: Vec<String>,
    #[sqlx(flatten)]
    #[serde(flatten)]
    pub limits: Limits,
    /// How much the assistant does without asking for those who have it (ADR-0097): `careful` or
    /// `free`; none follows the instance, as every provided role does.
    pub autonomy: Option<String>,
    /// How many accounts have it.
    pub people: i64,
    /// The person asking may give it: it allows nothing more than their own.
    pub givable: bool,
    /// The person asking may change or delete it: a role of the instance, not their own, which
    /// allows nothing more than theirs.
    pub changeable: bool,
}

const SELECT: &str = "SELECT r.id, r.key, r.name, r.description, r.capabilities, r.limit_micros,
        r.limit_period::text AS limit_period, r.run_micros, r.runs_at_once, r.autonomy,
        coalesce(p.people, 0) AS people, app_holds(r) AS givable,
        (r.key IS NULL AND r.id <> app_role() AND app_can('roles') AND app_holds(r)) AS changeable
   FROM roles r LEFT JOIN admin_role_people() p ON p.role_id = r.id";

/// The roles of the instance: the provided ones, from the one that allows most, then its own by
/// name. For those who manage people or roles.
pub async fn list(tx: &mut Tx) -> Result<Vec<Role>, Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{SELECT} ORDER BY array_position(
            ARRAY['owner','administrator','manager','member','restricted','guest'], r.key), lower(r.name)"
    )))
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

async fn get(tx: &mut Tx, id: Uuid) -> Result<Role, Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!("{SELECT} WHERE r.id = $1")))
        .bind(id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db_err)?
        .ok_or_else(Error::not_found)
}

/// The role of the person of the transaction.
#[derive(Debug, Clone, Serialize, sqlx::FromRow, utoipa::ToSchema)]
pub struct MyRole {
    pub id: Uuid,
    pub key: Option<String>,
    pub name: String,
    pub description: String,
    pub capabilities: Vec<String>,
    #[sqlx(flatten)]
    #[serde(flatten)]
    pub limits: Limits,
    /// Their assistant acts without asking, except for what always asks on this instance
    /// (ADR-0097).
    pub free: bool,
    /// What they spent and hold in the current period, when their role has a limit for it.
    pub spent_micros: Option<i64>,
}

impl MyRole {
    pub fn capabilities(&self) -> Capabilities {
        Capabilities::read(&self.capabilities)
    }
}

pub async fn mine(tx: &mut Tx) -> Result<MyRole, Error> {
    sqlx::query_as(
        "SELECT id, key, name, description, capabilities, limit_micros, limit_period::text AS limit_period,
                run_micros, runs_at_once, role_is_free(roles) AS free, my_role_spent() AS spent_micros
           FROM roles WHERE id = app_role()",
    )
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?
    .ok_or_else(Error::forbidden)
}

/// What a role of the instance is made of.
#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
#[schema(as = RoleInput)]
pub struct RoleInput {
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub capabilities: Vec<String>,
    #[serde(flatten)]
    pub limits: LimitsInput,
    /// `careful` or `free`; none follows the instance. A role is never freer than the role of who
    /// writes it, unless that one covers what Bragnan may do (`features`).
    #[serde(default)]
    pub autonomy: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize, utoipa::ToSchema)]
#[schema(as = RoleLimitsInput)]
pub struct LimitsInput {
    #[serde(default)]
    pub limit_micros: Option<i64>,
    /// `day`, `week` or `month` (default).
    #[serde(default)]
    pub limit_period: Option<String>,
    #[serde(default)]
    pub run_micros: Option<i64>,
    #[serde(default)]
    pub runs_at_once: Option<i16>,
}

struct Checked {
    name: String,
    description: String,
    capabilities: Vec<&'static str>,
    limits: Limits,
    autonomy: Option<String>,
}

fn check(input: &RoleInput) -> Result<Checked, Error> {
    let name = input.name.trim();
    if name.is_empty() {
        return Err(Error::field("name", "required"));
    }
    if name.chars().count() > 60 {
        return Err(Error::field("name", "too_long"));
    }
    let description = input.description.trim();
    if description.chars().count() > 300 {
        return Err(Error::field("description", "too_long"));
    }
    let mut set = Capabilities::default();
    for c in &input.capabilities {
        match Capability::parse(c) {
            // Owners are made with the provided role only.
            None | Some(Capability::Owners) => return Err(Error::field("capabilities", "invalid")),
            Some(c) => set = set.with(c),
        }
    }
    let l = &input.limits;
    if l.limit_micros.is_some_and(|v| v <= 0) {
        return Err(Error::field("limit_micros", "out_of_range"));
    }
    if l.run_micros.is_some_and(|v| v <= 0) {
        return Err(Error::field("run_micros", "out_of_range"));
    }
    if l.runs_at_once.is_some_and(|v| !(1..=50).contains(&v)) {
        return Err(Error::field("runs_at_once", "out_of_range"));
    }
    let period = l.limit_period.as_deref().unwrap_or("month");
    if !["day", "week", "month"].contains(&period) {
        return Err(Error::field("limit_period", "invalid"));
    }
    let autonomy = input.autonomy.as_deref().filter(|a| !a.is_empty());
    if autonomy.is_some_and(|a| !["careful", "free"].contains(&a)) {
        return Err(Error::field("autonomy", "invalid"));
    }
    Ok(Checked {
        autonomy: autonomy.map(str::to_owned),
        name: name.to_owned(),
        description: description.to_owned(),
        capabilities: set.iter().map(Capability::as_str).collect(),
        limits: Limits {
            limit_micros: l.limit_micros,
            limit_period: period.to_owned(),
            run_micros: l.run_micros,
            runs_at_once: l.runs_at_once,
        },
    })
}

/// A role that allows more than the role of who writes it.
fn above_yours() -> Error {
    let mut e = Error::new(
        ErrorKind::Forbidden,
        "A role cannot allow more than your own role does.",
    );
    e.fields = vec![bragnan_core::error::FieldError {
        field: "capabilities".into(),
        code: "role_above_yours".into(),
    }];
    e
}

fn written(e: sqlx::Error) -> Error {
    match e.as_database_error().and_then(|d| d.code()).as_deref() {
        Some("23505") => Error::field("name", "taken"),
        Some("42501") => above_yours(),
        _ => db_err(e),
    }
}

fn entry(scope: Scope, action: &'static str, id: Uuid, metadata: serde_json::Value) -> AuditEntry<'static> {
    AuditEntry {
        tenant_id: Some(scope.tenant_id),
        actor_type: "user",
        actor_id: Some(scope.user_id),
        target_type: Some("role"),
        target_id: Some(id.to_string()),
        metadata,
        ..AuditEntry::new(action, "success")
    }
}

pub async fn create(tx: &mut Tx, scope: Scope, input: &RoleInput) -> Result<Role, Error> {
    let c = check(input)?;
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM roles")
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)?;
    if count >= MAX_ROLES {
        return Err(Error::field("name", "too_many"));
    }
    let id = bragnan_core::ids::new_id();
    sqlx::query(
        "INSERT INTO roles (id, tenant_id, name, description, capabilities, limit_micros, limit_period,
                            run_micros, runs_at_once, autonomy)
         VALUES ($1, $2, $3, $4, $5, $6, $7::budget_period, $8, $9, $10)",
    )
    .bind(id)
    .bind(scope.tenant_id)
    .bind(&c.name)
    .bind(&c.description)
    .bind(&c.capabilities)
    .bind(c.limits.limit_micros)
    .bind(&c.limits.limit_period)
    .bind(c.limits.run_micros)
    .bind(c.limits.runs_at_once)
    .bind(&c.autonomy)
    .execute(&mut **tx)
    .await
    .map_err(written)?;
    audit(
        tx,
        entry(
            scope,
            "admin.role.created",
            id,
            serde_json::json!({ "count": c.capabilities.len(), "autonomy": c.autonomy }),
        ),
    )
    .await?;
    get(tx, id).await
}

/// Why a role that can be read cannot be changed by the person asking.
fn locked(r: &Role) -> Error {
    if r.key.is_some() {
        let mut e = Error::new(ErrorKind::Conflict, "This role comes with Bragnan: duplicate it.");
        e.fields = vec![bragnan_core::error::FieldError {
            field: "role".into(),
            code: "provided".into(),
        }];
        return e;
    }
    above_yours()
}

pub async fn update(tx: &mut Tx, scope: Scope, id: Uuid, input: &RoleInput) -> Result<Role, Error> {
    let before = get(tx, id).await?;
    if !before.changeable {
        return Err(locked(&before));
    }
    let c = check(input)?;
    let n = sqlx::query(
        "UPDATE roles SET name = $2, description = $3, capabilities = $4, limit_micros = $5,
                limit_period = $6::budget_period, run_micros = $7, runs_at_once = $8, autonomy = $9,
                updated_at = now()
          WHERE id = $1",
    )
    .bind(id)
    .bind(&c.name)
    .bind(&c.description)
    .bind(&c.capabilities)
    .bind(c.limits.limit_micros)
    .bind(&c.limits.limit_period)
    .bind(c.limits.run_micros)
    .bind(c.limits.runs_at_once)
    .bind(&c.autonomy)
    .execute(&mut **tx)
    .await
    .map_err(written)?
    .rows_affected();
    if n == 0 {
        return Err(above_yours());
    }
    let was = Capabilities::read(&before.capabilities);
    let now: Capabilities = c
        .capabilities
        .iter()
        .filter_map(|n| Capability::parse(n))
        .collect();
    let gained = now.iter().filter(|c| !was.has(*c)).count();
    let lost = was.iter().filter(|c| !now.has(*c)).count();
    audit(
        tx,
        entry(
            scope,
            "admin.role.changed",
            id,
            serde_json::json!({ "gained": gained, "lost": lost, "autonomy": c.autonomy }),
        ),
    )
    .await?;
    get(tx, id).await
}

pub async fn delete(tx: &mut Tx, scope: Scope, id: Uuid) -> Result<(), Error> {
    let role = get(tx, id).await?;
    if !role.changeable {
        return Err(locked(&role));
    }
    sqlx::query("DELETE FROM roles WHERE id = $1")
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(
            |e| match e.as_database_error().and_then(|d| d.code()).as_deref() {
                Some("23503") => {
                    let mut e = Error::new(
                        ErrorKind::Conflict,
                        "Someone has this role, or an open invitation gives it.",
                    );
                    e.fields = vec![bragnan_core::error::FieldError {
                        field: "role".into(),
                        code: "in_use".into(),
                    }];
                    e
                }
                _ => db_err(e),
            },
        )?;
    audit(tx, entry(scope, "admin.role.deleted", id, serde_json::json!({}))).await
}

/// What a function that changes an account refused, as a field the app can explain.
pub(crate) fn refused(e: sqlx::Error) -> Error {
    if let sqlx::Error::Database(d) = &e {
        let detail = d
            .try_downcast_ref::<PgDatabaseError>()
            .and_then(PgDatabaseError::detail);
        match (d.code().as_deref(), detail) {
            (Some("P0002"), _) => return Error::not_found(),
            (Some("22023"), Some(code @ ("self" | "above_you"))) => return Error::field("user_id", code),
            (Some("22023"), Some("no_role")) => return Error::field("role_id", "invalid"),
            (Some("22023"), Some("role_above_yours")) => return Error::field("role_id", "role_above_yours"),
            _ => {}
        }
    }
    db_err(e)
}

/// Gives `user` the role `role`: neither may allow more than the caller's.
pub async fn give(tx: &mut Tx, scope: Scope, user: Uuid, role: Uuid) -> Result<(), Error> {
    sqlx::query("SELECT admin_set_user_role($1, $2)")
        .bind(user)
        .bind(role)
        .execute(&mut **tx)
        .await
        .map_err(refused)?;
    let what: String = sqlx::query_scalar("SELECT coalesce(key, 'custom') FROM roles WHERE id = $1")
        .bind(role)
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)?;
    audit(
        tx,
        AuditEntry {
            tenant_id: Some(scope.tenant_id),
            actor_type: "user",
            actor_id: Some(scope.user_id),
            target_type: Some("user"),
            target_id: Some(user.to_string()),
            metadata: serde_json::json!({ "role": what, "role_id": role }),
            ..AuditEntry::new("admin.user.role_changed", "success")
        },
    )
    .await
}
