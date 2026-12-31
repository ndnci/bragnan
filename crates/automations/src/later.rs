//! What an automation does later (ADR-0282): the end of a work that its run puts off to a better time, and what a program
//! found when the assistant could not be woken. Both are a run of the same automation, with its rights, its budget and its
//! pause, that waits for its time: never a new automation. It ends by itself: a work is put off [`TIMES`] times in a row at
//! most, [`WAITING`] at once, [`MOST_DAYS`] days ahead; what was found waits [`KEPT_DAYS`] days at most.

use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{Tx, db_err, sqlx};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::PgPool;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::{AutomationRun, RunStatus, from_jiff, get_run, schedule, to_jiff};

/// What started such a run.
pub const TRIGGER: &str = "later";
/// Why one is cancelled when its request puts its work off again: it is not shown.
pub(crate) const REPLACED: &str = "replaced";
/// How far ahead a work is put off, in days.
pub const MOST_DAYS: i64 = 7;
/// How soon: the engine passes every minute.
const SOONEST: Duration = Duration::minutes(1);
/// How many times in a row the same work is put off.
pub const TIMES: i64 = 3;
/// How many wait at once for one automation.
pub const WAITING: i64 = 5;
/// Characters of what the assistant writes for itself.
pub const MAX_NOTE: usize = 4000;
/// How long what a program found waits for its turn, in days.
pub const KEPT_DAYS: i64 = 31;
/// Findings kept together for one wake, the last ones, and their characters.
const MOST_FOUND: usize = 20;
const FOUND_CHARS: usize = 14_000;

/// The end of a work, put off by the run that began it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Finish {
    /// What is left to do, written by the assistant for itself.
    pub note: String,
    /// How many times in a row it was put off.
    pub times: i64,
}

/// What a program found, while the assistant could not be woken.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Found {
    pub each: Vec<Value>,
    /// Older ones that no longer fit.
    #[serde(default)]
    pub dropped: i64,
}

impl Found {
    fn add(&mut self, one: Value) {
        self.each.push(one);
        let long = |all: &[Value]| all.iter().map(|v| v.to_string().len()).sum::<usize>() > FOUND_CHARS;
        while self.each.len() > 1 && (self.each.len() > MOST_FOUND || long(&self.each)) {
            self.each.remove(0);
            self.dropped += 1;
        }
    }
}

/// Whether what a program found may go past the limit of the day: the person asked for it, or it waits for another reason.
pub(crate) fn asked_for(why: Option<&str>) -> bool {
    !matches!(why, Some("wake_limit" | "budget"))
}

/// What such a run has to do.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Work {
    Finish(Finish),
    Found(Found),
    /// The same request once more, word for word: the person starts again one that failed.
    Same(String),
}

impl Work {
    pub fn of(input: Option<&Value>) -> Option<Self> {
        serde_json::from_value(input?.clone()).ok()
    }
}

/// The run that the request `run` (or the one it helps) belongs to.
#[derive(sqlx::FromRow)]
struct Before {
    id: Uuid,
    automation_id: Uuid,
    trigger: String,
    input: Option<Value>,
    ending: Option<String>,
    script_version: Option<i32>,
    outside_content: bool,
}

async fn before(tx: &mut Tx, run: Uuid) -> Result<Option<Before>, Error> {
    sqlx::query_as(
        "SELECT ar.id, ar.automation_id, ar.trigger, ar.input, ar.ending, ar.script_version, ar.outside_content
         FROM runs r LEFT JOIN runs p ON p.id = r.parent_run_id
         JOIN automation_runs ar ON ar.id = coalesce(p.automation_run_id, r.automation_run_id)
         WHERE r.id = $1 AND ar.user_id = app_user()",
    )
    .bind(run)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)
}

/// Whether the request is the work of an automation, which can put its end off.
pub async fn can(tx: &mut Tx, run: Uuid) -> Result<bool, Error> {
    Ok(before(tx, run).await?.is_some())
}

