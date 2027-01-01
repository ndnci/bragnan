//! What is told in the morning brief instead of alone (ADR-0250): several automations that ask the assistant something
//! around the same time give as many messages and as many requests. Told in the brief, they are one of each.
//!
//! Nothing here asks a model: which ones come with the brief is known from the times and from what the person chose. An
//! automation keeps its schedule and its history, and works alone each time the brief does not come.

use bragnan_core::error::Error;
use bragnan_db::{Tx, db_err, sqlx};
use jiff::civil::{Date, Time};
use jiff::tz::TimeZone;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::PgPool;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::brief::{self, Day};
use crate::of_spaces::Spaces;
use crate::{Action, Automation, Schedule, Status, Trigger, care, from_jiff, schedule, to_jiff};

/// What comes this close to the brief is proposed to the person.
pub const NEAR: Duration = Duration::hours(1);
/// Requests one brief makes besides its own. The others stay alone.
pub const MOST: usize = 8;
/// Of what they ask, in characters: the same.
const MOST_CHARS: usize = 24_000;
/// Occurrences looked at to know how an automation and a brief meet: enough for one that comes each month.
const AHEAD: usize = 12;

/// How far from its time the brief takes what the person's automations ask.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = BriefGathers)]
pub enum Gathers {
    /// Only those the person put there one by one.
    #[default]
    Chosen,
    SameTime,
    OneHour,
    TwoHours,
    ThreeHours,
}

impl Gathers {
    pub const ALL: [Gathers; 5] = [
        Gathers::Chosen,
        Gathers::SameTime,
        Gathers::OneHour,
        Gathers::TwoHours,
        Gathers::ThreeHours,
    ];

    fn within(self) -> Option<Duration> {
        match self {
            Gathers::Chosen => None,
            Gathers::SameTime => Some(Duration::ZERO),
            Gathers::OneHour => Some(Duration::hours(1)),
            Gathers::TwoHours => Some(Duration::hours(2)),
            Gathers::ThreeHours => Some(Duration::hours(3)),
        }
    }
}

/// Where an automation that could be told in the brief is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = AutomationInBrief)]
pub enum InBrief {
    /// The brief tells it, on the days both come.
    Told,
    /// Alone.
    Apart,
    /// Alone, and it comes around the time of the brief: Bragnan proposes to put it there.
    Proposed,
}

/// The brief of a person, as a time that comes on some days.
#[derive(Debug, Clone)]
pub(crate) struct Meeting {
    pub automation: Uuid,
    days: Vec<Day>,
    time: Time,
    tz: TimeZone,
    gathers: Gathers,
    spaces: Spaces,
    space_ids: Vec<Uuid>,
}

impl Meeting {
    pub(crate) fn of(automation: Uuid, config: &Value, timezone: &str) -> Option<Self> {
        let plan = brief::plan(config)?;
        let (hour, minute) = plan.at;
        Some(Self {
            automation,
            days: plan.days,
            time: Time::new(i8::try_from(hour).ok()?, i8::try_from(minute).ok()?, 0, 0).ok()?,
            tz: schedule::zone(timezone).ok()?,
            gathers: plan.gathers,
            spaces: plan.spaces,
            space_ids: plan.space_ids,
        })
    }

    /// Whether something that comes at `at` is around the brief of `brief_at`, as the person chose.
    pub(crate) fn reaches(&self, at: OffsetDateTime, brief_at: OffsetDateTime) -> bool {
        self.gathers
            .within()
            .is_some_and(|within| (at - brief_at).abs() <= within)
    }

    /// Whether it tells what the automations of this shared space answer (ADR-0274).
    pub(crate) fn takes(&self, space: Uuid) -> bool {
        match self.spaces {
            Spaces::All => true,
            Spaces::Only => self.space_ids.contains(&space),
            Spaces::None => false,
        }
    }

    fn date(&self, at: OffsetDateTime) -> Date {
        to_jiff(at).to_zoned_datetime(self.tz.clone()).date()
    }

