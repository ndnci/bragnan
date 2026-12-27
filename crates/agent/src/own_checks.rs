//! Checks people write themselves (ADR-0212): a few lines of JavaScript that run before an action of the assistant, and
//! can have it ask or refuse it, or after it, and can change what it brought back.
//!
//! ```js
//! function before(action) {
//!   if (action.args.to?.some((a) => !a.endsWith("@example.org"))) return ask("Somebody outside the company.");
//! }
//! function after(action, result) {
//!   return result.replace(/\d{16}/g, "[number]");
//! }
//! ```
//!
//! They only ever tighten: a check that lets an action go on changes nothing of the rules, which are looked at first.
//! One that does not work has the person decide, and a result it could not read is kept back. The program runs in the
//! JavaScript runtime of the apps (ADR-0046), with no permission at all: no network, no file, no storage, and little
//! time.

use std::sync::{Arc, LazyLock};
use std::time::Instant;

use bragnan_apps::manifest::Manifest;
use bragnan_apps::runtime::{CallError, CallOutcome, NoServices, Runtime};
use bragnan_core::error::Error;
use bragnan_core::ids::new_id;
use bragnan_db::{AuditEntry, Db, Scope, Tx, audit, db_err, sqlx};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::tools::{Effect, ToolDef};

/// Its switch in `contracts/features.json`.
pub const FEATURE: &str = "own_checks";
/// Those of one person, or of the instance.
pub const MAX_CHECKS: i64 = 20;
/// The longest program, in characters.
pub const MAX_CODE: usize = 20_000;
const MAX_NAME: usize = 80;
const MAX_TOOLS: usize = 60;
/// The longest reason that is shown.
const MAX_WHY: usize = 300;
const TIMEOUT_MS: u32 = 2_000;

// ── The program ─────────────────────────────────────────────────────────────

/// What the program has at hand, on its first line so that the lines of an error are those of the person.
const BEFORE: &str =
    "const refuse = (why) => ({ refuse: String(why ?? '') }), ask = (why) => ({ ask: String(why ?? '') }); ";

/// How its two functions are called. What they give back is looked at here: a check that answers something else than
/// what it may is one that does not work, never one that lets go on.
const AFTER: &str = r#"
;bragnan.tools({
  has() {
    return bragnan.output({
      before: typeof before === "function",
      after: typeof after === "function",
    }, "");
  },
  async before(a) {
    if (typeof before !== "function") return bragnan.output({}, "");
    const said = await before(a.action);
    if (said === undefined || said === null) return bragnan.output({}, "");
    if (typeof said === "object" && (typeof said.refuse === "string" || typeof said.ask === "string"))
      return bragnan.output({ refuse: said.refuse, ask: said.ask }, "");
    throw new Error("before() gives back refuse(…), ask(…) or nothing");
  },
  async after(a) {
    if (typeof after !== "function") return bragnan.output({}, "");
    const text = await after(a.action, a.result);
    if (text === undefined || text === null) return bragnan.output({}, "");
    if (typeof text === "string") return bragnan.output({ text }, "");
    throw new Error("after() gives back a text or nothing");
  },
});
"#;

/// A program of an app that may do nothing, with little of everything.
#[allow(clippy::expect_used)]
static MANIFEST: LazyLock<Manifest> = LazyLock::new(|| {
    let tool = |name: &str| {
        json!({ "name": name, "title": { "en": name }, "description": "Part of a check.",
                "parameters": { "type": "object" }, "effect": "read" })
    };
    let all = json!({
        "schema": 1, "id": "app.bragnan.check", "version": "1.0.0", "api": "^1",
        "name": { "en": "Check" }, "description": { "en": "A check that somebody wrote." },
        "author": { "name": "Bragnan" }, "license": "Apache-2.0", "script": "check.js",
        "limits": { "memory_mb": 32, "timeout_ms": TIMEOUT_MS, "fuel": 1_000_000_000 },
        "tools": [tool("has"), tool("before"), tool("after")]
    });
    Manifest::parse(all.to_string().as_bytes()).expect("the manifest of a check")
});

