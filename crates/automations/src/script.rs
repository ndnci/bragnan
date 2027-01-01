//! Script automations (ADR-0066).
//!
//! For a recurring request (watch a stock, a price, new job offers), the assistant writes a small
//! Python or Node.js program and tests it in the code sandbox. The person approves it once, with
//! the sites it may reach and what the assistant may do without asking when the program wakes it.
//! The program then runs on its schedule **without a model**, in a fresh sandbox container that
//! reaches only those sites. Each run ends in one of three ways:
//!
//! - `nothing`: nothing new;
//! - `notify`: a notification to the person, with the program's title and message;
//! - `wake`: the assistant gets a request (the approved wake request, with the program's data
//!   quoted as data), for what a program cannot do alone: judge, use memory, fill a form.
//!   Wakes are capped per day and count against the automation's monthly budget.
//!
//! The program keeps a small state between runs (at most [`MAX_STATE`] bytes of JSON).
//!
//! One that needs installed software, files that stay or more than a minute runs beside the person's workshop
//! instead ([`Place::Workshop`], ADR-0234), with the same rules.
//!
//! What the program sees and writes, in its working directory:
//! - `in/state.json`: what the last run kept (`{}` the first time);
//! - `in/input.json`: `{"trigger", "scheduled_for", "data"?}` (`data` from an event or webhook);
//! - `out/result.json` (optional; absent means `nothing` and the state is kept):
//!   `{"state"?: {...}, "end": "nothing" | "notify" | "wake", "title"?, "message"?, "data"?}`.
//!
//! Every change of the program is a new version that waits for the person's approval; the
//! approved version keeps running until then. No tool approves (ADR-0009): only the person, on
//! screen, through the API. They may say once that the next versions of one automation need no answer
//! (ADR-0187): then a version whose test passed runs, if it goes no further than what they approved
//! ([`within`]); any other one still waits for them.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use bragnan_core::error::{Error, ErrorKind, FieldError};
use bragnan_db::{AuditEntry, Scope, Tx, audit, db_err, sqlx};
use bragnan_sandbox::{InputFile, Language, Outcome, RunRequest, RunResult};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::uses::{self, Use};
use crate::{Action, Automation, Definition, Status, Trigger};

/// Largest program, in characters.
pub const MAX_CODE: usize = 100_000;
/// Hosts one program may reach.
pub const MAX_SITES: usize = 20;
/// What a program keeps between two runs: JSON text, in bytes.
pub const MAX_STATE: usize = 16 * 1024;
/// Wakes of the assistant per day, at most.
pub const MAX_WAKES_PER_DAY: i16 = 24;
/// Permissions one version may hold, and the most uses a day each.
pub const MAX_PERMISSIONS: usize = 5;
pub const MAX_PER_DAY: i64 = 50;
/// Tools a permission may cover. Critical calls (a payment, an upload) are never covered: they
/// ask every time, and payments follow the person's purchase rules (ADR-0054).
pub const GRANTABLE: &[&str] = &["browser_act"];
/// Run time of one run in the sandbox, in seconds.
pub const TIMEOUT_SECS: u32 = 60;
/// A schedule runs a program at most this often (minutes between two occurrences).
pub const MIN_INTERVAL_MINUTES: i64 = 5;
/// What the history keeps of a run's output, in characters.
pub const LOG_MAX: usize = 4000;

/// What the assistant may do without asking, so many times a day, in the runs a program wakes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[schema(as = AutomationPermission)]
pub struct Permission {
    /// A tool of [`GRANTABLE`].
    pub tool: String,
    /// Uses a day (in the automation's time zone), 1 to [`MAX_PER_DAY`].
    pub per_day: i64,
    /// What it is for, in the person's words (e.g. "job applications").
    pub label: String,
}

/// The longest a program may run beside the workshop, in minutes.
pub const MAX_MINUTES: i16 = 30;
/// What it gets there when nobody says.
const USUAL_MINUTES: i16 = 10;

/// Where a program runs.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, sqlx::Type, utoipa::ToSchema,
)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "text", rename_all = "snake_case")]
#[schema(as = AutomationPlace)]
pub enum Place {
    /// A fresh sandbox each time: the standard library, a minute, nothing kept but the state.
    #[default]
    Sandbox,
    /// Beside its person's workshop (ADR-0234): the software installed there, read-only, a folder of its own that
    /// stays, and up to [`MAX_MINUTES`].
    Workshop,
}

