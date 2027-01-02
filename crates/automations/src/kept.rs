//! Texts that Bragnan keeps up to date on a page (ADR-0307): a person says what to write, how often, and the most it may
//! cost in a month; the assistant writes it again each time, and the page shows the last one. Each is an automation with the
//! `page` purpose and the `agent_run` action: the scheduler, the history and the budget are the automations' own.
//!
//! Nobody is told of a new text: it is on the page. And nothing is paid for nobody: one that no page shows any more is
//! paused, and one whose last [`UNSEEN`] texts were not looked at waits until its owner looks, who then gets a new one.
//!
//! A widget can show what any other automation of its owner last answered too: that one keeps its own rhythm and its messages.

use bragnan_core::error::{Error, ErrorKind, FieldError};
use bragnan_db::{Tx, db_err, sqlx};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::PgPool;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::brief::{Day, Said, clock};
use crate::{Action, Automation, CatchUp, Concurrency, Definition, Purpose, Status, Trigger};

/// The feature of the instance that allows it (contracts/features.json).
pub const FEATURE: &str = "kept_texts";
/// What is asked, in the person's words.
pub const MAX_ASKS: usize = 2000;
/// Texts written in a row that its owner did not look at, before it waits for them.
pub const UNSEEN: i64 = 3;
/// The rhythms within a day, in hours (`packages/client/src/kept.ts`).
pub const HOURS: [u8; 5] = [1, 2, 3, 6, 12];
/// The name of one that was given none is the beginning of what is asked.
const MAX_NAME: usize = 60;
/// The trigger of the text that is written because its owner is back.
const BACK: &str = "looked_at";

/// What a person chooses.
#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
#[schema(as = NewKeptText)]
pub struct NewKept {
    /// How it is called in the lists of automations. Left out: the beginning of what is asked.
    pub name: Option<String>,
    /// What to write, in their own words.
    #[schema(min_length = 1, max_length = 2000)]
    pub asks: String,
    /// Every 1, 2, 3, 6 or 12 hours. Without it: at `time`, on `days`.
    pub hours: Option<u8>,
    /// `HH:MM`, in the time zone of the profile.
    pub time: Option<String>,
    #[serde(default)]
    pub days: Vec<Day>,
    /// The most it may cost in a month, in millionths of the currency of the instance. There is always one.
    pub monthly_budget_micros: i64,
}

/// How often it is written.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Rhythm {
    hours: Option<u8>,
    time: Option<String>,
    #[serde(default)]
    days: Vec<Day>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = KeptTextState)]
pub enum State {
    On,
    /// By its owner, or because no page showed it any more.
    Paused,
    /// Bragnan paused it, because it kept failing.
    GaveUp,
    /// The most it may cost this month is spent.
    Spent,
}

