//! Tool policy (ADR-0009): deny by default, decided before every call.
//!
//! - Unknown tools are refused (the registry is the allow-list).
//! - Kill switches (the user's agent, or the whole instance) refuse everything.
//! - What the person's role does not allow is refused, whatever their rules say (ADR-0096).
//! - A user rule for the tool wins: `deny` blocks, `ask` always asks, `allow` runs without asking
//!   (except `critical` tools, which ask every time whatever the rules say).
//! - Without a rule: `low` risk runs, `sensitive` and `critical` ask, unless the instance or the role
//!   of the person leaves the assistant free (ADR-0097): everything then runs, except what stays on the
//!   list of what always asks.
//! - Once the request has read outside content (a web page, an email, another service's answer,
//!   an attached file), an outgoing (`external`) call asks even when a rule or the risk would let
//!   it run, unless it stays on a site the request already opened (ADR-0039).
//!
//! Rules are written only by the user, through the API (My Bragnan → Permissions) or by answering an
//! approval with "remember". No tool can write them (see `tools::Registry::register`).

use bragnan_computer::order::ACTS;
use bragnan_computer::rights::HOLDS;
use bragnan_core::error::{Error, ErrorKind};
use bragnan_core::ids::new_id;
use bragnan_db::{Scope, Tx, db_err, sqlx};
use serde::{Deserialize, Serialize};
use serde_json::json;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::autonomy::{Autonomy, Stake};
use crate::protocol::EventType;
use crate::tools::{Risk, ToolDef, needs};
use crate::{events, grants};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Rule {
    Allow,
    Ask,
    Deny,
}

impl Rule {
    pub fn as_str(self) -> &'static str {
        match self {
            Rule::Allow => "allow",
            Rule::Ask => "ask",
            Rule::Deny => "deny",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "allow" => Some(Rule::Allow),
            "ask" => Some(Rule::Ask),
            "deny" => Some(Rule::Deny),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decision {
    Allow,
    Ask,
    /// Refused; the reason is shown to the user and given to the model.
    Deny(String),
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct PolicyRow {
    pub tool: String,
    pub decision: String,
    pub origin: String,
    #[serde(with = "time::serde::rfc3339::option")]
    pub expires_at: Option<OffsetDateTime>,
    pub max_uses: Option<i32>,
    pub uses: i32,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

const ACTIVE: &str = "revoked_at IS NULL AND (expires_at IS NULL OR expires_at > now())
     AND (max_uses IS NULL OR uses < max_uses)";

/// Why the agent may not act at all right now, if it may not.
pub async fn halted(tx: &mut Tx, scope: Scope) -> Result<Option<&'static str>, Error> {
    let instance: bool = sqlx::query_scalar("SELECT agents_halted FROM instance_settings")
        .fetch_optional(&mut **tx)
        .await
        .map_err(db_err)?
        .unwrap_or(false);
    if instance {
        return Ok(Some("An administrator has paused all agents on this instance."));
    }
    let agent: Option<OffsetDateTime> =
        sqlx::query_scalar("SELECT halted_at FROM agents WHERE owner_user_id = $1")
            .bind(scope.user_id)
            .fetch_optional(&mut **tx)
            .await
            .map_err(db_err)?
            .flatten();
    Ok(agent.map(|_| "Your agent is stopped (kill switch). Turn it back on in My Bragnan → Permissions."))
}

pub(crate) async fn active_rule(tx: &mut Tx, tool: &str) -> Result<Option<Rule>, Error> {
    let row: Option<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT decision::text FROM tool_policies WHERE tool = $1 AND {ACTIVE}"
    )))
    .bind(tool)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(row.as_deref().and_then(Rule::parse))
}