/// Puts off the end of the work that the request `run` does. Said again by the same request, it takes the place of what it
/// said before. `outside`: the request read something from outside, which the note may carry.
pub async fn finish(
    tx: &mut Tx,
    run: Uuid,
    at: OffsetDateTime,
    note: &str,
    outside: bool,
    now: OffsetDateTime,
) -> Result<AutomationRun, Error> {
    let note = note.trim();
    if note.is_empty() {
        return Err(Error::field("note", "required"));
    }
    if note.chars().count() > MAX_NOTE {
        return Err(Error::field("note", "too_long"));
    }
    if at < now + SOONEST {
        return Err(Error::field("at", "past"));
    }
    if at > now + Duration::days(MOST_DAYS) {
        return Err(Error::field("at", "too_far"));
    }
    let Some(b) = before(tx, run).await? else {
        return Err(Error::new(
            ErrorKind::Conflict,
            "this request is not the work of an automation",
        ));
    };
    let times = match (b.trigger.as_str(), Work::of(b.input.as_ref())) {
        (TRIGGER, Some(Work::Finish(f))) => f.times + 1,
        _ => 1,
    };
    if times > TIMES {
        return Err(Error::new(
            ErrorKind::Conflict,
            format!(
                "this work was already put off {TIMES} times in a row: do it now, or tell the user what is left"
            ),
        ));
    }
    // Said twice in one request, the last one counts: what waited is replaced, and no longer shown.
    let key = format!("{TRIGGER}:{}:", b.id);
    let replaced = sqlx::query(
        "UPDATE automation_runs SET status = 'cancelled', error_code = $3, finished_at = $4
         WHERE automation_id = $1 AND starts_with(dedup_key, $2) AND status = 'queued'",
    )
    .bind(b.automation_id)
    .bind(&key)
    .bind(REPLACED)
    .bind(now)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?
    .rows_affected();
    let (before, waiting): (i64, i64) = sqlx::query_as(
        "SELECT count(*) FILTER (WHERE starts_with(dedup_key, $3)), count(*) FILTER (WHERE status = 'queued')
         FROM automation_runs WHERE automation_id = $1 AND trigger = $2",
    )
    .bind(b.automation_id)
    .bind(TRIGGER)
    .bind(&key)
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)?;
    if before > 0 && replaced == 0 {
        return Err(Error::new(
            ErrorKind::Conflict,
            "what this request put off has already begun",
        ));
    }
    if waiting >= WAITING {
        return Err(Error::new(
            ErrorKind::Conflict,
            format!(
                "{WAITING} works of this automation already wait for their time: do this one now, or tell the user what is left"
            ),
        ));
    }
    let input = json!(Work::Finish(Finish {
        note: note.to_owned(),
        times,
    }));
    // The rights that the approved program gave go with its work (`ending`), and so does what it read outside.
    let id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO automation_runs (id, tenant_id, automation_id, user_id, trigger, scheduled_for, next_attempt_at, dedup_key,
                input, ending, script_version, outside_content)
         VALUES ($1, app_tenant(), $2, app_user(), $3, $4, $4, $5, $6, $7, $8, $9)",
    )
    .bind(id)
    .bind(b.automation_id)
    .bind(TRIGGER)
    .bind(at)
    .bind(format!("{key}{before}"))
    .bind(input)
    .bind(b.ending.filter(|e| e == "wake"))
    .bind(b.script_version)
    .bind(b.outside_content || outside)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    get_run(tx, id).await
}

/// Starts now what waits for its time, because the person asks for it: without a reason to wait any more, the limit of the
/// day does not hold it back (`asked_for`).
pub async fn start_now(tx: &mut Tx, id: Uuid, now: OffsetDateTime) -> Result<AutomationRun, Error> {
    let r = get_run(tx, id).await?;
    if r.trigger != TRIGGER || r.status != RunStatus::Queued {
        return Err(Error::new(
            ErrorKind::Conflict,
            "Only what waits for its time can start before it.",
        ));
    }
    sqlx::query(
        "UPDATE automation_runs SET next_attempt_at = $2, error_code = NULL WHERE id = $1 AND status = 'queued'",
    )
    .bind(id)
    .bind(now)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    get_run(tx, id).await
}

/// Starts again a request that a program woke or that was put off, and that did not end: running the automation again would
/// not find it a second time. Nothing for any other run.
pub(crate) async fn again(
    tx: &mut Tx,
    r: &AutomationRun,
    now: OffsetDateTime,
) -> Result<Option<AutomationRun>, Error> {
    let asked: Option<String> = sqlx::query_scalar(
        "SELECT m.content FROM runs r JOIN messages m ON m.id = r.input_message_id WHERE r.id = $1 AND r.user_id = app_user()",
    )
    .bind(r.run_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?;
    let input = match asked {
        Some(text) if r.ending.as_deref() == Some("wake") || r.trigger == TRIGGER => {
            Some(json!(Work::Same(text)))
        }
        _ if r.trigger == TRIGGER => {
            sqlx::query_scalar::<_, Option<Value>>("SELECT input FROM automation_runs WHERE id = $1")
                .bind(r.id)
                .fetch_one(&mut **tx)
                .await
                .map_err(db_err)?
        }
        _ => None,
    };
    let Some(input) = input else { return Ok(None) };
    let id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO automation_runs (id, tenant_id, automation_id, user_id, trigger, scheduled_for, next_attempt_at, dedup_key,
                input, ending, script_version, outside_content)
         SELECT $1, tenant_id, automation_id, user_id, $3, $4, $4, $5, $6, CASE WHEN ending = 'wake' THEN ending END,
                script_version, outside_content
         FROM automation_runs WHERE id = $2",
    )
    .bind(id)
    .bind(r.id)
    .bind(TRIGGER)
    .bind(now)
    // A double click does not start it twice.
    .bind(format!("{TRIGGER}:again:{}:{}", r.id, now.unix_timestamp()))
    .bind(input)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    get_run(tx, id).await.map(Some)
}