/// A page that shows it.
#[derive(Debug, Clone, Serialize, sqlx::FromRow, utoipa::ToSchema)]
#[schema(as = KeptTextPage)]
pub struct Shown {
    pub id: Uuid,
    pub name: String,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
#[schema(as = KeptText)]
pub struct Kept {
    /// The automation it is: its history, its pause and "run now" are there.
    pub automation_id: Uuid,
    pub name: String,
    /// It was made for a page, and is changed there. Otherwise it is another automation of the person, with its own screen.
    pub own: bool,
    /// What is asked.
    pub asks: String,
    /// Written every so many hours; otherwise at `time`, on `days`. None of them for another automation.
    pub hours: Option<u8>,
    pub time: Option<String>,
    pub days: Vec<Day>,
    pub timezone: String,
    /// The most it may cost in a month, in millionths of the currency of the instance, and what it cost in this one.
    pub monthly_budget_micros: Option<i64>,
    pub spent_micros: i64,
    pub state: State,
    /// One is being written now.
    pub writing: bool,
    /// Why the last one could not be written, when nothing was written since.
    pub failed: Option<String>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub next_at: Option<OffsetDateTime>,
    pub last: Option<Said>,
    /// The pages of the person that show it.
    pub pages: Vec<Shown>,
}

fn fe(field: &str, code: &str) -> FieldError {
    FieldError {
        field: field.into(),
        code: code.into(),
    }
}

/// What is kept of the choices, its name and the rule of its schedule.
fn checked(k: &NewKept) -> Result<(Rhythm, String, String), Error> {
    let mut errors = Vec::new();
    let asks = k.asks.trim();
    if asks.is_empty() {
        errors.push(fe("asks", "required"));
    } else if asks.chars().count() > MAX_ASKS {
        errors.push(fe("asks", "too_long"));
    }
    if k.monthly_budget_micros <= 0 {
        errors.push(fe("monthly_budget_micros", "required"));
    }
    let mut rhythm = Rhythm::default();
    let mut rule = String::new();
    match (k.hours, k.time.as_deref().and_then(clock)) {
        (Some(hours), _) if HOURS.contains(&hours) => {
            rule = format!("FREQ=HOURLY;INTERVAL={hours}");
            rhythm.hours = Some(hours);
        }
        (Some(_), _) => errors.push(fe("hours", "invalid")),
        (None, None) => errors.push(fe("time", "invalid")),
        (None, Some((h, m))) => {
            let mut days = k.days.clone();
            days.sort_unstable();
            days.dedup();
            if days.is_empty() {
                errors.push(fe("days", "required"));
            }
            let by: Vec<&str> = days.iter().map(|d| d.rule()).collect();
            rule = format!("FREQ=WEEKLY;BYDAY={};BYHOUR={h};BYMINUTE={m}", by.join(","));
            rhythm.time = Some(format!("{h:02}:{m:02}"));
            rhythm.days = days;
        }
    }
    if !errors.is_empty() {
        return Err(Error::validation(errors));
    }
    let name = k
        .name
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .or_else(|| asks.lines().next())
        .unwrap_or(asks);
    let name = match name.char_indices().nth(MAX_NAME) {
        Some((at, _)) => format!("{}…", name[..at].trim_end()),
        None => name.to_owned(),
    };
    Ok((rhythm, name, rule))
}

/// The rhythm that a rule says, when it is one of those a page offers.
pub fn rhythm(rule: &str) -> Option<(Option<u8>, Option<String>, Vec<Day>)> {
    let (mut freq, mut every, mut hour, mut minute, mut by) = ("", 1, None, Some(0), Vec::new());
    for part in rule.trim().trim_start_matches("RRULE:").split(';') {
        let (key, value) = part.split_once('=')?;
        match key {
            "FREQ" => freq = value,
            "INTERVAL" => every = value.parse::<u8>().ok()?,
            "BYHOUR" => hour = Some(value.parse::<u8>().ok()?),
            "BYMINUTE" => minute = value.parse::<u8>().ok(),
            "BYDAY" => {
                for day in value.split(',') {
                    by.push(Day::ALL.into_iter().find(|d| d.rule() == day)?);
                }
            }
            _ => return None,
        }
    }
    match freq {
        "HOURLY" if HOURS.contains(&every) && hour.is_none() && by.is_empty() => {
            Some((Some(every), None, Vec::new()))
        }
        "DAILY" | "WEEKLY" if every == 1 && (freq == "DAILY" || !by.is_empty()) => {
            let days = if by.is_empty() { Day::ALL.to_vec() } else { by };
            Some((None, Some(format!("{:02}:{:02}", hour?, minute?)), days))
        }
        _ => None,
    }
}

fn definition(k: &NewKept, name: String, rule: String, timezone: String) -> Definition {
    Definition {
        name,
        description: None,
        goal: None,
        workspace_id: None,
        trigger: Trigger::Schedule,
        schedule_kind: Some("rrule".into()),
        schedule: Some(rule),
        timezone: Some(timezone),
        starts_at: None,
        ends_at: None,
        run_at: None,
        event_kind: None,
        event_filter: None,
        action: Action::AgentRun,
        // Short by nature: a limit of the instance stops it rather than being passed again and again.
        action_config: json!({ "prompt": k.asks.trim(), "past_limits": false }),
        // What is asked differently while one is being written is written after it.
        concurrency: Concurrency::Queue,
        catch_up: CatchUp::Latest,
        max_attempts: None,
        monthly_budget_micros: Some(k.monthly_budget_micros),
    }
}

async fn keep(tx: &mut Tx, id: Uuid, rhythm: &Rhythm) -> Result<(), Error> {
    sqlx::query("UPDATE automations SET action_config = action_config || jsonb_build_object('page', $2::jsonb) WHERE id = $1")
        .bind(id)
        .bind(json!(rhythm))
        .execute(&mut **tx)
        .await
        .map(drop)
        .map_err(db_err)
}

/// Makes one, and has its first text written at once.
pub async fn create(tx: &mut Tx, k: &NewKept, by_agent: bool, now: OffsetDateTime) -> Result<Kept, Error> {
    let (rhythm, name, rule) = checked(k)?;
    let d = definition(k, name, rule, crate::user_timezone(tx).await?);
    let id = crate::create_for(tx, &d, by_agent, now, Purpose::Page).await?.id;
    keep(tx, id, &rhythm).await?;
    crate::run_now(tx, id, "manual", now).await?;
    get(tx, id).await
}

/// Changes one that was made for a page. What is asked differently is written again at once; the rest waits for its time.
pub async fn change(tx: &mut Tx, id: Uuid, k: &NewKept, now: OffsetDateTime) -> Result<Kept, Error> {
    let there = found(tx, id).await?;
    if there.purpose != Purpose::Page.as_str() {
        return Err(Error::field("automation_id", "invalid"));
    }
    let (rhythm, name, rule) = checked(k)?;
    let other = there.action_config["prompt"].as_str() != Some(k.asks.trim());
    let d = definition(k, name, rule, there.timezone.clone());
    let active = there.status == Status::Active;
    crate::replace(tx, there, &d, now).await?;
    keep(tx, id, &rhythm).await?;
    if other && active {
        // One that has not begun yet reads what is asked when it does.
        let waits: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM automation_runs WHERE automation_id = $1 AND status = 'queued'
               AND next_attempt_at <= $2)",
        )
        .bind(id)
        .bind(now)
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)?;
        if !waits {
            // Not the one of the same second, which wrote what was asked before.
            crate::begin(tx, id, "manual", now, &format!("asked:{}", Uuid::now_v7())).await?;
        }
    }
    get(tx, id).await
}