/// A program as the assistant proposes it.
#[derive(Debug, Clone, Deserialize)]
pub struct Draft {
    /// `python` or `node`.
    pub language: String,
    pub code: String,
    /// The tests written with it ([`crate::tested`]).
    #[serde(default)]
    pub tests: Option<String>,
    /// Host names the program may reach (no wildcard, no address, no port).
    #[serde(default)]
    pub sites: Vec<String>,
    /// What it does, for the person.
    pub summary: String,
    /// The request given to the assistant when the program wakes it.
    pub wake_prompt: Option<String>,
    pub max_wakes_per_day: Option<i16>,
    #[serde(default)]
    pub permissions: Vec<Permission>,
    /// What the program does in Bragnan by itself (ADR-0290).
    #[serde(default)]
    pub uses: Vec<Use>,
    #[serde(default)]
    pub place: Place,
    /// How long it may run, in minutes: 1 in the sandbox.
    pub minutes: Option<i16>,
}

/// A version of an automation's program.
#[derive(Debug, Clone, Serialize, sqlx::FromRow, utoipa::ToSchema)]
#[schema(as = AutomationScript)]
pub struct Version {
    pub id: Uuid,
    pub automation_id: Uuid,
    pub version: i32,
    pub language: String,
    pub code: String,
    /// The tests written with it, in the same language.
    pub tests: Option<String>,
    pub sites: Vec<String>,
    pub summary: String,
    pub wake_prompt: Option<String>,
    pub max_wakes_per_day: i16,
    #[schema(value_type = Vec<Permission>)]
    pub permissions: Value,
    #[schema(value_type = Vec<Use>)]
    pub uses: Value,
    pub place: Place,
    /// How long it may run, in minutes.
    pub minutes: i16,
    /// `pending` (waits for the person), `approved` (runs), `rejected` or `superseded`.
    pub status: String,
    /// The assistant's last test run: `{ok, ending, log, at, tests?}`; `tests` says how those written with it ended.
    #[schema(value_type = Option<Object>)]
    pub test: Option<Value>,
    /// Why Bragnan wrote it, when nobody asked: the program failed (ADR-0194).
    pub reason: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339::option")]
    pub decided_at: Option<OffsetDateTime>,
}

impl Version {
    /// What it uses in Bragnan.
    pub fn uses(&self) -> Result<Vec<Use>, Error> {
        serde_json::from_value(self.uses.clone()).map_err(Error::internal)
    }
}

const COLUMNS: &str = "id, automation_id, version, language, code, tests, sites, summary, wake_prompt,
    max_wakes_per_day, permissions, uses, place, minutes, status, test, reason, created_at, decided_at";

fn fe(field: &str, code: &str) -> FieldError {
    FieldError {
        field: field.into(),
        code: code.into(),
    }
}

