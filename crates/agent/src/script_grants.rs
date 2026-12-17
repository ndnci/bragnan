//! What a script automation lets the assistant do without asking (ADR-0066).
//!
//! The person approves a program with its permissions, for example "10 job applications a day":
//! `browser_act`, at most 10 times a day. In a run that the program woke, a call of such a tool
//! then goes through without an approval while:
//! - the call is not critical (a payment or an upload asks every time; payments follow the
//!   person's purchase rules, ADR-0054);
//! - the page is on one of the sites approved with the program;
//! - the day's uses (in the automation's time zone) are below the limit.
//!
//! Every other call asks as before. Permissions are part of the approved version: no tool writes
//! them, so what the model writes never widens its own scope (ADR-0009). The outside-content rule
//! (ADR-0039) still applies after them.

use bragnan_core::error::Error;
use bragnan_db::{Tx, db_err, sqlx};
use bragnan_vault::broker;
use serde_json::Value;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::tools::{Risk, ToolDef, browser};

/// A permission that covers a call: recorded with [`record`] once the call goes through.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Covered {
    pub automation_id: Uuid,
    pub tool: String,
}

/// The automation run that woke the request this run belongs to, by a program's `wake` ending.
async fn woken_by(tx: &mut Tx, run_id: Uuid) -> Result<Option<Uuid>, Error> {
    sqlx::query_scalar(
        "WITH RECURSIVE tree (id, parent) AS (
             SELECT id, parent_run_id FROM runs WHERE id = $1
             UNION ALL
             SELECT r.id, r.parent_run_id FROM runs r JOIN tree t ON r.id = t.parent
         )
         SELECT r.automation_id FROM tree JOIN runs r ON r.id = tree.id
         JOIN automation_runs ar ON ar.id = r.automation_run_id
         WHERE tree.parent IS NULL AND ar.ending = 'wake'",
    )
    .bind(run_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)
    .map(Option::flatten)
}

/// Whether a permission of the program that started this run covers the call (`def` is the
/// call's own definition, its risk raised for this call).
pub async fn covers(
    tx: &mut Tx,
    run_id: Uuid,
    def: &ToolDef,
    args: &Value,
) -> Result<Option<Covered>, Error> {
    if def.risk == Risk::Critical || def.internal {
        return Ok(None);
    }
    if !bragnan_automations::script::GRANTABLE.contains(&def.name) {
        return Ok(None);
    }
    // Only the runs a program woke: an automation that asks the assistant on a schedule has no
    // permissions of its own.
    let Some(automation_id) = woken_by(tx, run_id).await? else {
        return Ok(None);
    };
    let row: Option<(Value, Vec<String>, String)> = sqlx::query_as(
        "SELECT s.permissions, s.sites, a.timezone FROM automations a
         JOIN automation_scripts s ON s.id = a.script_id AND s.status = 'approved'
         WHERE a.id = $1 AND a.user_id = app_user() AND a.status = 'active'",
    )
    .bind(automation_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?;
    let Some((permissions, sites, timezone)) = row else {
        return Ok(None);
    };
    let Some(per_day) = permissions.as_array().and_then(|list| {
        list.iter()
            .find(|p| p["tool"].as_str() == Some(def.name))
            .and_then(|p| p["per_day"].as_i64())
    }) else {
        return Ok(None);
    };
    if def.name == browser::ACT {
        if matches!(args["action"].as_str(), Some("pay" | "upload")) {
            return Ok(None);
        }
        let host: Option<Option<String>> =
            sqlx::query_scalar("SELECT current_host FROM browser_sessions WHERE run_id = $1")
                .bind(run_id)
                .fetch_optional(&mut **tx)
                .await
                .map_err(db_err)?;
        let Some(host) = host.flatten() else {
            return Ok(None);
        };
        if !sites.iter().any(|s| broker::host_matches(s, &host)) {
            return Ok(None);
        }
    }
    let used: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM automation_permission_uses
         WHERE automation_id = $1 AND tool = $2
           AND used_at >= (date_trunc('day', now() AT TIME ZONE $3) AT TIME ZONE $3)",
    )
    .bind(automation_id)
    .bind(def.name)
    .bind(&timezone)
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)?;
    if used >= per_day {
        return Ok(None);
    }
    Ok(Some(Covered {
        automation_id,
        tool: def.name.to_owned(),
    }))
}

/// Counts one use of a permission, for a call that went through without asking because of it.
pub async fn record(tx: &mut Tx, c: &Covered, run_id: Uuid) -> Result<(), Error> {
    sqlx::query(
        "INSERT INTO automation_permission_uses (id, tenant_id, user_id, automation_id, tool, run_id, used_at)
         VALUES ($1, app_tenant(), app_user(), $2, $3, $4, $5)",
    )
    .bind(Uuid::now_v7())
    .bind(c.automation_id)
    .bind(&c.tool)
    .bind(run_id)
    .bind(OffsetDateTime::now_utc())
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(())
}