/// An automation of the caller that answers something.
async fn found(tx: &mut Tx, id: Uuid) -> Result<Automation, Error> {
    let a = crate::get(tx, id).await?;
    if a.action == Action::AgentRun {
        Ok(a)
    } else {
        Err(Error::new(
            ErrorKind::NotFound,
            "This automation writes no text that a page could show.",
        ))
    }
}

pub async fn get(tx: &mut Tx, id: Uuid) -> Result<Kept, Error> {
    let a = found(tx, id).await?;
    let last: Option<Said> = sqlx::query_as(
        "SELECT r.id AS run_id, m.content AS text, m.created_at AS at
         FROM automation_runs o
         JOIN runs r ON r.automation_run_id = o.id AND r.status = 'succeeded'
         JOIN messages m ON m.run_id = r.id AND m.role = 'agent'
         WHERE o.automation_id = $1 AND o.user_id = app_user() AND m.content <> ''
           AND coalesce(o.ending, '') NOT IN ('nothing', 'with_brief')
         ORDER BY o.created_at DESC, m.created_at DESC LIMIT 1",
    )
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?;
    // What waits for another day is not being written.
    let writing: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM automation_runs WHERE automation_id = $1
           AND (status = 'running' OR (status = 'queued' AND next_attempt_at <= now() + interval '1 minute')))",
    )
    .bind(id)
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)?;
    let failed: Option<(String, Option<String>)> = sqlx::query_as(
        "SELECT status::text, error_code FROM automation_runs
         WHERE automation_id = $1 AND status IN ('succeeded', 'failed') ORDER BY created_at DESC LIMIT 1",
    )
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?;
    let pages = sqlx::query_as(
        "SELECT DISTINCT p.id, p.name FROM page_tiles t JOIN pages p ON p.id = t.page_id
         WHERE t.kind = 'written' AND t.config->>'automation_id' = $1::text ORDER BY p.name",
    )
    .bind(id)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    let rhythm: Rhythm = serde_json::from_value(a.action_config["page"].clone()).unwrap_or_default();
    Ok(Kept {
        automation_id: a.id,
        own: a.purpose == Purpose::Page.as_str(),
        asks: a.action_config["prompt"].as_str().unwrap_or_default().to_owned(),
        hours: rhythm.hours,
        time: rhythm.time,
        days: rhythm.days,
        state: match a.status {
            _ if a.gave_up => State::GaveUp,
            Status::Paused => State::Paused,
            _ if a.monthly_budget_micros.is_some_and(|most| a.spent_micros >= most) => State::Spent,
            _ => State::On,
        },
        name: a.name,
        timezone: a.timezone,
        monthly_budget_micros: a.monthly_budget_micros,
        spent_micros: a.spent_micros,
        writing,
        failed: failed
            .filter(|(status, _)| status == "failed")
            .map(|(_, code)| code.unwrap_or_else(|| "failed".into())),
        next_at: a.next_run_at,
        last,
        pages,
    })
}