/// A host name as a program may reach it: `https://www.shop.example/ps5` gives `www.shop.example`.
/// No wildcard, no IP address, no port, at least one dot.
pub fn normalize_site(site: &str) -> Option<String> {
    let s = site.trim();
    let s = s.split_once("://").map_or(s, |(_, rest)| rest);
    let host = s
        .split(['/', '?', '#'])
        .next()
        .unwrap_or_default()
        .trim_end_matches('.')
        .to_ascii_lowercase();
    let ok = !host.is_empty()
        && host.len() <= 253
        && host.contains('.')
        && host.parse::<std::net::IpAddr>().is_err()
        && host.split('.').all(|l| {
            !l.is_empty()
                && l.len() <= 63
                && !l.starts_with('-')
                && l.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
        && !host
            .rsplit('.')
            .next()
            .is_some_and(|tld| tld.bytes().all(|b| b.is_ascii_digit()));
    ok.then_some(host)
}

/// The tests of a program: none when there is nothing in them.
fn tests_of(tests: Option<&str>, errors: &mut Vec<FieldError>) -> Option<String> {
    let tests = tests.map(str::trim_end).filter(|t| !t.trim().is_empty())?;
    if tests.chars().count() > MAX_CODE {
        errors.push(fe("tests", "too_long"));
    }
    if bragnan_core::redact::looks_like_secret(tests) {
        errors.push(fe("tests", "secret"));
    }
    Some(tests.to_owned())
}

/// Checks a draft and returns its normalized form; every problem is reported.
pub fn check(d: &Draft) -> Result<Draft, Error> {
    let mut errors = Vec::new();
    if !matches!(d.language.as_str(), "python" | "node") {
        errors.push(fe("language", "invalid"));
    }
    let code = d.code.trim_end().to_owned();
    if code.trim().is_empty() {
        errors.push(fe("code", "required"));
    } else if code.chars().count() > MAX_CODE {
        errors.push(fe("code", "too_long"));
    }
    let tests = tests_of(d.tests.as_deref(), &mut errors);
    let mut sites = Vec::new();
    for s in &d.sites {
        match normalize_site(s) {
            Some(h) if !sites.contains(&h) => sites.push(h),
            Some(_) => {}
            None => {
                errors.push(fe("sites", "invalid"));
                break;
            }
        }
    }
    if sites.len() > MAX_SITES {
        errors.push(fe("sites", "too_many"));
    }
    let summary = d.summary.trim().to_owned();
    if summary.is_empty() {
        errors.push(fe("summary", "required"));
    } else if summary.chars().count() > 1000 {
        errors.push(fe("summary", "too_long"));
    }
    let wake_prompt = d
        .wake_prompt
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    if wake_prompt.as_ref().is_some_and(|p| p.chars().count() > 4000) {
        errors.push(fe("wake_prompt", "too_long"));
    }
    let wakes = d.max_wakes_per_day.unwrap_or(0);
    if !(0..=MAX_WAKES_PER_DAY).contains(&wakes) {
        errors.push(fe("max_wakes_per_day", "out_of_range"));
    }
    if wakes > 0 && wake_prompt.is_none() {
        errors.push(fe("wake_prompt", "required"));
    }
    let minutes = match d.place {
        Place::Sandbox => 1,
        Place::Workshop => d.minutes.unwrap_or(USUAL_MINUTES),
    };
    if !(1..=MAX_MINUTES).contains(&minutes) {
        errors.push(fe("minutes", "out_of_range"));
    }
    let mut permissions = Vec::new();
    if d.permissions.len() > MAX_PERMISSIONS {
        errors.push(fe("permissions", "too_many"));
    }
    for p in d.permissions.iter().take(MAX_PERMISSIONS) {
        let label = p.label.trim();
        if !GRANTABLE.contains(&p.tool.as_str()) {
            errors.push(fe("permissions", "tool"));
        } else if !(1..=MAX_PER_DAY).contains(&p.per_day) {
            errors.push(fe("permissions", "out_of_range"));
        } else if label.is_empty() || label.chars().count() > 120 {
            errors.push(fe("permissions", "label"));
        } else if wakes == 0 {
            // Permissions are for the runs a program wakes.
            errors.push(fe("permissions", "needs_wakes"));
        } else {
            permissions.push(Permission {
                tool: p.tool.clone(),
                per_day: p.per_day,
                label: label.to_owned(),
            });
        }
    }
    let uses = uses::check(&d.uses, &mut errors);
    let text = format!("{code} {summary} {}", wake_prompt.as_deref().unwrap_or(""));
    if bragnan_core::redact::looks_like_secret(&text) {
        errors.push(fe("code", "secret"));
    }
    if !errors.is_empty() {
        errors.dedup();
        return Err(Error::validation(errors));
    }
    Ok(Draft {
        language: d.language.clone(),
        code,
        tests,
        sites,
        summary,
        wake_prompt,
        max_wakes_per_day: Some(wakes),
        permissions,
        uses,
        place: d.place,
        minutes: Some(minutes),
    })
}

/// A schedule runs a program at most every [`MIN_INTERVAL_MINUTES`] minutes.
fn check_interval(d: &Definition, tz: &str, now: OffsetDateTime) -> Result<(), Error> {
    let v = crate::validate(d, tz, now)?;
    let mut at = now;
    let mut times = Vec::new();
    for _ in 0..4 {
        match crate::next_run(&v, at) {
            Some(t) => {
                times.push(t);
                at = t;
            }
            None => break,
        }
    }
    let close = times
        .windows(2)
        .any(|w| w[1] - w[0] < time::Duration::minutes(MIN_INTERVAL_MINUTES));
    if close {
        return Err(Error::field("schedule", "too_frequent"));
    }
    Ok(())
}

async fn insert_version(
    tx: &mut Tx,
    automation_id: Uuid,
    version: i32,
    d: &Draft,
    reason: Option<&str>,
) -> Result<Version, Error> {
    let permissions = serde_json::to_value(&d.permissions).map_err(Error::internal)?;
    let uses = serde_json::to_value(&d.uses).map_err(Error::internal)?;
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "INSERT INTO automation_scripts (id, tenant_id, user_id, automation_id, version, language, code, sites, summary,
            wake_prompt, max_wakes_per_day, permissions, reason, place, minutes, uses, tests)
         VALUES ($1, app_tenant(), app_user(), $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15) RETURNING {COLUMNS}"
    )))
    .bind(Uuid::now_v7())
    .bind(automation_id)
    .bind(version)
    .bind(&d.language)
    .bind(&d.code)
    .bind(&d.sites)
    .bind(&d.summary)
    .bind(&d.wake_prompt)
    .bind(d.max_wakes_per_day.unwrap_or(0))
    .bind(permissions)
    .bind(reason)
    .bind(d.place)
    .bind(d.minutes.unwrap_or(1))
    .bind(uses)
    .bind(&d.tests)
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)
}