    /// When the brief comes, on the day of this instant.
    pub(crate) fn on_the_day_of(&self, at: OffsetDateTime) -> Option<OffsetDateTime> {
        let date = self.date(at);
        let day = Day::ALL[usize::try_from(date.weekday().to_monday_zero_offset()).ok()?];
        if !self.days.contains(&day) {
            return None;
        }
        let zoned = date
            .to_datetime(self.time)
            .to_zoned_datetime(self.tz.clone())
            .ok()?;
        Some(from_jiff(zoned.timestamp()))
    }
}

/// What decides whether an automation is told in the brief.
#[derive(Debug, Clone, sqlx::FromRow)]
pub(crate) struct Candidate {
    id: Uuid,
    name: String,
    goal: Option<String>,
    trigger: Trigger,
    schedule_kind: Option<String>,
    schedule: Option<String>,
    timezone: String,
    starts_at: OffsetDateTime,
    ends_at: Option<OffsetDateTime>,
    status: Status,
    action: Action,
    action_config: Value,
    purpose: String,
    in_brief: Option<bool>,
    /// It signs in to sites with what the person allowed to it alone.
    signs_in: bool,
}

const COLUMNS: &str =
    "a.id, a.name, a.goal, a.trigger, a.schedule_kind, a.schedule, a.timezone, a.starts_at, a.ends_at,
    a.status, a.action, a.action_config, a.purpose, a.in_brief,
    EXISTS (SELECT 1 FROM automation_sign_ins s WHERE s.automation_id = a.id) AS signs_in";

impl Candidate {
    /// Its times, when it can be told in a brief: it asks the assistant something and tells the answer each time. One that
    /// speaks only when something is new, signs in somewhere or answers a shared space keeps a request of its own; the brief of each
    /// member quotes what the last one answered (`of_spaces`).
    fn times(&self) -> Option<Schedule> {
        if self.trigger != Trigger::Schedule
            || self.action != Action::AgentRun
            || self.purpose != "automation"
            || self.signs_in
            || care::only_new(&self.action_config)
            || care::for_space(&self.action_config)
        {
            return None;
        }
        Schedule::parse(
            self.schedule_kind.as_deref()?,
            self.schedule.as_deref()?,
            &self.timezone,
            to_jiff(self.starts_at),
        )
        .ok()
    }

    /// Its times after an instant on days when the brief comes, each with that of the brief; nothing when it comes several
    /// times a day.
    fn met(&self, brief: &Meeting, after: OffsetDateTime) -> Vec<(OffsetDateTime, OffsetDateTime)> {
        let Some(times) = self.times() else {
            return Vec::new();
        };
        met(&times, (self.starts_at, self.ends_at), brief, after)
    }

    /// Whether the brief that comes at `brief_at` tells the one of `at`, the same day.
    fn told(&self, brief: &Meeting, at: OffsetDateTime, brief_at: OffsetDateTime) -> bool {
        match self.in_brief {
            Some(chosen) => chosen,
            None => brief.reaches(at, brief_at),
        }
    }

    fn stands(&self, brief: &Meeting, now: OffsetDateTime) -> Option<InBrief> {
        let met = self.met(brief, now);
        if met.is_empty() {
            return None;
        }
        Some(if met.iter().any(|(at, b)| self.told(brief, *at, *b)) {
            InBrief::Told
        } else if self.in_brief.is_none()
            && self.status == Status::Active
            && met.iter().any(|(at, b)| (*at - *b).abs() <= NEAR)
        {
            InBrief::Proposed
        } else {
            InBrief::Apart
        })
    }

    /// When it comes on the day of the brief that is due at `brief_at`, if that brief tells it.
    fn comes_with(&self, brief: &Meeting, brief_at: OffsetDateTime) -> Option<OffsetDateTime> {
        self.met(brief, brief_at - Duration::days(1))
            .into_iter()
            .find(|(at, b)| *b == brief_at && self.told(brief, *at, *b))
            .map(|(at, _)| at)
    }
}