/// [`get`], by its owner who looks at it: it is written for somebody. One that waited for them is written again at once, and
/// goes on.
pub async fn look(tx: &mut Tx, id: Uuid, now: OffsetDateTime) -> Result<Kept, Error> {
    let mut kept = get(tx, id).await?;
    if !kept.own {
        return Ok(kept);
    }
    // Once for each text: an open page says nothing by being open.
    let first = sqlx::query(
        "UPDATE automations SET looked_at = $2 WHERE id = $1 AND (looked_at IS NULL OR looked_at < $3)",
    )
    .bind(id)
    .bind(now)
    .bind(kept.last.as_ref().map_or(OffsetDateTime::UNIX_EPOCH, |l| l.at))
    .execute(&mut **tx)
    .await
    .map_err(db_err)?
    .rows_affected()
        > 0;
    if first && kept.state == State::On && kept.next_at.is_none() && !kept.writing {
        // Active again, its next time is computed from now.
        crate::set_paused(tx, id, false, now).await?;
        crate::run_now(tx, id, BACK, now).await?;
        kept = get(tx, id).await?;
    }
    Ok(kept)
}

/// Why one whose time has come is not written, if it is not.
pub(crate) async fn held(
    pool: &PgPool,
    automation: Uuid,
    now: OffsetDateTime,
) -> Result<Option<&'static str>, Error> {
    let shown: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM page_tiles WHERE kind = 'written' AND config->>'automation_id' = $1::text)",
    )
    .bind(automation)
    .fetch_one(pool)
    .await
    .map_err(db_err)?;
    if !shown {
        sqlx::query(
            "UPDATE automations SET status = 'paused', next_run_at = NULL, updated_at = $2 WHERE id = $1",
        )
        .bind(automation)
        .bind(now)
        .execute(pool)
        .await
        .map_err(db_err)?;
        return Ok(Some("no_page"));
    }
    let unseen: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM automation_runs r JOIN automations a ON a.id = r.automation_id
         WHERE a.id = $1 AND r.status = 'succeeded' AND r.finished_at > coalesce(a.looked_at, a.created_at)",
    )
    .bind(automation)
    .fetch_one(pool)
    .await
    .map_err(db_err)?;
    if unseen < UNSEEN {
        return Ok(None);
    }
    // Without a next time, so that its history does not fill up meanwhile ([`look`]).
    sqlx::query("UPDATE automations SET next_run_at = NULL WHERE id = $1")
        .bind(automation)
        .execute(pool)
        .await
        .map_err(db_err)?;
    Ok(Some("not_looked_at"))
}