/// Creates a script automation for the caller, written by the assistant: version 1 waits for the
/// person's approval, and nothing runs before it. `d.action` is ignored (always `script`).
/// `alert`: the program watches something and tells the person (ADR-0068).
pub async fn create(
    tx: &mut Tx,
    d: &Definition,
    draft: &Draft,
    now: OffsetDateTime,
    alert: bool,
) -> Result<(Automation, Version), Error> {
    let draft = check(draft)?;
    let mut d = d.clone();
    d.action = Action::Script;
    d.action_config = json!({});
    if !matches!(d.trigger, Trigger::Schedule | Trigger::Once | Trigger::Manual) {
        return Err(Error::field("trigger", "invalid"));
    }
    let tz = crate::user_timezone(tx).await?;
    check_interval(&d, &tz, now)?;
    let purpose = if alert {
        crate::Purpose::Alert
    } else {
        crate::Purpose::Automation
    };
    let a = crate::create_for(tx, &d, true, now, purpose).await?;
    let v = insert_version(tx, a.id, 1, &draft, None).await?;
    Ok((a, v))
}

/// A new version of the program, waiting for the person's approval. A version that was still
/// waiting is replaced; the approved one keeps running until the new one is approved. `reason`: why there is
/// one, when nobody asked.
pub async fn propose(
    tx: &mut Tx,
    automation_id: Uuid,
    draft: &Draft,
    reason: Option<&str>,
) -> Result<Version, Error> {
    let a = crate::get(tx, automation_id).await?;
    if a.action != Action::Script {
        return Err(Error::field("automation_id", "not_a_script"));
    }
    let draft = check(draft)?;
    sqlx::query(
        "UPDATE automation_scripts SET status = 'superseded', decided_at = now()
         WHERE automation_id = $1 AND status = 'pending'",
    )
    .bind(automation_id)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    answered(tx, automation_id).await?;
    let last: Option<i32> =
        sqlx::query_scalar("SELECT max(version) FROM automation_scripts WHERE automation_id = $1")
            .bind(automation_id)
            .fetch_one(&mut **tx)
            .await
            .map_err(db_err)?;
    insert_version(tx, automation_id, last.unwrap_or(0) + 1, &draft, reason).await
}

/// Every version of one of the caller's automations, newest first.
pub async fn versions(tx: &mut Tx, automation_id: Uuid) -> Result<Vec<Version>, Error> {
    crate::get(tx, automation_id).await?;
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM automation_scripts WHERE automation_id = $1 ORDER BY version DESC LIMIT 50"
    )))
    .bind(automation_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

/// One version, by its number, of one of the caller's automations; the newest when `None`.
pub async fn version(tx: &mut Tx, automation_id: Uuid, number: Option<i32>) -> Result<Version, Error> {
    let all = versions(tx, automation_id).await?;
    match number {
        Some(n) => all.into_iter().find(|v| v.version == n),
        None => all.into_iter().next(),
    }
    .ok_or_else(Error::not_found)
}

/// The version that runs, if one was approved.
pub async fn approved(tx: &mut Tx, automation_id: Uuid) -> Result<Option<Version>, Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM automation_scripts s
         WHERE s.id = (SELECT script_id FROM automations WHERE id = $1 AND user_id = app_user())"
    )))
    .bind(automation_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)
}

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

/// The version that waited is decided, or replaced: its notification is read.
async fn answered(tx: &mut Tx, automation_id: Uuid) -> Result<(), Error> {
    bragnan_notify::follow::settled_about(tx, "automation.approval", automation_id).await
}

async fn pending(tx: &mut Tx, automation_id: Uuid, version_id: Uuid) -> Result<Version, Error> {
    crate::get(tx, automation_id).await?;
    let v: Version = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM automation_scripts WHERE id = $1 AND automation_id = $2 FOR UPDATE"
    )))
    .bind(version_id)
    .bind(automation_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?
    .ok_or_else(Error::not_found)?;
    if v.status != "pending" {
        return Err(Error::new(
            ErrorKind::Conflict,
            "This version was already answered.",
        ));
    }
    Ok(v)
}

/// The person approves a version: it runs from now on, with its sites and permissions; the
/// version that ran before is kept in the history. Only the person calls this (API, user session);
/// never a tool. Audited.
pub async fn approve(
    tx: &mut Tx,
    scope: Scope,
    automation_id: Uuid,
    version_id: Uuid,
    now: OffsetDateTime,
) -> Result<Automation, Error> {
    let v = pending(tx, automation_id, version_id).await?;
    make_it_run(tx, scope, &v, now, false).await
}

/// A version goes no further than another: no other site, no more wakes, the same request to the
/// assistant, the same place or the sandbox, no longer, no permission and no use of Bragnan that the other had not.
pub fn within(v: &Version, approved: &Version) -> bool {
    let permissions = |v: &Version| serde_json::from_value::<Vec<Permission>>(v.permissions.clone());
    let (Ok(asked), Ok(given)) = (permissions(v), permissions(approved)) else {
        return false;
    };
    let mut left = given;
    let (Ok(uses), Ok(used)) = (v.uses(), approved.uses()) else {
        return false;
    };
    uses::within(&uses, &used)
        && v.sites.iter().all(|s| approved.sites.contains(s))
        && (v.place == Place::Sandbox || v.place == approved.place)
        && v.minutes <= approved.minutes
        && v.max_wakes_per_day <= approved.max_wakes_per_day
        && (v.max_wakes_per_day == 0 || v.wake_prompt == approved.wake_prompt)
        && asked.iter().all(|p| {
            // Each one given counts once: two of the same would be twice as much.
            let same = left
                .iter()
                .position(|g| g.tool == p.tool && g.label == p.label && p.per_day <= g.per_day);
            same.map(|i| left.swap_remove(i)).is_some()
        })
}