/// Times after an instant on days when the brief comes, each with that of the brief; nothing for what comes several times a day.
pub(crate) fn met(
    times: &Schedule,
    (starts_at, ends_at): (OffsetDateTime, Option<OffsetDateTime>),
    brief: &Meeting,
    after: OffsetDateTime,
) -> Vec<(OffsetDateTime, OffsetDateTime)> {
    let after = after.max(starts_at - Duration::seconds(1));
    let coming: Vec<OffsetDateTime> = times
        .after(to_jiff(after), AHEAD)
        .into_iter()
        .map(from_jiff)
        .take_while(|t| ends_at.is_none_or(|end| *t <= end))
        .collect();
    if coming.windows(2).any(|w| brief.date(w[0]) == brief.date(w[1])) {
        return Vec::new();
    }
    coming
        .into_iter()
        .filter_map(|t| Some((t, brief.on_the_day_of(t)?)))
        .collect()
}

/// The brief of a person that is on, with its times.
pub(crate) async fn meeting<'e>(db: impl sqlx::PgExecutor<'e>, user: Uuid) -> Result<Option<Meeting>, Error> {
    let row: Option<(Uuid, Value, String)> = sqlx::query_as(
        "SELECT id, action_config, timezone FROM automations
         WHERE user_id = $1 AND purpose = 'brief' AND status = 'active'",
    )
    .bind(user)
    .fetch_optional(db)
    .await
    .map_err(db_err)?;
    Ok(row.and_then(|(id, config, tz)| Meeting::of(id, &config, &tz)))
}

/// Says of each automation of the caller how it stands with their brief.
pub(crate) async fn stand(tx: &mut Tx, all: &mut [Automation], now: OffsetDateTime) -> Result<(), Error> {
    if !all
        .iter()
        .any(|a| a.purpose == "automation" && a.trigger == Trigger::Schedule)
    {
        return Ok(());
    }
    let me: Uuid = sqlx::query_scalar("SELECT app_user()")
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)?;
    let Some(brief) = meeting(&mut **tx, me).await? else {
        return Ok(());
    };
    let ids: Vec<Uuid> = all.iter().map(|a| a.id).collect();
    let rows: Vec<Candidate> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM automations a WHERE a.id = ANY ($1) AND a.user_id = app_user()"
    )))
    .bind(&ids)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    for c in rows {
        if let Some(a) = all.iter_mut().find(|a| a.id == c.id) {
            a.in_brief = c.stands(&brief, now);
        }
    }
    Ok(())
}

/// Puts an automation in the brief of the caller (`Some(true)`), keeps it alone (`Some(false)`), or leaves it to what the
/// brief says for what comes around its time.
pub async fn choose(tx: &mut Tx, id: Uuid, in_brief: Option<bool>) -> Result<Automation, Error> {
    let there = crate::get(tx, id).await?;
    if in_brief == Some(true) && there.in_brief.is_none() {
        return Err(Error::field("in_brief", "not_for_brief"));
    }
    sqlx::query(
        "UPDATE automations SET in_brief = $2, updated_at = now() WHERE id = $1 AND user_id = app_user()",
    )
    .bind(id)
    .bind(in_brief)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    crate::get(tx, id).await
}

/// One automation told in a brief.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Told {
    pub id: Uuid,
    pub name: String,
    pub asks: String,
}