/// Why a program did not work.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, utoipa::ToSchema)]
#[schema(as = OwnCheckProblem)]
pub struct Problem {
    /// `time`, `memory` or `error`.
    pub kind: String,
    /// The words of the program or of its engine, for who wrote it.
    pub said: String,
}

impl From<CallError> for Problem {
    fn from(e: CallError) -> Self {
        let kind = match e {
            CallError::OutOfFuel | CallError::Timeout => "time",
            CallError::OutOfMemory => "memory",
            _ => "error",
        };
        Self {
            kind: kind.into(),
            said: cut(&e.to_string().replace("the app's script", "the program")),
        }
    }
}

fn cut(text: &str) -> String {
    text.trim().chars().take(MAX_WHY).collect()
}

/// Runs one function of a program. Nothing of it is kept: the runtime forgets the program at once.
async fn run(runtime: &Runtime, code: &str, function: &str, args: Value) -> CallOutcome {
    let script = format!("{BEFORE}{code}{AFTER}");
    let checksum: String = Sha256::digest(script.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let failed = |e: String| CallOutcome {
        result: Err(CallError::Failed(e)),
        logs: Vec::new(),
        fuel_used: 0,
        http_calls: 0,
    };
    let app = match runtime.prepare_script(&MANIFEST, &checksum, script.as_bytes()) {
        Ok(app) => app,
        Err(e) => return failed(e.to_string()),
    };
    let out = runtime
        .call(&app, Arc::new(NoServices), None, function, args)
        .await;
    runtime.evict(&checksum);
    out
}

fn answered(out: CallOutcome) -> Result<Value, Problem> {
    let said = out.result?;
    serde_json::from_str(&said.content).map_err(|_| Problem {
        kind: "error".into(),
        said: "the program gave back nothing that can be read".into(),
    })
}

// ── What is looked at ───────────────────────────────────────────────────────

/// An action, as a check sees it.
pub struct Action<'a> {
    pub def: &'a ToolDef,
    pub args: &'a Value,
    /// The request it belongs to.
    pub run: Option<Uuid>,
}

impl Action<'_> {
    fn seen(&self, now: &Now) -> Value {
        json!({
            "tool": self.def.name,
            "title": self.def.title,
            "args": self.args,
            "effect": match self.def.effect {
                Effect::Read => "read",
                Effect::Write => "write",
                Effect::External => "external",
            },
            "by_itself": now.by_itself,
            "now": { "date": now.date, "time": now.time, "weekday": now.weekday },
        })
    }
}

/// The moment, where the person is, and whether they asked for it just now.
#[derive(sqlx::FromRow)]
struct Now {
    /// Nobody did: an automation, a goal, a task done alone.
    by_itself: bool,
    /// `2026-12-26`.
    date: String,
    /// `08:30`.
    time: String,
    /// 1 is Monday, 7 Sunday.
    weekday: i32,
}

const NOW: &str = "SELECT coalesce((SELECT coalesce(p.trigger, r.trigger) NOT IN ('user', 'channel', 'mcp')
                                    FROM runs r LEFT JOIN runs p ON p.id = r.parent_run_id WHERE r.id = $1),
                                   false) AS by_itself,
                          to_char(now() AT TIME ZONE timezone, 'YYYY-MM-DD') AS date,
                          to_char(now() AT TIME ZONE timezone, 'HH24:MI') AS time,
                          extract(isodow FROM now() AT TIME ZONE timezone)::int AS weekday
                   FROM users WHERE id = app_user()";

#[derive(sqlx::FromRow)]
struct Armed {
    id: Uuid,
    name: String,
    code: String,
}