/// Whether the request rooted at `root` (a run, with its helpers) has taken in outside content
/// (ADR-0039): a finished call of one of `tools`, files attached to the message it answers, or
/// what a script automation's program read on the internet and handed on when it woke the
/// assistant (ADR-0066).
pub async fn read_outside_content(tx: &mut Tx, root: Uuid, tools: &[String]) -> Result<bool, Error> {
    sqlx::query_scalar(
        "SELECT EXISTS (
                    SELECT 1 FROM run_steps s JOIN runs r ON r.id = s.run_id
                     WHERE (r.id = $1 OR r.parent_run_id = $1) AND s.kind = 'tool'
                       AND s.status IN ('succeeded', 'failed') AND s.tool = ANY ($2))
             OR EXISTS (
                    SELECT 1 FROM runs r JOIN message_attachments a ON a.message_id = r.input_message_id
                     WHERE r.id = $1)
             OR EXISTS (
                    SELECT 1 FROM runs r JOIN automation_runs ar ON ar.id = r.automation_run_id
                     WHERE r.id = $1 AND ar.outside_content)
             -- Asked in a group (ADR-0221): the model is shown what others wrote there.
             OR EXISTS (
                    SELECT 1 FROM runs r JOIN conversations v ON v.id = r.conversation_id
                     WHERE r.id = $1 AND v.space_id IS NOT NULL)
             -- Told, handed or given as a result by a request that had read some (ADR-0173).
             OR EXISTS (SELECT 1 FROM run_words w WHERE w.run_id = $1 AND w.outside)
             -- What an earlier turn of the same goal took in (ADR-0193): nobody looked at it in between.
             OR EXISTS (
                    SELECT 1 FROM goal_turns now JOIN goal_turns before ON before.goal_id = now.goal_id
                                                                       AND before.turn < now.turn
                      JOIN runs r ON r.id = before.run_id OR r.parent_run_id = before.run_id
                     WHERE now.run_id = $1
                       AND (EXISTS (SELECT 1 FROM run_steps s WHERE s.run_id = r.id AND s.kind = 'tool'
                                       AND s.status IN ('succeeded', 'failed') AND s.tool = ANY ($2))
                            OR EXISTS (SELECT 1 FROM message_attachments a WHERE a.message_id = r.input_message_id)))
             -- Written in a chat while Bragnan used the person's mouse and keyboard: it may have written it there itself.
             OR EXISTS (
                    SELECT 1 FROM runs r JOIN chat_runs c ON c.run_id = r.id
                      JOIN computer_orders o ON o.user_id = r.user_id AND starts_with(o.line, $3)
                     WHERE r.id = $1 AND o.taken_at BETWEEN r.created_at - make_interval(secs => $4) AND r.created_at)",
    )
    .bind(root)
    .bind(tools)
    .bind(ACTS)
    .bind(HOLDS.as_secs_f64())
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)
}

/// Decides whether `def` may run now for the scoped user, asked by something else than the
/// assistant: another program through the MCP endpoint, or the interface of an app. What the
/// assistant is free to do is not theirs: the careful rules apply (ADR-0097).
pub async fn decide(tx: &mut Tx, scope: Scope, def: &ToolDef) -> Result<Decision, Error> {
    decide_call(tx, scope, def, None, &Autonomy::CAREFUL).await
}

/// Decides whether the assistant may make a call of `def`, which puts `stake` at stake.
pub async fn decide_call(
    tx: &mut Tx,
    scope: Scope,
    def: &ToolDef,
    stake: Option<Stake>,
    autonomy: &Autonomy,
) -> Result<Decision, Error> {
    if let Some(reason) = halted(tx, scope).await? {
        return Ok(Decision::Deny(reason.into()));
    }
    if def.internal {
        return Ok(Decision::Allow);
    }
    if !needs::needs(def.name).is_empty()
        && let Some(c) = needs::missing(def.name, bragnan_db::capabilities(tx).await?)
    {
        return Ok(Decision::Deny(format!(
            "Your role on this instance does not allow “{}” ({}). An administrator can change it.",
            def.title,
            c.as_str()
        )));
    }
    Ok(effective(active_rule(tx, def.name).await?, def, stake, autonomy))
}

/// What happens to a call of `def` under the user's rule (ignoring kill switches).
pub fn effective(rule: Option<Rule>, def: &ToolDef, stake: Option<Stake>, autonomy: &Autonomy) -> Decision {
    if def.internal {
        return Decision::Allow;
    }
    // Where the assistant is free, what would ask by itself runs, unless it is on the list.
    let free = autonomy.free && !stake.is_some_and(|s| autonomy.asks(s));
    match (rule, def.risk) {
        (Some(Rule::Deny), _) => Decision::Deny(format!(
            "You blocked “{}” in My Bragnan → Permissions.",
            def.title
        )),
        (Some(Rule::Ask), _) => Decision::Ask,
        _ if free => Decision::Allow,
        (_, Risk::Critical) => Decision::Ask,
        (Some(Rule::Allow), _) | (None, Risk::Low) => Decision::Allow,
        (None, Risk::Sensitive) => Decision::Ask,
    }
}

impl Decision {
    pub fn as_str(&self) -> &'static str {
        match self {
            Decision::Allow => "allow",
            Decision::Ask => "ask",
            Decision::Deny(_) => "deny",
        }
    }
}