/// What the brief that is due at `at` tells besides its own, in the order of their times.
pub(crate) async fn with(
    pool: &PgPool,
    user: Uuid,
    brief: &Meeting,
    at: OffsetDateTime,
) -> Result<Vec<Told>, Error> {
    let Some(brief_at) = brief.on_the_day_of(at) else {
        return Ok(Vec::new());
    };
    let rows: Vec<Candidate> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM automations a WHERE a.user_id = $1 AND a.status = 'active' AND a.trigger = 'schedule'
           AND a.action = 'agent_run' AND a.purpose = 'automation'"
    )))
    .bind(user)
    .fetch_all(pool)
    .await
    .map_err(db_err)?;
    let mut coming: Vec<(OffsetDateTime, Candidate)> = rows
        .into_iter()
        .filter_map(|c| Some((c.comes_with(brief, brief_at)?, c)))
        .collect();
    coming.sort_by_key(|(at, c)| (*at, c.id));
    let mut left = MOST_CHARS;
    let mut out = Vec::new();
    for (_, c) in coming {
        let mut asks = c.action_config["prompt"]
            .as_str()
            .unwrap_or_default()
            .trim()
            .to_owned();
        if let Some(goal) = c.goal.as_deref().map(str::trim).filter(|g| !g.is_empty()) {
            asks.push_str(&format!("\nGoal: {goal}"));
        }
        let long = asks.chars().count();
        if asks.is_empty() || long > left || out.len() >= MOST {
            continue;
        }
        left -= long;
        out.push(Told {
            id: c.id,
            name: c.name,
            asks,
        });
    }
    Ok(out)
}

/// Where an automation that is due is told.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Place {
    Alone,
    /// The brief of that day has not begun: it waits until then, and works alone if the brief does not come.
    Waits(OffsetDateTime),
    /// This request of the brief does it.
    With(Uuid),
}

/// Where the occurrence `at` of an automation is told.
pub(crate) async fn place(
    pool: &PgPool,
    user: Uuid,
    automation: Uuid,
    at: OffsetDateTime,
    now: OffsetDateTime,
) -> Result<Place, Error> {
    let Some(brief) = meeting(pool, user).await? else {
        return Ok(Place::Alone);
    };
    let Some(brief_at) = brief.on_the_day_of(at) else {
        return Ok(Place::Alone);
    };
    let candidate: Option<Candidate> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM automations a WHERE a.id = $1"
    )))
    .bind(automation)
    .fetch_optional(pool)
    .await
    .map_err(db_err)?;
    if !candidate.is_some_and(|c| c.comes_with(&brief, brief_at).is_some()) {
        return Ok(Place::Alone);
    }
    let run: Option<(String, Option<Uuid>, bool)> = sqlx::query_as(
        "SELECT status::text, run_id, coalesce(input->'with' ? $3, false) FROM automation_runs
         WHERE automation_id = $1 AND dedup_key = $2",
    )
    .bind(brief.automation)
    .bind(format!("at:{}", brief_at.unix_timestamp()))
    .bind(automation.to_string())
    .fetch_optional(pool)
    .await
    .map_err(db_err)?;
    Ok(match run {
        None if brief_at > now => Place::Waits(brief_at),
        // It is about to begin, or is tried again soon.
        Some((status, ..)) if status == "queued" => Place::Waits(now + Duration::minutes(1)),
        Some((status, Some(run), true)) if status == "running" || status == "succeeded" => Place::With(run),
        // It did not come, it failed, or it began without this one.
        _ => Place::Alone,
    })
}