/// The checks that look at a tool `function` (`before` or `after`): those of the instance first, then the person's.
async fn armed(tx: &mut Tx, function: &str, tool: &str) -> Result<Vec<Armed>, Error> {
    sqlx::query_as(
        "SELECT id, name, code FROM own_checks
         WHERE enabled AND CASE $1 WHEN 'before' THEN has_before ELSE has_after END
           AND (cardinality(tools) = 0 OR $2 = ANY (tools))
         ORDER BY user_id NULLS FIRST, created_at, id",
    )
    .bind(function)
    .bind(tool)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

async fn moment(tx: &mut Tx, run: Option<Uuid>) -> Result<Now, Error> {
    sqlx::query_as(NOW)
        .bind(run)
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)
}

/// The checks that look at an action, with the moment; nothing when there is none.
async fn ready(
    db: &Db,
    scope: Scope,
    function: &str,
    action: &Action<'_>,
) -> Result<Option<(Vec<Armed>, Now)>, Error> {
    let mut tx = db.scoped(scope).await?;
    let all = armed(&mut tx, function, action.def.name).await?;
    if all.is_empty() {
        tx.commit().await.map_err(db_err)?;
        return Ok(None);
    }
    let now = moment(&mut tx, action.run).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(Some((all, now)))
}

async fn did_not_work(db: &Db, scope: Scope, check: &Armed, problem: &Problem) -> Result<(), Error> {
    tracing::info!(check = %check.id, kind = %problem.kind, "a check that somebody wrote did not work");
    let mut tx = db.scoped(scope).await?;
    sqlx::query("SELECT own_check_failed($1, $2, $3)")
        .bind(check.id)
        .bind(&problem.kind)
        .bind(&problem.said)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    tx.commit().await.map_err(db_err)
}

/// What the checks say of an action that is about to be done.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    /// Nothing against it: the rules hold as they are.
    Pass,
    /// The person decides, for this reason.
    Ask(String),
    /// A check did not work, by its name: the person decides.
    Failed(String),
    Refuse(String),
}

fn reason(name: &str, why: &str) -> String {
    match cut(why) {
        why if why.is_empty() => name.to_owned(),
        why => format!("{name}: {why}"),
    }
}

/// Runs the checks before an action. The first that refuses ends it; one that asks lets the others refuse.
pub async fn before(db: &Db, scope: Scope, runtime: &Runtime, action: &Action<'_>) -> Result<Verdict, Error> {
    let Some((checks, now)) = ready(db, scope, "before", action).await? else {
        return Ok(Verdict::Pass);
    };
    let args = json!({ "action": action.seen(&now) });
    let mut verdict = Verdict::Pass;
    for check in &checks {
        let said = match answered(run(runtime, &check.code, "before", args.clone()).await) {
            Ok(said) => said,
            Err(problem) => {
                did_not_work(db, scope, check, &problem).await?;
                if verdict == Verdict::Pass {
                    verdict = Verdict::Failed(check.name.clone());
                }
                continue;
            }
        };
        if let Some(why) = said["refuse"].as_str() {
            return Ok(Verdict::Refuse(reason(&check.name, why)));
        }
        if let Some(why) = said["ask"].as_str()
            && !matches!(verdict, Verdict::Ask(_))
        {
            verdict = Verdict::Ask(reason(&check.name, why));
        }
    }
    Ok(verdict)
}

/// Runs the checks on what an action brought back. One that does not work keeps it back.
pub async fn after(
    db: &Db,
    scope: Scope,
    runtime: &Runtime,
    action: &Action<'_>,
    result: String,
) -> Result<String, Error> {
    let Some((checks, now)) = ready(db, scope, "after", action).await? else {
        return Ok(result);
    };
    // The assistant would not get more of it.
    let mut result = crate::executor::bounded(&result);
    let seen = action.seen(&now);
    for check in &checks {
        let args = json!({ "action": seen, "result": result });
        match answered(run(runtime, &check.code, "after", args).await) {
            Ok(said) => {
                if let Some(text) = said["text"].as_str() {
                    result = text.to_owned();
                }
            }
            Err(problem) => {
                did_not_work(db, scope, check, &problem).await?;
                return Ok(format!(
                    "What this action gave back is kept from you: the check “{}”, that the user or their \
                     administrator wrote, did not work. Do not do it again: tell the user.",
                    check.name
                ));
            }
        }
    }
    Ok(result)
}