/// Counts one use of a limited `allow` rule (after the call actually ran).
pub async fn consume(tx: &mut Tx, tool: &str) -> Result<(), Error> {
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "UPDATE tool_policies SET uses = uses + 1 WHERE tool = $1 AND decision = 'allow' AND max_uses IS NOT NULL AND {ACTIVE}"
    )))
    .bind(tool)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(())
}

pub async fn list(tx: &mut Tx) -> Result<Vec<PolicyRow>, Error> {
    sqlx::query_as::<_, PolicyRow>(sqlx::AssertSqlSafe(format!(
        "SELECT tool, decision::text AS decision, origin, expires_at, max_uses, uses, created_at
         FROM tool_policies WHERE {ACTIVE} ORDER BY tool"
    )))
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

/// Origin of a rule: set in Settings, or remembered from an approval.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    User,
    Approval,
}

/// Replaces the user's rule for `tool`. `allow` is refused for critical tools.
pub async fn set(
    tx: &mut Tx,
    scope: Scope,
    def: &ToolDef,
    rule: Rule,
    origin: Origin,
    expires_at: Option<OffsetDateTime>,
) -> Result<(), Error> {
    if def.internal {
        return Err(Error::new(
            ErrorKind::Validation,
            "This tool is part of the agent itself and has no permission setting.",
        ));
    }
    if rule == Rule::Allow && def.risk == Risk::Critical {
        return Err(Error::field("decision", "critical_requires_approval"));
    }
    reset(tx, def.name).await?;
    sqlx::query(
        "INSERT INTO tool_policies (id, tenant_id, user_id, tool, decision, origin, expires_at)
         VALUES ($1, $2, $3, $4, $5::policy_decision, $6, $7)",
    )
    .bind(new_id())
    .bind(scope.tenant_id)
    .bind(scope.user_id)
    .bind(def.name)
    .bind(rule.as_str())
    .bind(match origin {
        Origin::User => "user",
        Origin::Approval => "approval",
    })
    .bind(expires_at)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(())
}

/// Removes the user's rule (back to the default for the tool's risk).
pub async fn reset(tx: &mut Tx, tool: &str) -> Result<(), Error> {
    // What was allowed by an answer goes with the rule: the last word counts.
    grants::take_back(tx, &grants::Kind::Tool(tool.into())).await?;
    grants::take_back(tx, &grants::Kind::Doubt(tool.into())).await?;
    sqlx::query("UPDATE tool_policies SET revoked_at = now() WHERE tool = $1 AND revoked_at IS NULL")
        .bind(tool)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    Ok(())
}

/// The user's kill switch. Engaging it also stops every active run at once.
pub async fn set_agent_halted(tx: &mut Tx, scope: Scope, halted: bool) -> Result<u64, Error> {
    sqlx::query(
        "UPDATE agents SET halted_at = CASE WHEN $2 THEN coalesce(halted_at, now()) ELSE NULL END
         WHERE owner_user_id = $1",
    )
    .bind(scope.user_id)
    .bind(halted)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    if !halted {
        return Ok(0);
    }
    stop_all_runs(tx, scope).await
}