/// The brief of a person, and the names of the automations that come around its time and could be told there, if any.
pub(crate) async fn proposed(
    pool: &PgPool,
    user: Uuid,
    now: OffsetDateTime,
) -> Result<Option<(Uuid, Vec<String>)>, Error> {
    let Some(brief) = meeting(pool, user).await? else {
        return Ok(None);
    };
    let rows: Vec<Candidate> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM automations a WHERE a.user_id = $1 AND a.status = 'active' AND a.in_brief IS NULL
         ORDER BY a.created_at"
    )))
    .bind(user)
    .fetch_all(pool)
    .await
    .map_err(db_err)?;
    let names: Vec<String> = rows
        .into_iter()
        .filter(|c| c.stands(&brief, now) == Some(InBrief::Proposed))
        .map(|c| c.name)
        .collect();
    Ok((!names.is_empty()).then_some((brief.automation, names)))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use serde_json::json;
    use time::macros::datetime;

    fn meeting(gathers: &str) -> Meeting {
        let config = json!({ "brief": {
            "time": "07:30", "days": ["MO", "TU", "WE", "TH", "FR"], "reads": ["tasks"], "gathers": gathers,
        } });
        Meeting::of(Uuid::nil(), &config, "Europe/Paris").unwrap()
    }

    fn asks(schedule: &str, in_brief: Option<bool>) -> Candidate {
        Candidate {
            id: Uuid::now_v7(),
            name: "News".into(),
            goal: None,
            trigger: Trigger::Schedule,
            schedule_kind: Some("cron".into()),
            schedule: Some(schedule.into()),
            timezone: "Europe/Paris".into(),
            starts_at: datetime!(2027-01-01 00:00 UTC),
            ends_at: None,
            status: Status::Active,
            action: Action::AgentRun,
            action_config: json!({ "prompt": "The news" }),
            purpose: "automation".into(),
            in_brief,
            signs_in: false,
        }
    }

    /// A Monday.
    const NOW: OffsetDateTime = datetime!(2027-01-04 00:00 UTC);

    #[test]
    fn what_comes_around_the_brief_is_told_there_as_far_as_the_person_said() {
        let stands =
            |gathers: &str, schedule: &str, choice| asks(schedule, choice).stands(&meeting(gathers), NOW);
        assert_eq!(stands("chosen", "0 7 * * *", None), Some(InBrief::Proposed));
        assert_eq!(stands("chosen", "0 9 * * *", None), Some(InBrief::Apart));
        assert_eq!(stands("chosen", "0 18 * * *", Some(true)), Some(InBrief::Told));
        assert_eq!(stands("same_time", "30 7 * * *", None), Some(InBrief::Told));
        assert_eq!(stands("same_time", "0 7 * * *", None), Some(InBrief::Proposed));
        assert_eq!(stands("one_hour", "30 8 * * *", None), Some(InBrief::Told));
        assert_eq!(stands("one_hour", "31 8 * * *", None), Some(InBrief::Apart));
        assert_eq!(stands("three_hours", "0 10 * * *", None), Some(InBrief::Told));
        assert_eq!(
            stands("three_hours", "0 7 * * *", Some(false)),
            Some(InBrief::Apart)
        );
        // Never the same day, or several times a day.
        assert_eq!(stands("three_hours", "30 7 * * 6", None), None);
        assert_eq!(stands("three_hours", "0 7,8 * * *", None), None);
        assert_eq!(stands("three_hours", "*/30 * * * *", Some(true)), None);
    }

    #[test]
    fn one_that_needs_a_request_of_its_own_stays_alone() {
        let brief = meeting("three_hours");
        let mut a = asks("0 7 * * *", None);
        a.action_config = json!({ "prompt": "The news", "only_new": true });
        assert_eq!(a.stands(&brief, NOW), None);
        let mut a = asks("0 7 * * *", None);
        a.signs_in = true;
        assert_eq!(a.stands(&brief, NOW), None);
        let mut a = asks("0 7 * * *", None);
        a.action = Action::Notify;
        assert_eq!(a.stands(&brief, NOW), None);
    }

    #[test]
    fn it_is_told_on_the_days_of_the_brief_only() {
        let brief = meeting("one_hour");
        let a = asks("0 7 * * *", None);
        let monday = datetime!(2027-01-04 06:30 UTC);
        assert_eq!(brief.on_the_day_of(datetime!(2027-01-04 20:00 UTC)), Some(monday));
        assert_eq!(
            a.comes_with(&brief, monday),
            Some(datetime!(2027-01-04 06:00 UTC))
        );
        assert_eq!(brief.on_the_day_of(datetime!(2027-01-09 06:00 UTC)), None);
        // In summer, the same hour of the clock.
        assert_eq!(
            brief.on_the_day_of(datetime!(2027-07-05 12:00 UTC)),
            Some(datetime!(2027-07-05 05:30 UTC))
        );
    }
}