// ── Written by people ───────────────────────────────────────────────────────

/// A check, as its author sees it.
#[derive(Debug, Clone, Serialize, sqlx::FromRow, utoipa::ToSchema)]
pub struct OwnCheck {
    pub id: Uuid,
    /// For everyone on the instance.
    pub instance: bool,
    pub name: String,
    /// Left out of one of the instance for those who may not change it.
    pub code: Option<String>,
    /// The tools it looks at; none: all of them.
    pub tools: Vec<String>,
    pub enabled: bool,
    pub has_before: bool,
    pub has_after: bool,
    /// Why it last did not work: `time`, `memory` or `error`. Gone once it is saved again.
    pub problem: Option<String>,
    pub problem_said: Option<String>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub problem_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339")]
    pub updated_at: OffsetDateTime,
}

const COLUMNS: &str = "id, user_id IS NULL AS instance, name,
     CASE WHEN user_id IS NOT NULL OR app_can('features') THEN code END AS code, tools, enabled, has_before, has_after,
     problem, problem_said, problem_at, updated_at";

/// What somebody writes.
#[derive(Debug, Clone, Default, Deserialize, utoipa::ToSchema)]
#[schema(as = OwnCheckInput)]
pub struct Written {
    pub name: String,
    pub code: String,
    /// None: all of them.
    #[serde(default)]
    pub tools: Vec<String>,
    /// For everyone on the instance. Only when it is made.
    #[serde(default)]
    pub instance: bool,
    #[serde(default = "yes")]
    pub enabled: bool,
}

fn yes() -> bool {
    true
}

impl Written {
    fn checked(mut self) -> Result<Self, Error> {
        self.name = self.name.trim().to_owned();
        if self.name.is_empty() {
            return Err(Error::field("name", "required"));
        }
        if self.name.chars().count() > MAX_NAME || self.name.chars().any(char::is_control) {
            return Err(Error::field("name", "too_long"));
        }
        if self.code.trim().is_empty() {
            return Err(Error::field("code", "required"));
        }
        if self.code.chars().count() > MAX_CODE {
            return Err(Error::field("code", "too_long"));
        }
        self.tools.sort();
        self.tools.dedup();
        if self.tools.len() > MAX_TOOLS {
            return Err(Error::field("tools", "too_many"));
        }
        let named = |t: &String| {
            (1..=128).contains(&t.len()) && t.chars().all(|c| c.is_ascii_alphanumeric() || "_-.:".contains(c))
        };
        if !self.tools.iter().all(named) {
            return Err(Error::field("tools", "invalid"));
        }
        Ok(self)
    }
}

/// Which of its two functions a program has. One that does not start, or has neither, is refused.
async fn functions(runtime: &Runtime, code: &str) -> Result<(bool, bool), Error> {
    let has = answered(run(runtime, code, "has", json!({})).await)
        .map_err(|_| Error::field("code", "does_not_start"))?;
    let (before, after) = (has["before"] == true, has["after"] == true);
    if !before && !after {
        return Err(Error::field("code", "no_function"));
    }
    Ok((before, after))
}

/// The caller's own first, then those of the instance.
pub async fn list(tx: &mut Tx) -> Result<Vec<OwnCheck>, Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM own_checks ORDER BY user_id NULLS LAST, created_at, id"
    )))
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

