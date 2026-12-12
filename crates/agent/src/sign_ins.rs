//! Sign-ins an automation may use without asking (ADR-0043).
//!
//! The person gives one on screen: this automation may use this saved login on this site. In a
//! run started by that automation, two calls then go through without an approval:
//! `find_credentials` for the browser on that site, and `browser_act` filling that login from a
//! handle given for that site. Every other call asks as before, and no tool creates or changes a
//! sign-in: what the model writes never widens its own scope (ADR-0009).

use bragnan_core::error::Error;
use bragnan_db::{AuditEntry, Scope, Tx, audit, db_err, sqlx};
use bragnan_vault::{broker, items};
use serde::Serialize;
use serde_json::{Value, json};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::tools::{browser, credentials};

/// Sign-ins one automation may hold.
pub const MAX_PER_AUTOMATION: i64 = 20;

/// A saved login an automation may use on a site.
#[derive(Debug, Clone, Serialize, sqlx::FromRow, utoipa::ToSchema)]
#[schema(as = AutomationSignIn)]
pub struct SignIn {
    pub id: Uuid,
    pub automation_id: Uuid,
    pub secret_id: Uuid,
    /// The saved login's name.
    pub name: String,
    /// Where it may be used: this host and its subdomains.
    pub site: String,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

const LIST: &str = "SELECT g.id, g.automation_id, g.secret_id, s.name, g.site, g.created_at
     FROM automation_sign_ins g JOIN secrets s ON s.id = g.secret_id
     WHERE g.automation_id = $1 ORDER BY g.created_at";

const ONE: &str = "SELECT g.id, g.automation_id, g.secret_id, s.name, g.site, g.created_at
     FROM automation_sign_ins g JOIN secrets s ON s.id = g.secret_id
     WHERE g.automation_id = $1 AND g.secret_id = $2 AND g.site = $3";

const COUNT: &str = "SELECT count(*) FROM automation_sign_ins WHERE automation_id = $1";

const GRANTED: &str = "SELECT secret_id, site FROM automation_sign_ins WHERE automation_id = $1";

fn entry(scope: Scope, action: &str, automation_id: Uuid, metadata: Value) -> AuditEntry<'_> {
    AuditEntry {
        tenant_id: Some(scope.tenant_id),
        actor_type: "user",
        actor_id: Some(scope.user_id),
        action,
        target_type: Some("automation"),
        target_id: Some(automation_id.to_string()),
        outcome: "success",
        ip: None,
        request_id: None,
        metadata,
    }
}

/// The sign-ins of one of the caller's automations.
pub async fn list(tx: &mut Tx, automation_id: Uuid) -> Result<Vec<SignIn>, Error> {
    bragnan_automations::get(tx, automation_id).await?;
    sqlx::query_as(LIST)
        .bind(automation_id)
        .fetch_all(&mut **tx)
        .await
        .map_err(db_err)
}

/// Lets one of the caller's automations use a saved login on `site`, which must be the login's
/// own site (its saved address or a subdomain of it), as `find_credentials` requires for the
/// browser.
pub async fn add(
    tx: &mut Tx,
    scope: Scope,
    automation_id: Uuid,
    secret_id: Uuid,
    site: &str,
) -> Result<SignIn, Error> {
    bragnan_automations::get(tx, automation_id).await?;
    let item = items::get(tx, secret_id).await?;
    if item.meta.kind != "login" {
        return Err(Error::field("secret_id", "login_required"));
    }
    let site = credentials::host_of(site)
        .ok_or_else(|| Error::field("site", "invalid"))?;
    let saved = item
        .meta
        .metadata
        .get("url")
        .and_then(Value::as_str)
        .and_then(credentials::host_of);
    let own_site = |h: &str| broker::host_matches(h, &site) || broker::host_matches(&site, h);
    if !saved.as_deref().is_some_and(own_site) {
        return Err(Error::field("site", "not_the_login_site"));
    }
    let n: i64 = sqlx::query_scalar(COUNT)
        .bind(automation_id)
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)?;
    if n >= MAX_PER_AUTOMATION {
        return Err(Error::field("secret_id", "too_many"));
    }
    sqlx::query(
        "INSERT INTO automation_sign_ins (id, tenant_id, user_id, automation_id, secret_id, site)
         VALUES ($1, app_tenant(), app_user(), $2, $3, $4)
         ON CONFLICT (automation_id, secret_id, site) DO NOTHING",
    )
    .bind(Uuid::now_v7())
    .bind(automation_id)
    .bind(secret_id)
    .bind(&site)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    let metadata = json!({ "secret_id": secret_id, "site": site });
    let e = entry(scope, "automation.sign_in.add", automation_id, metadata);
    audit(tx, e).await?;
    sqlx::query_as(ONE)
        .bind(automation_id)
        .bind(secret_id)
        .bind(&site)
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)
}

/// Takes a sign-in back: the automation asks again from its next call.
pub async fn remove(tx: &mut Tx, scope: Scope, automation_id: Uuid, id: Uuid) -> Result<(), Error> {
    let done = sqlx::query("DELETE FROM automation_sign_ins WHERE id = $1 AND automation_id = $2")
        .bind(id)
        .bind(automation_id)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    if done.rows_affected() == 0 {
        return Err(Error::not_found());
    }
    let metadata = json!({ "sign_in_id": id });
    let e = entry(scope, "automation.sign_in.remove", automation_id, metadata);
    audit(tx, e).await
}

/// The call needs no approval: the run was started by an automation the person let sign in there.
pub async fn covers(tx: &mut Tx, run_id: Uuid, tool: &str, args: &Value) -> Result<bool, Error> {
    let root: Option<Option<Uuid>> = sqlx::query_scalar(
        "WITH RECURSIVE tree (id, parent, automation_id) AS (
             SELECT id, parent_run_id, automation_id FROM runs WHERE id = $1
             UNION ALL
             SELECT r.id, r.parent_run_id, r.automation_id FROM runs r JOIN tree t ON r.id = t.parent
         )
         SELECT automation_id FROM tree WHERE parent IS NULL",
    )
    .bind(run_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?;
    let Some(automation_id) = root.flatten() else {
        return Ok(false);
    };
    let granted: Vec<(Uuid, String)> = sqlx::query_as(GRANTED)
        .bind(automation_id)
        .fetch_all(&mut **tx)
        .await
        .map_err(db_err)?;
    if granted.is_empty() {
        return Ok(false);
    }
    match tool {
        credentials::FIND_CREDENTIALS if args["for"].as_str() == Some("browser") => {
            let Some(site) = args["site"].as_str().and_then(credentials::host_of) else {
                return Ok(false);
            };
            Ok(granted.iter().any(|(_, s)| broker::host_matches(s, &site)))
        }
        browser::ACT => {
            let Some(handle) = args["secret"]["handle"].as_str() else {
                return Ok(false);
            };
            let Some((secret_id, site)) = broker::granted(tx, handle, run_id, browser::ACT).await? else {
                return Ok(false);
            };
            let covered = granted
                .iter()
                .any(|(id, s)| *id == secret_id && broker::host_matches(s, &site));
            Ok(covered)
        }
        _ => Ok(false),
    }
}
