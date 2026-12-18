//! Reminders (ADR-0068): "remind me Thursday at 9 to call the bank", "every weekday at 8, my
//! pills". A reminder is an automation with the `reminder` purpose and the `notify` action: the
//! automation scheduler sends its text at its time, once or on a repeat, and the message is filed
//! under the Reminders subject. No second scheduler: time zones, daylight saving, missed runs
//! after downtime and exactly-once delivery are the automations' own.

use bragnan_core::error::{Error, FieldError};
use bragnan_db::{Tx, db_err, sqlx};
use serde::{Deserialize, Serialize};
use serde_json::json;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::{Action, CatchUp, Concurrency, Definition, Purpose, Trigger};

/// Longest reminder text.
pub const MAX_TEXT: usize = 300;
/// Reminders that already went off are forgotten after this many days.
const KEEP_DONE_DAYS: i32 = 7;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = ReminderRepeat)]
pub enum Repeat {
    /// Once.
    #[default]
    Never,
    Daily,
    /// Monday to Friday.
    Weekdays,
    /// On the same day of the week.
    Weekly,
    /// On the same day of the month.
    Monthly,
}

#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
#[schema(as = NewPersonalReminder)]
pub struct NewReminder {
    /// What to be reminded of, e.g. "Call the bank".
    pub text: String,
    /// RFC 3339 with an offset: the first (or only) time.
    pub at: String,
    #[serde(default)]
    pub repeat: Repeat,
    /// IANA zone of the repeat; defaults to the profile's.
    pub timezone: Option<String>,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
#[schema(as = PersonalReminder)]
pub struct Reminder {
    pub id: Uuid,
    pub text: String,
    pub repeat: Repeat,
    pub timezone: String,
    /// The next time it goes off (none once a one-time reminder went off).
    #[serde(with = "time::serde::rfc3339::option")]
    pub next_at: Option<OffsetDateTime>,
    pub created_by_agent: bool,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

fn fe(field: &str, code: &str) -> FieldError {
    FieldError {
        field: field.into(),
        code: code.into(),
    }
}

/// The repeat rule for a first time in a zone (an RRULE that keeps the local hour).
pub fn rule(repeat: Repeat, at: OffsetDateTime, tz: &str) -> Option<String> {
    let zone = crate::schedule::zone(tz).unwrap_or(jiff::tz::TimeZone::UTC);
    let local = crate::to_jiff(at).to_zoned_datetime(zone);
    let time = format!("BYHOUR={};BYMINUTE={}", local.hour(), local.minute());
    let day = match local.weekday() {
        jiff::civil::Weekday::Monday => "MO",
        jiff::civil::Weekday::Tuesday => "TU",
        jiff::civil::Weekday::Wednesday => "WE",
        jiff::civil::Weekday::Thursday => "TH",
        jiff::civil::Weekday::Friday => "FR",
        jiff::civil::Weekday::Saturday => "SA",
        jiff::civil::Weekday::Sunday => "SU",
    };
    match repeat {
        Repeat::Never => None,
        Repeat::Daily => Some(format!("FREQ=DAILY;{time}")),
        Repeat::Weekdays => Some(format!("FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR;{time}")),
        Repeat::Weekly => Some(format!("FREQ=WEEKLY;BYDAY={day};{time}")),
        Repeat::Monthly => Some(format!("FREQ=MONTHLY;BYMONTHDAY={};{time}", local.day())),
    }
}

/// Which repeat a stored rule is.
fn repeat_of(schedule: Option<&str>) -> Repeat {
    match schedule {
        None => Repeat::Never,
        Some(s) if s.starts_with("FREQ=DAILY") => Repeat::Daily,
        Some(s) if s.contains("BYDAY=MO,TU,WE,TH,FR;") => Repeat::Weekdays,
        Some(s) if s.starts_with("FREQ=WEEKLY") => Repeat::Weekly,
        Some(_) => Repeat::Monthly,
    }
}

/// The automation a reminder is.
pub fn definition(r: &NewReminder, tz: &str, now: OffsetDateTime) -> Result<Definition, Error> {
    let mut errors = Vec::new();
    let text = r.text.trim();
    if text.is_empty() {
        errors.push(fe("text", "required"));
    } else if text.chars().count() > MAX_TEXT {
        errors.push(fe("text", "too_long"));
    }
    let at = match OffsetDateTime::parse(r.at.trim(), &time::format_description::well_known::Rfc3339) {
        Ok(at) => Some(at),
        Err(_) => {
            errors.push(fe("at", "invalid"));
            None
        }
    };
    if let Some(at) = at
        && r.repeat == Repeat::Never
        && at < now - time::Duration::minutes(1)
    {
        errors.push(fe("at", "past"));
    }
    if !errors.is_empty() {
        return Err(Error::validation(errors));
    }
    let at = at.unwrap_or(now);
    let rfc = |t: OffsetDateTime| {
        t.format(&time::format_description::well_known::Rfc3339)
            .unwrap_or_default()
    };
    let schedule = rule(r.repeat, at, tz);
    Ok(Definition {
        name: text.chars().take(120).collect(),
        description: None,
        goal: None,
        workspace_id: None,
        trigger: if schedule.is_some() {
            Trigger::Schedule
        } else {
            Trigger::Once
        },
        schedule_kind: schedule.as_ref().map(|_| "rrule".to_owned()),
        // A repeat starts at the first time (as its DTSTART).
        starts_at: schedule.as_ref().map(|_| rfc(at)),
        schedule,
        timezone: Some(tz.to_owned()),
        ends_at: None,
        run_at: (r.repeat == Repeat::Never).then(|| rfc(at)),
        event_kind: None,
        event_filter: None,
        action: Action::Notify,
        action_config: json!({ "title": text }),
        concurrency: Concurrency::Skip,
        // A reminder missed while the server was down still goes off, once.
        catch_up: CatchUp::Latest,
        max_attempts: None,
        monthly_budget_micros: None,
    })
}

/// Sets a reminder for the caller. Reminders that went off a week ago are forgotten first.
pub async fn create(
    tx: &mut Tx,
    r: &NewReminder,
    by_agent: bool,
    now: OffsetDateTime,
) -> Result<Reminder, Error> {
    let tz = match r.timezone.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
        Some(tz) if crate::schedule::zone(tz).is_ok() => tz.to_owned(),
        Some(_) => return Err(Error::field("timezone", "invalid")),
        None => crate::user_timezone(tx).await?,
    };
    let d = definition(r, &tz, now)?;
    sqlx::query(
        "DELETE FROM automations WHERE user_id = app_user() AND purpose = 'reminder' AND trigger = 'once'
           AND next_run_at IS NULL AND last_run_at < now() - make_interval(days => $1)",
    )
    .bind(KEEP_DONE_DAYS)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    let a = crate::create_for(tx, &d, by_agent, now, Purpose::Reminder).await?;
    // The inbox shows the Reminders subject, with what is coming, from the first reminder on.
    sqlx::query(
        "INSERT INTO subjects (id, tenant_id, user_id, key) VALUES ($1, app_tenant(), app_user(), 'reminders')
         ON CONFLICT (user_id, key) DO NOTHING",
    )
    .bind(Uuid::now_v7())
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    get(tx, a.id).await
}

type Row = (
    Uuid,
    String,
    Option<String>,
    String,
    Option<OffsetDateTime>,
    bool,
    OffsetDateTime,
);

fn from_row(r: Row) -> Reminder {
    Reminder {
        id: r.0,
        text: r.1,
        repeat: repeat_of(r.2.as_deref()),
        timezone: r.3,
        next_at: r.4,
        created_by_agent: r.5,
        created_at: r.6,
    }
}

const SELECT: &str =
    "SELECT id, action_config->>'title', schedule, timezone, next_run_at, created_by_agent, created_at
    FROM automations WHERE user_id = app_user() AND purpose = 'reminder'";

/// The caller's coming reminders, the next first.
pub async fn list(tx: &mut Tx) -> Result<Vec<Reminder>, Error> {
    let rows: Vec<Row> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{SELECT} AND status = 'active' AND next_run_at IS NOT NULL ORDER BY next_run_at LIMIT 200"
    )))
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(rows.into_iter().map(from_row).collect())
}