pub async fn create(db: &Db, scope: Scope, runtime: &Runtime, new: Written) -> Result<OwnCheck, Error> {
    let new = new.checked()?;
    let (has_before, has_after) = functions(runtime, &new.code).await?;
    let mut tx = db.scoped(scope).await?;
    let there: i64 =
        sqlx::query_scalar("SELECT count(*) FROM own_checks WHERE user_id IS NOT DISTINCT FROM $1")
            .bind((!new.instance).then_some(scope.user_id))
            .fetch_one(&mut *tx)
            .await
            .map_err(db_err)?;
    if there >= MAX_CHECKS {
        return Err(Error::field("name", "too_many"));
    }
    let made: OwnCheck = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "INSERT INTO own_checks (id, tenant_id, user_id, name, code, tools, enabled, has_before, has_after)
         VALUES ($1, app_tenant(), $2, $3, $4, $5, $6, $7, $8) RETURNING {COLUMNS}"
    )))
    .bind(new_id())
    .bind((!new.instance).then_some(scope.user_id))
    .bind(&new.name)
    .bind(&new.code)
    .bind(&new.tools)
    .bind(new.enabled)
    .bind(has_before)
    .bind(has_after)
    .fetch_one(&mut *tx)
    .await
    .map_err(db_err)?;
    told(&mut tx, scope, "own_check.added", made.id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(made)
}

/// Changes one; whose it is stays. What went wrong before is forgotten: it is another program.
pub async fn update(
    db: &Db,
    scope: Scope,
    runtime: &Runtime,
    id: Uuid,
    new: Written,
) -> Result<OwnCheck, Error> {
    let new = new.checked()?;
    let (has_before, has_after) = functions(runtime, &new.code).await?;
    let mut tx = db.scoped(scope).await?;
    let now: Option<OwnCheck> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "UPDATE own_checks SET name = $2, code = $3, tools = $4, enabled = $5, has_before = $6, has_after = $7,
                problem = NULL, problem_said = NULL, problem_at = NULL, updated_at = now()
         WHERE id = $1 RETURNING {COLUMNS}"
    )))
    .bind(id)
    .bind(&new.name)
    .bind(&new.code)
    .bind(&new.tools)
    .bind(new.enabled)
    .bind(has_before)
    .bind(has_after)
    .fetch_optional(&mut *tx)
    .await
    .map_err(db_err)?;
    let now = now.ok_or_else(Error::not_found)?;
    told(&mut tx, scope, "own_check.changed", id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(now)
}

/// Turns one on or off without starting it.
pub async fn set_enabled(tx: &mut Tx, scope: Scope, id: Uuid, enabled: bool) -> Result<OwnCheck, Error> {
    let now: Option<OwnCheck> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "UPDATE own_checks SET enabled = $2, updated_at = now() WHERE id = $1 RETURNING {COLUMNS}"
    )))
    .bind(id)
    .bind(enabled)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?;
    let now = now.ok_or_else(Error::not_found)?;
    told(tx, scope, "own_check.changed", id).await?;
    Ok(now)
}

pub async fn remove(tx: &mut Tx, scope: Scope, id: Uuid) -> Result<(), Error> {
    let gone: Option<Uuid> = sqlx::query_scalar("DELETE FROM own_checks WHERE id = $1 RETURNING id")
        .bind(id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db_err)?;
    gone.ok_or_else(Error::not_found)?;
    told(tx, scope, "own_check.removed", id).await
}

async fn told(tx: &mut Tx, scope: Scope, action: &'static str, id: Uuid) -> Result<(), Error> {
    audit(
        tx,
        AuditEntry {
            tenant_id: Some(scope.tenant_id),
            actor_type: "user",
            actor_id: Some(scope.user_id),
            target_type: Some("own_check"),
            target_id: Some(id.to_string()),
            ..AuditEntry::new(action, "success")
        },
    )
    .await
}

// ── Tried before it counts ──────────────────────────────────────────────────

/// A program and an action to try it on. Nothing is done, nothing is kept.
#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
#[schema(as = OwnCheckTrial)]
pub struct Trial {
    pub code: String,
    pub tool: String,
    #[serde(default)]
    #[schema(value_type = Object)]
    pub args: Value,
    /// What the action would bring back, to try `after`.
    #[serde(default)]
    pub result: String,
}