/// What is asked of the assistant: the words of the person, and where the answer goes.
pub(crate) fn ask(config: &Value) -> String {
    format!(
        "{}\n\nThe answer stays on a page of the user's, in a small widget that is read at a glance, and replaces the one before. \
         Answer with the text alone, short, in the language of the request above: no greeting, no question, no offer to do more, \
         and nothing of how you found it.",
        config["prompt"].as_str().unwrap_or_default()
    )
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn new(asks: &str) -> NewKept {
        NewKept {
            name: None,
            asks: asks.into(),
            hours: Some(3),
            time: None,
            days: Vec::new(),
            monthly_budget_micros: 500_000,
        }
    }

    #[test]
    fn a_choice_makes_a_rule_and_a_name() {
        let (rhythm, name, rule) = checked(&new("  What is on in town\nthis week ")).unwrap();
        assert_eq!(
            (name.as_str(), rule.as_str()),
            ("What is on in town", "FREQ=HOURLY;INTERVAL=3")
        );
        assert_eq!((rhythm.hours, rhythm.time), (Some(3), None));

        let mut k = new(&"é".repeat(MAX_NAME + 1));
        k.hours = None;
        k.time = Some("07:30".into());
        k.days = vec![Day::Fr, Day::Mo, Day::Fr];
        let (rhythm, name, rule) = checked(&k).unwrap();
        assert_eq!(rule, "FREQ=WEEKLY;BYDAY=MO,FR;BYHOUR=7;BYMINUTE=30");
        assert_eq!(rhythm.days, [Day::Mo, Day::Fr]);
        assert_eq!(name, format!("{}…", "é".repeat(MAX_NAME)));
        k.name = Some(" Town ".into());
        assert_eq!(checked(&k).unwrap().1, "Town");
    }

    #[test]
    fn what_makes_no_sense_is_refused_and_there_is_always_a_cap() {
        let code = |change: fn(&mut NewKept)| {
            let mut k = new("The news of the town");
            change(&mut k);
            let e = checked(&k).unwrap_err();
            e.fields
                .iter()
                .map(|f| format!("{}:{}", f.field, f.code))
                .collect::<Vec<_>>()
        };
        assert_eq!(code(|k| k.asks = "  ".into()), ["asks:required"]);
        assert_eq!(code(|k| k.asks = "a".repeat(MAX_ASKS + 1)), ["asks:too_long"]);
        for none in [0, -1] {
            let mut k = new("The news");
            k.monthly_budget_micros = none;
            assert_eq!(checked(&k).unwrap_err().fields[0].field, "monthly_budget_micros");
        }
        assert_eq!(code(|k| k.hours = Some(0)), ["hours:invalid"]);
        assert_eq!(code(|k| k.hours = Some(5)), ["hours:invalid"]);
        assert_eq!(code(|k| k.hours = None), ["time:invalid"]);
        assert_eq!(
            code(|k| {
                k.hours = None;
                k.time = Some("08:00".into());
            }),
            ["days:required"]
        );
    }

    #[test]
    fn a_rule_of_the_assistant_is_one_that_a_page_offers() {
        assert_eq!(
            rhythm("FREQ=HOURLY;INTERVAL=6"),
            Some((Some(6), None, Vec::new()))
        );
        assert_eq!(
            rhythm("RRULE:FREQ=WEEKLY;BYDAY=MO,FR;BYHOUR=7;BYMINUTE=30"),
            Some((None, Some("07:30".into()), vec![Day::Mo, Day::Fr]))
        );
        assert_eq!(
            rhythm("FREQ=DAILY;BYHOUR=18"),
            Some((None, Some("18:00".into()), Day::ALL.to_vec()))
        );
        for other in [
            "FREQ=MINUTELY",
            "FREQ=HOURLY;INTERVAL=5",
            "FREQ=WEEKLY;BYHOUR=7",
            "FREQ=DAILY",
            "FREQ=DAILY;BYHOUR=7,19",
            "FREQ=MONTHLY;BYMONTHDAY=1;BYHOUR=7",
            "0 7 * * *",
            "",
        ] {
            assert_eq!(rhythm(other), None, "{other}");
        }
    }

    #[test]
    fn it_says_where_the_answer_goes() {
        let asked = ask(&json!({ "prompt": "The news of the town" }));
        assert!(asked.starts_with("The news of the town\n\n") && asked.contains("replaces the one before"));
    }
}