pub async fn get(tx: &mut Tx, id: Uuid) -> Result<Reminder, Error> {
    let row: Option<Row> = sqlx::query_as(sqlx::AssertSqlSafe(format!("{SELECT} AND id = $1")))
        .bind(id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db_err)?;
    row.map(from_row).ok_or_else(Error::not_found)
}

/// Cancels one of the caller's reminders (not found for anything else).
pub async fn delete(tx: &mut Tx, id: Uuid) -> Result<(), Error> {
    get(tx, id).await?;
    crate::delete(tx, id).await
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use time::macros::datetime;

    #[test]
    fn repeats_keep_the_local_hour() {
        // Thursday 2027-07-01 09:00 in Paris.
        let at = datetime!(2027-07-01 07:00 UTC);
        let tz = "Europe/Paris";
        assert_eq!(rule(Repeat::Never, at, tz), None);
        assert_eq!(
            rule(Repeat::Daily, at, tz).as_deref(),
            Some("FREQ=DAILY;BYHOUR=9;BYMINUTE=0")
        );
        assert_eq!(
            rule(Repeat::Weekly, at, tz).as_deref(),
            Some("FREQ=WEEKLY;BYDAY=TH;BYHOUR=9;BYMINUTE=0")
        );
        assert_eq!(
            rule(Repeat::Monthly, at, tz).as_deref(),
            Some("FREQ=MONTHLY;BYMONTHDAY=1;BYHOUR=9;BYMINUTE=0")
        );
        for r in [
            Repeat::Never,
            Repeat::Daily,
            Repeat::Weekdays,
            Repeat::Weekly,
            Repeat::Monthly,
        ] {
            assert_eq!(repeat_of(rule(r, at, tz).as_deref()), r);
        }
    }

    #[test]
    fn a_reminder_is_a_notify_automation() {
        let now = datetime!(2027-06-28 10:00 UTC);
        let once = NewReminder {
            text: "  Call the bank ".into(),
            at: "2027-07-01T09:00:00+02:00".into(),
            repeat: Repeat::Never,
            timezone: None,
        };
        let d = definition(&once, "Europe/Paris", now).unwrap();
        assert_eq!(d.trigger, Trigger::Once);
        assert_eq!(d.action, Action::Notify);
        assert_eq!(d.action_config, json!({"title": "Call the bank"}));
        assert_eq!(d.run_at.as_deref(), Some("2027-07-01T09:00:00+02:00"));
        let daily = NewReminder {
            repeat: Repeat::Weekdays,
            ..once.clone()
        };
        let d = definition(&daily, "Europe/Paris", now).unwrap();
        assert_eq!(d.trigger, Trigger::Schedule);
        assert_eq!(
            d.schedule.as_deref(),
            Some("FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR;BYHOUR=9;BYMINUTE=0")
        );
        let codes = |r: &NewReminder| {
            definition(r, "UTC", now)
                .unwrap_err()
                .fields
                .into_iter()
                .map(|f| (f.field, f.code))
                .collect::<Vec<_>>()
        };
        let past = NewReminder {
            at: "2027-06-01T09:00:00Z".into(),
            ..once.clone()
        };
        assert_eq!(codes(&past), [("at".to_owned(), "past".to_owned())]);
        let empty = NewReminder {
            text: " ".into(),
            at: "Thursday".into(),
            ..once
        };
        assert_eq!(
            codes(&empty),
            [
                ("text".to_owned(), "required".to_owned()),
                ("at".to_owned(), "invalid".to_owned())
            ]
        );
    }
}