/// What it did.
#[derive(Debug, Clone, Default, Serialize, utoipa::ToSchema)]
#[schema(as = OwnCheckTried)]
pub struct Tried {
    pub has_before: bool,
    pub has_after: bool,
    /// `pass`, `ask` or `refuse`; none when it has no `before`, or did not work.
    pub verdict: Option<String>,
    pub why: String,
    /// What the assistant would get, when it has an `after`.
    pub result: Option<String>,
    pub problem: Option<Problem>,
    /// What it wrote with `console.log`.
    pub logs: Vec<String>,
    /// How long it took, in milliseconds.
    pub took_ms: u64,
}

pub async fn attempt(
    db: &Db,
    scope: Scope,
    runtime: &Runtime,
    def: Option<&ToolDef>,
    t: Trial,
) -> Result<Tried, Error> {
    if t.code.chars().count() > MAX_CODE {
        return Err(Error::field("code", "too_long"));
    }
    if t.result.chars().count() > crate::executor::MAX_TOOL_OUTPUT_CHARS {
        return Err(Error::field("result", "too_long"));
    }
    let mut out = Tried::default();
    let has = match answered(run(runtime, &t.code, "has", json!({})).await) {
        Ok(has) => has,
        Err(problem) => {
            out.problem = Some(problem);
            return Ok(out);
        }
    };
    (out.has_before, out.has_after) = (has["before"] == true, has["after"] == true);
    let mut tx = db.scoped(scope).await?;
    let now = moment(&mut tx, None).await?;
    tx.commit().await.map_err(db_err)?;
    let action = match def {
        Some(def) => Action {
            def,
            args: &t.args,
            run: None,
        }
        .seen(&now),
        // A tool that is not there now, of a server that does not answer for example.
        None => {
            json!({ "tool": t.tool, "title": t.tool, "args": t.args, "effect": "external", "by_itself": false,
                        "now": { "date": now.date, "time": now.time, "weekday": now.weekday } })
        }
    };
    let began = Instant::now();
    if out.has_before {
        let ran = run(runtime, &t.code, "before", json!({ "action": action })).await;
        out.logs.extend(ran.logs.iter().cloned());
        match answered(ran) {
            Ok(said) => {
                let (verdict, why) = match (said["refuse"].as_str(), said["ask"].as_str()) {
                    (Some(why), _) => ("refuse", why),
                    (None, Some(why)) => ("ask", why),
                    (None, None) => ("pass", ""),
                };
                out.verdict = Some(verdict.into());
                out.why = cut(why);
            }
            Err(problem) => out.problem = Some(problem),
        }
    }
    if out.has_after && out.problem.is_none() {
        let ran = run(
            runtime,
            &t.code,
            "after",
            json!({ "action": action, "result": t.result }),
        )
        .await;
        out.logs.extend(ran.logs.iter().cloned());
        match answered(ran) {
            Ok(said) => out.result = Some(said["text"].as_str().unwrap_or(&t.result).to_owned()),
            Err(problem) => out.problem = Some(problem),
        }
    }
    out.took_ms = u64::try_from(began.elapsed().as_millis()).unwrap_or(u64::MAX);
    Ok(out)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;
    use std::sync::OnceLock;

    /// The engine compiles once for all of them.
    fn runtime() -> &'static Runtime {
        static RT: OnceLock<Runtime> = OnceLock::new();
        RT.get_or_init(|| Runtime::new().unwrap())
    }

    async fn said(code: &str, function: &str, args: Value) -> Result<Value, Problem> {
        answered(run(runtime(), code, function, args).await)
    }

    fn mail(to: &str) -> Value {
        json!({ "action": { "tool": "mail_send", "args": { "to": [to] } } })
    }

    const OURS: &str = "function before(action) {
        if (action.args.to.some((a) => !a.endsWith('@example.org'))) return refuse('Not ours.');
    }";

    #[tokio::test]
    async fn a_check_lets_go_on_asks_or_refuses() {
        assert_eq!(
            said(OURS, "before", mail("bob@example.org")).await.unwrap(),
            json!({})
        );
        assert_eq!(
            said(OURS, "before", mail("bob@example.com")).await.unwrap(),
            json!({ "refuse": "Not ours." })
        );
        let slow = "async function before() { return ask('Really?'); }";
        assert_eq!(
            said(slow, "before", mail("a")).await.unwrap(),
            json!({ "ask": "Really?" })
        );
        // It has no `after`: the result stays as it is.
        let args = json!({ "action": {}, "result": "x" });
        assert_eq!(said(OURS, "after", args).await.unwrap(), json!({}));
        assert_eq!(functions(runtime(), OURS).await.unwrap(), (true, false));
    }

    #[tokio::test]
    async fn a_check_changes_what_came_back() {
        let code = "function after(action, result) { return result.replace(/\\d{4}/g, '[number]'); }";
        let args = json!({ "action": {}, "result": "Call 1234 or 56" });
        assert_eq!(
            said(code, "after", args).await.unwrap(),
            json!({ "text": "Call [number] or 56" })
        );
    }

    #[tokio::test]
    async fn an_answer_that_is_none_of_these_does_not_let_go_on() {
        for code in [
            "function before() { return false; }",
            "function before() { return 'no'; }",
            "function before() { return { deny: 'no' }; }",
            "function before(a) { return a.args.nobody.to; }",
        ] {
            let e = said(code, "before", mail("a")).await.unwrap_err();
            assert_eq!(e.kind, "error", "{code}: {e:?}");
        }
        let endless = "function before() { for (;;) {} }";
        assert_eq!(said(endless, "before", mail("a")).await.unwrap_err().kind, "time");
    }

    #[tokio::test]
    async fn a_check_reaches_nothing() {
        for code in [
            "function before() { bragnan.http.get('https://example.org/'); }",
            "function before() { bragnan.db.query('SELECT 1'); }",
            "function before() { bragnan.notify('Hello'); }",
        ] {
            said(code, "before", mail("a")).await.unwrap_err();
        }
        let none = "function before() { return ask([typeof require, typeof process, typeof fetch].join()); }";
        assert_eq!(
            said(none, "before", mail("a")).await.unwrap()["ask"],
            "undefined,undefined,undefined"
        );
    }

    #[tokio::test]
    async fn a_program_that_cannot_run_is_not_saved() {
        let code = |e: Error| e.fields[0].code.clone();
        assert_eq!(
            code(functions(runtime(), "function before( {").await.unwrap_err()),
            "does_not_start"
        );
        assert_eq!(
            code(functions(runtime(), "const x = 1;").await.unwrap_err()),
            "no_function"
        );
        let e = said("\n\nconst a = ;", "has", json!({})).await.unwrap_err();
        assert!(e.said.contains("line 3") || e.said.contains("3:"), "{}", e.said);
    }

    #[test]
    fn what_is_written_is_checked() {
        let w = |name: &str, code: &str, tools: &[&str]| Written {
            name: name.into(),
            code: code.into(),
            tools: tools.iter().map(|t| (*t).to_owned()).collect(),
            ..Written::default()
        };
        assert_eq!(
            w(" Ours ", "x", &["b", "a", "b"]).checked().unwrap().tools,
            ["a", "b"]
        );
        let refused = |x: Written| {
            let e = x.checked().unwrap_err();
            (e.fields[0].field.clone(), e.fields[0].code.clone())
        };
        let is = |f: &str, c: &str| (f.to_owned(), c.to_owned());
        assert_eq!(refused(w("", "x", &[])), is("name", "required"));
        assert_eq!(refused(w("a", " ", &[])), is("code", "required"));
        assert_eq!(
            refused(w("a", &"x".repeat(MAX_CODE + 1), &[])),
            is("code", "too_long")
        );
        assert_eq!(refused(w("a", "x", &["a b"])), is("tools", "invalid"));
    }
}