/// The person lets the next versions run without asking them, or takes it back. Only the person
/// calls this, once they have approved a version: it is what the next ones are compared with. Audited.
pub async fn set_always(
    tx: &mut Tx,
    scope: Scope,
    automation_id: Uuid,
    always: bool,
) -> Result<Automation, Error> {
    crate::get(tx, automation_id).await?;
    if always && approved(tx, automation_id).await?.is_none() {
        return Err(Error::new(
            ErrorKind::Conflict,
            "Approve a version of the program first.",
        ));
    }
    sqlx::query("UPDATE automations SET script_always = $2, updated_at = now() WHERE id = $1")
        .bind(automation_id)
        .bind(always)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    audit(
        tx,
        entry(
            scope,
            "automation.script.always",
            automation_id,
            json!({ "always": always }),
        ),
    )
    .await?;
    crate::get(tx, automation_id).await
}

/// The person need not answer this version, once its test passes: they said so for this automation, and
/// it goes no further than the one that runs. A version that nobody asked for (a repair Bragnan wrote by itself,
/// ADR-0194) always waits for them, and so does its test: it was written from what websites answered.
pub async fn needs_only_its_test(tx: &mut Tx, v: &Version) -> Result<bool, Error> {
    if v.reason.is_some() {
        return Ok(false);
    }
    let always: Option<bool> = sqlx::query_scalar(
        "SELECT script_always FROM automations WHERE id = $1 AND user_id = app_user() FOR UPDATE",
    )
    .bind(v.automation_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(always == Some(true)
        && approved(tx, v.automation_id)
            .await?
            .is_some_and(|a| within(v, &a)))
}

/// Makes a version run whose test has just passed, when the person need not answer it; `None` when it
/// waits for them, or when it was answered or replaced meanwhile. Audited as such.
pub async fn run_once_tested(
    tx: &mut Tx,
    scope: Scope,
    automation_id: Uuid,
    version_id: Uuid,
    now: OffsetDateTime,
) -> Result<Option<Automation>, Error> {
    let v = match pending(tx, automation_id, version_id).await {
        Ok(v) => v,
        Err(e) if e.kind == ErrorKind::Conflict => return Ok(None),
        Err(e) => return Err(e),
    };
    let passed = v.test.as_ref().is_some_and(|t| t["ok"] == true);
    if !passed || !needs_only_its_test(tx, &v).await? {
        return Ok(None);
    }
    make_it_run(tx, scope, &v, now, true).await.map(Some)
}

async fn make_it_run(
    tx: &mut Tx,
    scope: Scope,
    v: &Version,
    now: OffsetDateTime,
    alone: bool,
) -> Result<Automation, Error> {
    let (automation_id, version_id) = (v.automation_id, v.id);
    sqlx::query(
        "UPDATE automation_scripts SET status = 'superseded'
         WHERE automation_id = $1 AND status = 'approved'",
    )
    .bind(automation_id)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    sqlx::query("UPDATE automation_scripts SET status = 'approved', decided_at = $2 WHERE id = $1")
        .bind(version_id)
        .bind(now)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    answered(tx, automation_id).await?;
    let a = crate::get(tx, automation_id).await?;
    // Occurrences waited for the approval: the next one is computed from now.
    let next = if a.status == Status::Active {
        let tz = crate::user_timezone(tx).await?;
        let mut d = crate::definition_of(&a);
        if a.trigger == Trigger::Once && a.run_at.is_some_and(|t| t <= now) {
            d.run_at = None;
        }
        crate::validate(&d, &tz, now)
            .ok()
            .and_then(|valid| crate::next_run(&valid, now))
    } else {
        None
    };
    sqlx::query("UPDATE automations SET script_id = $2, next_run_at = $3, updated_at = now() WHERE id = $1")
        .bind(automation_id)
        .bind(version_id)
        .bind(next)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    let metadata = json!({
        "version": v.version, "sites": v.sites, "permissions": v.permissions, "uses": v.uses,
        "max_wakes_per_day": v.max_wakes_per_day,
        // Without the person: they had said that the next versions need no answer.
        "alone": alone,
    });
    audit(
        tx,
        entry(scope, "automation.script.approve", automation_id, metadata),
    )
    .await?;
    crate::later::look_again(tx, automation_id, now).await?;
    // Paused because the program before kept failing: this one is there to run.
    if a.gave_up && a.status == Status::Paused && a.trigger != Trigger::Once {
        return crate::set_paused(tx, automation_id, false, now).await;
    }
    crate::get(tx, automation_id).await
}

/// The person declines a version: it never runs. Audited.
pub async fn reject(
    tx: &mut Tx,
    scope: Scope,
    automation_id: Uuid,
    version_id: Uuid,
) -> Result<Version, Error> {
    let v = pending(tx, automation_id, version_id).await?;
    sqlx::query("UPDATE automation_scripts SET status = 'rejected', decided_at = now() WHERE id = $1")
        .bind(version_id)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    answered(tx, automation_id).await?;
    let metadata = json!({ "version": v.version });
    audit(
        tx,
        entry(scope, "automation.script.reject", automation_id, metadata),
    )
    .await?;
    version(tx, automation_id, Some(v.version)).await
}

/// Keeps the assistant's last test of a version, for the person to see before approving.
pub async fn record_test(tx: &mut Tx, version_id: Uuid, test: &Value) -> Result<(), Error> {
    sqlx::query("UPDATE automation_scripts SET test = $2 WHERE id = $1")
        .bind(version_id)
        .bind(test)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    Ok(())
}

/// Keeps the tests written for a version with it (ADR-0294): its code does not change, nor what the person approved.
pub async fn keep_tests(tx: &mut Tx, version_id: Uuid, tests: &str) -> Result<(), Error> {
    let mut errors = Vec::new();
    let tests = tests_of(Some(tests), &mut errors);
    if !errors.is_empty() {
        return Err(Error::validation(errors));
    }
    sqlx::query("UPDATE automation_scripts SET tests = $2 WHERE id = $1")
        .bind(version_id)
        .bind(tests)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    Ok(())
}

/// Changes only when a script automation runs (the person, from the panel): the program and its
/// permissions stay approved. Schedules more frequent than [`MIN_INTERVAL_MINUTES`] are refused.
pub async fn set_schedule(
    tx: &mut Tx,
    id: Uuid,
    schedule_kind: &str,
    schedule: &str,
    timezone: Option<&str>,
    now: OffsetDateTime,
) -> Result<Automation, Error> {
    let a = crate::get(tx, id).await?;
    let mut d = crate::definition_of(&a);
    d.trigger = Trigger::Schedule;
    d.schedule_kind = Some(schedule_kind.to_owned());
    d.schedule = Some(schedule.to_owned());
    d.run_at = None;
    d.starts_at = None;
    if let Some(tz) = timezone {
        d.timezone = Some(tz.to_owned());
    }
    if a.action == Action::Script {
        let tz = crate::user_timezone(tx).await?;
        check_interval(&d, &tz, now)?;
    }
    crate::update(tx, id, &d, now).await
}

/// The sites a run may reach: the approved ones that the instance's own list allows too (`None`:
/// the instance leaves it to the sandbox's controller, which checks its own list anyway).
pub fn allowed_sites(approved: &[String], instance: Option<&[String]>) -> Vec<String> {
    let rules = instance.map(|list| bragnan_net::proxy::Rules::from_sites(list).unwrap_or_default());
    approved
        .iter()
        .filter(|s| {
            rules
                .as_ref()
                .is_none_or(|r| r.decide(s, 443).is_ok() || r.decide(s, 80).is_ok())
        })
        .cloned()
        .collect()
}

/// The sandbox request for one run of a version: no network without sites, and only its sites.
pub fn request(
    language: &str,
    code: &str,
    sites: &[String],
    state: &Value,
    input: &Value,
    minutes: i16,
) -> RunRequest {
    let file = |name: &str, v: &Value| InputFile {
        name: name.into(),
        content_base64: STANDARD.encode(v.to_string()),
    };
    RunRequest {
        language: if language == "node" {
            Language::Node
        } else {
            Language::Python
        },
        code: code.to_owned(),
        files: vec![file("state.json", state), file("input.json", input)],
        timeout_secs: Some(TIMEOUT_SECS * u32::from(minutes.max(1).unsigned_abs())),
        network: !sites.is_empty(),
        allow: (!sites.is_empty()).then(|| sites.to_vec()),
        out: None,
    }
}

/// How a run ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum End {
    Nothing,
    Notify,
    Wake,
}

