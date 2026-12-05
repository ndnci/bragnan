//! Birthday reminders (M-009): for people the user asked to be reminded about, a notification on
//! the day (from 08:00 in the user's time zone) and a quiet one a week before. Each is keyed by
//! person and year, so a job that runs several times a day notifies once.

use bragnan_core::error::Error;
use bragnan_db::{db_err, sqlx};
use jiff::civil::Date;
use serde_json::json;
use sqlx::PgPool;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::text::{fill, texts};
use crate::{New, Priority, notify_system};

/// Local hour from which the day's reminder is sent.
const FROM_HOUR: i8 = 8;
const NOTICE_DAYS: i64 = 7;

fn is_leap(year: i16) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

/// Whether a birthday (`month`, `day`) falls on `date`; 29 February is celebrated on the 28th in
/// common years.
pub fn falls_on(date: Date, month: i16, day: i16) -> bool {
    let (m, d) = (i16::from(date.month()), i16::from(date.day()));
    (m == month && d == day) || (month == 2 && day == 29 && m == 2 && d == 28 && !is_leap(date.year()))
}

fn utc_date(now: OffsetDateTime, offset_days: i64) -> Option<Date> {
    let d = now.date() + time::Duration::days(offset_days);
    Date::new(d.year() as i16, u8::from(d.month()) as i8, d.day() as i8).ok()
}

#[derive(sqlx::FromRow)]
struct Candidate {
    entity_id: Uuid,
    user_id: Uuid,
    name: String,
    birth_day: i16,
    birth_month: i16,
    birth_year: Option<i16>,
    timezone: String,
    locale: String,
}

/// Creates due birthday notifications; returns how many were created.
pub async fn remind(pool: &PgPool, now: OffsetDateTime) -> Result<u64, Error> {
    // Local dates are within a day of the UTC date: look at those around today and a week ahead.
    let mut months: Vec<i16> = Vec::new();
    let mut days: Vec<i16> = Vec::new();
    for off in [-1, 0, 1, NOTICE_DAYS - 1, NOTICE_DAYS, NOTICE_DAYS + 1] {
        if let Some(d) = utc_date(now, off) {
            months.push(d.month().into());
            days.push(d.day().into());
            if d.month() == 2 && d.day() == 28 {
                months.push(2);
                days.push(29);
            }
        }
    }
    let rows: Vec<Candidate> = sqlx::query_as(
        "SELECT p.entity_id, p.user_id, e.name, p.birth_day, p.birth_month, p.birth_year, u.timezone, u.locale
         FROM people p
         JOIN entities e ON e.id = p.entity_id
         JOIN users u ON u.id = p.user_id
         WHERE p.remind_birthday AND u.disabled_at IS NULL AND p.birth_month IS NOT NULL
           AND (p.birth_month, p.birth_day) IN (SELECT * FROM unnest($1::smallint[], $2::smallint[]))",
    )
    .bind(&months)
    .bind(&days)
    .fetch_all(pool)
    .await
    .map_err(db_err)?;

    let ts = jiff::Timestamp::from_second(now.unix_timestamp()).map_err(Error::internal)?;
    let mut created = 0;
    for c in rows {
        let zone = jiff::tz::TimeZone::get(&c.timezone).unwrap_or(jiff::tz::TimeZone::UTC);
        let local = ts.to_zoned_datetime(zone);
        let today = local.date();
        let t = texts(&c.locale);
        let subject = json!({"kind": "person", "id": c.entity_id});
        if falls_on(today, c.birth_month, c.birth_day) && local.time().hour() >= FROM_HOUR {
            let body = c.birth_year.map(|y| {
                let age = (today.year() - y).to_string();
                fill(t.birthday_age, &[("name", &c.name), ("age", &age)])
            });
            let n = notify_system(
                pool,
                New {
                    user_id: c.user_id,
                    kind: "person.birthday",
                    title: fill(t.birthday_today, &[("name", &c.name)]),
                    body,
                    subject: subject.clone(),
                    priority: Priority::Normal,
                    group_key: None,
                    dedup_key: Some(format!("birthday:{}:{}", c.entity_id, today.year())),
                },
            )
            .await?;
            created += u64::from(n.is_some());
        }
        let Ok(soon) = today.checked_add(jiff::Span::new().days(NOTICE_DAYS)) else {
            continue;
        };
        if falls_on(soon, c.birth_month, c.birth_day) {
            let n = notify_system(
                pool,
                New {
                    user_id: c.user_id,
                    kind: "person.birthday_soon",
                    title: fill(t.birthday_soon, &[("name", &c.name)]),
                    body: None,
                    subject,
                    priority: Priority::Low,
                    group_key: None,
                    dedup_key: Some(format!("birthday-soon:{}:{}", c.entity_id, soon.year())),
                },
            )
            .await?;
            created += u64::from(n.is_some());
        }
    }
    Ok(created)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> Date {
        s.parse().unwrap_or_default()
    }

    #[test]
    fn leap_day_birthdays_fall_on_the_28th_in_common_years() {
        assert!(falls_on(d("2027-02-28"), 2, 29));
        assert!(!falls_on(d("2028-02-28"), 2, 29));
        assert!(falls_on(d("2028-02-29"), 2, 29));
        assert!(falls_on(d("2027-07-14"), 7, 14));
        assert!(!falls_on(d("2027-07-14"), 7, 15));
    }
}