/// Cancels the user's runs: idle ones immediately, running ones at their next checkpoint.
pub async fn stop_all_runs(tx: &mut Tx, scope: Scope) -> Result<u64, Error> {
    let idle: Vec<uuid::Uuid> = sqlx::query_scalar(
        "UPDATE runs SET status = 'cancelled', cancel_requested = true, finished_at = now()
         WHERE user_id = $1 AND status IN ('queued', 'paused', 'waiting_user') RETURNING id",
    )
    .bind(scope.user_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    let running: Vec<uuid::Uuid> = sqlx::query_scalar(
        "UPDATE runs SET cancel_requested = true WHERE user_id = $1 AND status = 'running' RETURNING id",
    )
    .bind(scope.user_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    sqlx::query(
        "UPDATE approvals SET status = 'cancelled', decided_at = now() WHERE user_id = $1 AND status = 'pending'",
    )
    .bind(scope.user_id)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    for id in &idle {
        events::append(
            tx,
            scope.tenant_id,
            *id,
            None,
            EventType::RunStatus,
            json!({ "status": "cancelled" }),
        )
        .await?;
    }
    for id in &running {
        events::append(
            tx,
            scope.tenant_id,
            *id,
            None,
            EventType::RunStatus,
            json!({ "status": "running", "cancel_requested": true }),
        )
        .await?;
    }
    Ok((idle.len() + running.len()) as u64)
}

/// Instance-wide kill switch (administrators only; enforced by the database function).
pub async fn set_instance_halted(tx: &mut Tx, halted: bool) -> Result<(), Error> {
    sqlx::query("SELECT set_agents_halted($1)")
        .bind(halted)
        .execute(&mut **tx)
        .await
        .map_err(|e| match e.as_database_error().and_then(|d| d.code()) {
            Some(code) if code == "42501" => {
                Error::new(ErrorKind::Forbidden, "Only instance administrators can do this.")
            }
            _ => db_err(e),
        })?;
    Ok(())
}

pub async fn instance_halted(tx: &mut Tx) -> Result<bool, Error> {
    Ok(sqlx::query_scalar("SELECT agents_halted FROM instance_settings")
        .fetch_optional(&mut **tx)
        .await
        .map_err(db_err)?
        .unwrap_or(false))
}

pub async fn agent_halted(tx: &mut Tx, scope: Scope) -> Result<bool, Error> {
    Ok(sqlx::query_scalar::<_, Option<OffsetDateTime>>(
        "SELECT halted_at FROM agents WHERE owner_user_id = $1",
    )
    .bind(scope.user_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?
    .flatten()
    .is_some())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::Effect;
    use serde_json::json;
    use std::time::Duration;

    fn def(risk: Risk, internal: bool) -> ToolDef {
        ToolDef {
            name: "t",
            description: "d",
            title: "T",
            parameters: json!({"type": "object"}),
            effect: Effect::Read,
            risk,
            timeout: Duration::from_secs(1),
            internal,
            core: false,
        }
    }

    fn careful(rule: Option<Rule>, def: &ToolDef) -> Decision {
        effective(rule, def, None, &Autonomy::CAREFUL)
    }

    #[test]
    fn a_free_assistant_asks_only_for_the_list_and_for_the_persons_own_rules() {
        let free = Autonomy {
            free: true,
            ..Autonomy::CAREFUL
        };
        let critical = def(Risk::Critical, false);
        assert_eq!(effective(None, &critical, None, &free), Decision::Allow);
        for stake in [Stake::Pay, Stake::Reveal, Stake::Erase, Stake::Person] {
            assert_eq!(effective(None, &critical, Some(stake), &free), Decision::Ask);
            // The list counts only where the assistant is free.
            assert_eq!(
                effective(None, &critical, Some(stake), &Autonomy::CAREFUL),
                Decision::Ask
            );
        }
        // An administrator took payments off the list; nothing takes the assistant's powers off it.
        let pays = Autonomy {
            ask_pay: false,
            ..free
        };
        assert_eq!(
            effective(None, &critical, Some(Stake::Pay), &pays),
            Decision::Allow
        );
        assert_eq!(
            effective(None, &critical, Some(Stake::Person), &pays),
            Decision::Ask
        );
        // What the person decided is stricter, and wins.
        assert_eq!(
            effective(Some(Rule::Ask), &def(Risk::Low, false), None, &free),
            Decision::Ask
        );
        assert!(matches!(
            effective(Some(Rule::Deny), &critical, None, &free),
            Decision::Deny(_)
        ));
        // What they allowed keeps running, even on the list.
        assert_eq!(
            effective(
                Some(Rule::Allow),
                &def(Risk::Sensitive, false),
                Some(Stake::Reveal),
                &free
            ),
            Decision::Allow
        );
    }

    #[test]
    fn defaults_follow_risk_and_critical_always_asks() {
        assert_eq!(careful(None, &def(Risk::Low, false)), Decision::Allow);
        assert_eq!(careful(None, &def(Risk::Sensitive, false)), Decision::Ask);
        assert_eq!(careful(None, &def(Risk::Critical, false)), Decision::Ask);
        assert_eq!(
            careful(Some(Rule::Allow), &def(Risk::Sensitive, false)),
            Decision::Allow
        );
        assert_eq!(
            careful(Some(Rule::Allow), &def(Risk::Critical, false)),
            Decision::Ask
        );
        assert_eq!(careful(Some(Rule::Ask), &def(Risk::Low, false)), Decision::Ask);
        assert!(matches!(
            careful(Some(Rule::Deny), &def(Risk::Low, false)),
            Decision::Deny(_)
        ));
        assert_eq!(careful(Some(Rule::Deny), &def(Risk::Low, true)), Decision::Allow);
    }
}