impl End {
    pub fn as_str(self) -> &'static str {
        match self {
            End::Nothing => "nothing",
            End::Notify => "notify",
            End::Wake => "wake",
        }
    }
}

/// What a run produced.
#[derive(Debug, Clone, PartialEq)]
pub struct Reading {
    pub end: End,
    /// The state to keep; `None` keeps the previous one.
    pub state: Option<Value>,
    pub title: Option<String>,
    pub message: Option<String>,
    pub data: Option<Value>,
    /// What it printed, cut, for the history.
    pub log: String,
    /// It reached at least one site: what it hands on is outside content (ADR-0039).
    pub reached_internet: bool,
}

fn clip(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_owned();
    }
    let mut out: String = s.chars().take(max.saturating_sub(1)).collect();
    out.push('…');
    out
}

/// The run's output for the history: standard output, then errors, cut.
pub fn log_of(r: &RunResult) -> String {
    let mut log = r.stdout.trim_end().to_owned();
    if !r.stderr.trim().is_empty() {
        if !log.is_empty() {
            log.push('\n');
        }
        log.push_str(r.stderr.trim_end());
    }
    // The end matters most when a program fails: keep the last characters.
    let n = log.chars().count();
    if n > LOG_MAX {
        log = format!("…{}", log.chars().skip(n - (LOG_MAX - 1)).collect::<String>());
    }
    log
}