/// The next midnight where the automation lives: the limits of a day begin again.
pub(crate) fn tomorrow(now: OffsetDateTime, timezone: &str) -> OffsetDateTime {
    let zone = schedule::zone(timezone).unwrap_or(jiff::tz::TimeZone::UTC);
    to_jiff(now)
        .to_zoned_datetime(zone.clone())
        .date()
        .tomorrow()
        .ok()
        .and_then(|day| day.at(0, 0, 0, 0).to_zoned_datetime(zone).ok())
        .map(|z| from_jiff(z.timestamp()))
        .unwrap_or(now + Duration::days(1))
}

/// A program found something, and the assistant cannot be woken before `at`. The program will not find it again: it is kept,
/// with what already waits, for one wake.
pub(crate) async fn keep(
    pool: &PgPool,
    from: Uuid,
    found: Value,
    at: OffsetDateTime,
    why: &str,
) -> Result<Uuid, Error> {
    let mut tx = pool.begin().await.map_err(db_err)?;
    let there: Option<(Uuid, Option<Value>)> = sqlx::query_as(
        "SELECT w.id, w.input FROM automation_runs w JOIN automation_runs r ON r.automation_id = w.automation_id
         WHERE r.id = $1 AND w.trigger = $2 AND w.status = 'queued' AND w.input ? 'found' AND w.lease_until IS NULL
         ORDER BY w.created_at LIMIT 1 FOR UPDATE OF w",
    )
    .bind(from)
    .bind(TRIGGER)
    .fetch_optional(&mut *tx)
    .await
    .map_err(db_err)?;
    let mut all = match there.as_ref().map(|(_, input)| Work::of(input.as_ref())) {
        Some(Some(Work::Found(f))) => f,
        _ => Found::default(),
    };
    all.add(found);
    let input = json!(Work::Found(all));
    let id = match there {
        Some((id, _)) => {
            sqlx::query(
                "UPDATE automation_runs w SET input = $2, outside_content = w.outside_content OR r.outside_content
                 FROM automation_runs r WHERE w.id = $1 AND r.id = $3",
            )
            .bind(id)
            .bind(input)
            .bind(from)
            .execute(&mut *tx)
            .await
            .map_err(db_err)?;
            id
        }
        None => {
            let id = Uuid::now_v7();
            sqlx::query(
                "INSERT INTO automation_runs (id, tenant_id, automation_id, user_id, trigger, scheduled_for, next_attempt_at,
                        dedup_key, input, ending, script_version, outside_content, error_code)
                 SELECT $1, r.tenant_id, r.automation_id, r.user_id, $3, $4, $4, $5, $6, 'wake', r.script_version,
                        r.outside_content, $7
                 FROM automation_runs r WHERE r.id = $2",
            )
            .bind(id)
            .bind(from)
            .bind(TRIGGER)
            .bind(at)
            .bind(format!("{TRIGGER}:{from}"))
            .bind(input)
            .bind(why)
            .execute(&mut *tx)
            .await
            .map_err(db_err)?;
            id
        }
    };
    tx.commit().await.map_err(db_err)?;
    Ok(id)
}

/// A new version was approved, whose limit may be higher: what waits for its turn is looked at again at once.
pub(crate) async fn look_again(tx: &mut Tx, automation: Uuid, now: OffsetDateTime) -> Result<(), Error> {
    sqlx::query(
        "UPDATE automation_runs SET next_attempt_at = $3
         WHERE automation_id = $1 AND trigger = $2 AND status = 'queued' AND input ? 'found'",
    )
    .bind(automation)
    .bind(TRIGGER)
    .bind(now)
    .execute(&mut **tx)
    .await
    .map(|_| ())
    .map_err(db_err)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use time::macros::datetime;

    #[test]
    fn what_is_found_is_kept_within_bounds() {
        let mut f = Found::default();
        for n in 0..30 {
            f.add(json!({ "n": n }));
        }
        assert_eq!((f.each.len(), f.dropped), (MOST_FOUND, 10));
        assert_eq!(f.each.last().unwrap()["n"], 29, "the last ones stay");
        f.add(json!({ "text": "x".repeat(FOUND_CHARS + 1) }));
        assert_eq!(
            (f.each.len(), f.dropped),
            (1, 30),
            "one is always kept, however long"
        );
    }

    #[test]
    fn a_day_begins_again_where_the_automation_lives() {
        let now = datetime!(2026-12-31 05:00 UTC);
        assert_eq!(tomorrow(now, "Europe/Paris"), datetime!(2026-12-31 23:00 UTC));
        assert_eq!(tomorrow(now, "UTC"), datetime!(2027-01-01 00:00 UTC));
        // The day of the change of hour has 23 hours.
        assert_eq!(
            tomorrow(datetime!(2027-03-28 00:30 UTC), "Europe/Paris"),
            datetime!(2027-03-28 22:00 UTC)
        );
    }

    #[test]
    fn a_work_is_read_as_it_was_written() {
        let w = Work::Finish(Finish {
            note: "Publish it".into(),
            times: 1,
        });
        assert_eq!(Work::of(Some(&json!(w))), Some(w));
        assert_eq!(Work::of(Some(&json!({ "with": [] }))), None);
        assert_eq!(Work::of(None), None);
    }
}