/// Whether a program reached at least one site. Beside a workshop nothing says which: it is taken for having
/// done it as soon as it may.
pub fn reached(r: &RunResult) -> bool {
    r.network.iter().any(|d| d.refused.is_none())
}

/// Reads a run's result; the error is the code kept in the history.
pub fn read(r: &RunResult) -> Result<Reading, &'static str> {
    match r.outcome {
        Outcome::TimedOut => return Err("script_timeout"),
        Outcome::Killed => return Err("script_killed"),
        Outcome::Exited if r.exit_code != Some(0) => return Err("script_error"),
        Outcome::Exited => {}
    }
    let reached_internet = reached(r);
    let log = log_of(r);
    let Some(file) = r.files.iter().find(|f| f.name == "result.json") else {
        return Ok(Reading {
            end: End::Nothing,
            state: None,
            title: None,
            message: None,
            data: None,
            log,
            reached_internet,
        });
    };
    let v: Value = file
        .content_base64
        .as_deref()
        .and_then(|b| STANDARD.decode(b).ok())
        .and_then(|b| serde_json::from_slice(&b).ok())
        .ok_or("result_invalid")?;
    let end = match v.get("end").and_then(Value::as_str).unwrap_or("nothing") {
        "nothing" => End::Nothing,
        "notify" => End::Notify,
        "wake" => End::Wake,
        _ => return Err("result_invalid"),
    };
    let state = match v.get("state") {
        None | Some(Value::Null) => None,
        Some(s @ Value::Object(_)) => {
            if s.to_string().len() > MAX_STATE {
                return Err("state_too_large");
            }
            Some(s.clone())
        }
        Some(_) => return Err("result_invalid"),
    };
    let text = |k: &str, max: usize| {
        v.get(k)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| clip(s, max))
    };
    let data = v.get("data").filter(|d| !d.is_null()).cloned();
    if data.as_ref().is_some_and(|d| d.to_string().len() > MAX_STATE) {
        return Err("result_invalid");
    }
    Ok(Reading {
        end,
        state,
        title: text("title", 200),
        message: text("message", 2000),
        data,
        log,
        reached_internet,
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use bragnan_sandbox::{NetworkUse, OutputFile};

    fn draft() -> Draft {
        Draft {
            language: "python".into(),
            code: "print(1)".into(),
            tests: None,
            sites: vec![
                "https://www.shop.example/ps5?x=1".into(),
                "api.shop.example".into(),
            ],
            summary: "Watches the PS5 page.".into(),
            wake_prompt: None,
            max_wakes_per_day: None,
            permissions: vec![],
            uses: vec![],
            place: Place::Sandbox,
            minutes: None,
        }
    }

    fn codes(e: Error) -> Vec<(String, String)> {
        e.fields.into_iter().map(|f| (f.field, f.code)).collect()
    }

    #[test]
    fn sites_are_exact_host_names() {
        assert_eq!(
            normalize_site("https://Shop.Example./a").as_deref(),
            Some("shop.example")
        );
        for bad in [
            "*",
            "*.shop.example",
            "10.0.0.1",
            "shop.example:8080",
            "localhost",
            "",
            "a..b",
            "1.2.3.4",
        ] {
            assert_eq!(normalize_site(bad), None, "{bad}");
        }
        let d = check(&draft()).unwrap();
        assert_eq!(d.sites, ["www.shop.example", "api.shop.example"]);
        let mut wild = draft();
        wild.sites.push("*.evil.example".into());
        assert_eq!(
            codes(check(&wild).unwrap_err()),
            [("sites".into(), "invalid".into())]
        );
        let mut many = draft();
        many.sites = (0..21).map(|i| format!("s{i}.example")).collect();
        assert_eq!(
            codes(check(&many).unwrap_err()),
            [("sites".into(), "too_many".into())]
        );
    }

    #[test]
    fn permissions_are_limited_and_need_wakes() {
        let mut d = draft();
        d.permissions = vec![Permission {
            tool: "browser_act".into(),
            per_day: 10,
            label: "Job applications".into(),
        }];
        assert_eq!(
            codes(check(&d).unwrap_err()),
            [("permissions".into(), "needs_wakes".into())]
        );
        d.max_wakes_per_day = Some(10);
        assert_eq!(
            codes(check(&d).unwrap_err()),
            [("wake_prompt".into(), "required".into())]
        );
        d.wake_prompt = Some("Apply to this offer.".into());
        assert_eq!(check(&d).unwrap().permissions.len(), 1);
        d.permissions[0].tool = "mail_send".into();
        assert!(codes(check(&d).unwrap_err()).contains(&("permissions".into(), "tool".into())));
        d.permissions[0].tool = "browser_act".into();
        d.permissions[0].per_day = 500;
        assert!(codes(check(&d).unwrap_err()).contains(&("permissions".into(), "out_of_range".into())));
        d.max_wakes_per_day = Some(25);
        assert!(codes(check(&d).unwrap_err()).contains(&("max_wakes_per_day".into(), "out_of_range".into())));
    }

    #[test]
    fn a_program_beside_the_workshop_may_take_longer() {
        let mut d = draft();
        d.minutes = Some(20);
        assert_eq!(
            check(&d).unwrap().minutes,
            Some(1),
            "a minute in the sandbox, whatever is asked"
        );
        d.place = Place::Workshop;
        assert_eq!(check(&d).unwrap().minutes, Some(20));
        d.minutes = None;
        assert_eq!(check(&d).unwrap().minutes, Some(USUAL_MINUTES));
        d.minutes = Some(31);
        assert_eq!(
            codes(check(&d).unwrap_err()),
            [("minutes".into(), "out_of_range".into())]
        );
    }

    #[test]
    fn the_instance_list_narrows_the_sites() {
        let approved = vec!["www.shop.example".to_owned(), "jobs.example".to_owned()];
        assert_eq!(allowed_sites(&approved, None), approved);
        let instance = vec!["*.shop.example".to_owned()];
        assert_eq!(allowed_sites(&approved, Some(&instance)), ["www.shop.example"]);
        assert!(allowed_sites(&approved, Some(&[])).is_empty());
        let r = request("python", "x", &[], &json!({}), &json!({}), 1);
        assert!(!r.network && r.allow.is_none());
        let r = request("node", "x", &approved, &json!({"seen": 1}), &json!({}), 5);
        assert!(r.network);
        assert_eq!(r.allow.as_deref(), Some(&approved[..]));
        assert_eq!((r.language, r.timeout_secs), (Language::Node, Some(300)));
        assert_eq!(r.files[0].content_base64, STANDARD.encode(r#"{"seen":1}"#));
    }

    fn result(exit: i32, files: Vec<(&str, &str)>) -> RunResult {
        RunResult {
            outcome: Outcome::Exited,
            exit_code: Some(exit),
            stdout: "checked\n".into(),
            stderr: String::new(),
            stdout_truncated: false,
            stderr_truncated: false,
            files: files
                .into_iter()
                .map(|(n, c)| OutputFile {
                    name: n.into(),
                    size: c.len() as u64,
                    content_base64: Some(STANDARD.encode(c)),
                })
                .collect(),
            duration_ms: 5,
            isolation: "container".into(),
            network: vec![NetworkUse {
                host: "www.shop.example".into(),
                port: 443,
                refused: None,
                sent: 1,
                received: 2,
            }],
        }
    }

    #[test]
    fn results_are_read_with_their_caps() {
        let r = read(&result(0, vec![])).unwrap();
        assert_eq!((r.end, r.state, r.log.as_str()), (End::Nothing, None, "checked"));
        assert!(r.reached_internet);
        let r = read(&result(
            0,
            vec![(
                "result.json",
                r#"{"end":"notify","title":"In stock","message":"Go","state":{"n":1}}"#,
            )],
        ))
        .unwrap();
        assert_eq!(r.end, End::Notify);
        assert_eq!(r.title.as_deref(), Some("In stock"));
        assert_eq!(r.state, Some(json!({"n": 1})));
        assert_eq!(read(&result(1, vec![])), Err("script_error"));
        assert_eq!(
            read(&result(0, vec![("result.json", "not json")])),
            Err("result_invalid")
        );
        assert_eq!(
            read(&result(0, vec![("result.json", r#"{"end":"explode"}"#)])),
            Err("result_invalid")
        );
        let big = format!(r#"{{"state":{{"x":"{}"}}}}"#, "a".repeat(MAX_STATE));
        assert_eq!(
            read(&result(0, vec![("result.json", &big)])),
            Err("state_too_large")
        );
        let mut long = result(1, vec![]);
        long.stderr = "e".repeat(LOG_MAX * 2);
        assert_eq!(log_of(&long).chars().count(), LOG_MAX);
    }
}
