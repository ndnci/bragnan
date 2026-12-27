//! What a person planned keeps the time zone it was made in (ADR-0227): a schedule made while their account was set to
//! UTC still goes off at 08:00 UTC once the account is right. Here it follows the account, on the same hour of the clock.

use bragnan_core::error::Error;
use bragnan_db::{Tx, db_err};
use jiff::tz::TimeZone;
use serde::Serialize;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::schedule::{self, Schedule};
use crate::{Trigger, care, from_jiff, to_jiff};

/// A zone other than the one of the account, and how many automations and reminders go by it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, sqlx::FromRow, utoipa::ToSchema)]
#[schema(as = AutomationZone)]
pub struct Zone {
    pub timezone: String,
    pub count: i64,
}

/// The zones the caller's automations and reminders to come go by, besides the one of their account.
pub async fn others(tx: &mut Tx, now: OffsetDateTime) -> Result<Vec<Zone>, Error> {
    sqlx::query_as(
        "SELECT a.timezone, count(*) AS count
         FROM automations a JOIN users u ON u.id = a.user_id
         WHERE a.user_id = app_user() AND a.timezone <> u.timezone
           AND (a.trigger = 'schedule' OR (a.trigger = 'once' AND a.run_at > $1))
         GROUP BY a.timezone ORDER BY count(*) DESC, a.timezone",
    )
    .bind(now)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

#[derive(sqlx::FromRow)]
struct Planned {
    id: Uuid,
    trigger: Trigger,
    schedule_kind: Option<String>,
    schedule: Option<String>,
    starts_at: OffsetDateTime,
    ends_at: Option<OffsetDateTime>,
    run_at: Option<OffsetDateTime>,
}

/// The instant whose clock in `to` shows what `at` shows in `from`.
fn same_clock(at: OffsetDateTime, from: &TimeZone, to: &TimeZone) -> Option<OffsetDateTime> {
    let shown = to_jiff(at).to_zoned_datetime(from.clone()).datetime();
    Some(from_jiff(
        to.to_ambiguous_zoned_datetime(shown)
            .compatible()
            .ok()?
            .timestamp(),
    ))
}

/// Everything of the caller that goes by `from` goes by the zone of their account instead: 08:00 stays 08:00. Answers how
/// many were moved. What was to happen once, at an hour already past there, stays as it is: it would never happen.
pub async fn follow(tx: &mut Tx, from: &str, now: OffsetDateTime) -> Result<i64, Error> {
    let to = crate::user_timezone(tx).await?;
    let invalid = |_| Error::field("from", "invalid");
    let (old, new) = (
        schedule::zone(from).map_err(invalid)?,
        schedule::zone(&to).map_err(invalid)?,
    );
    let all: Vec<Planned> = sqlx::query_as(
        "SELECT id, trigger, schedule_kind, schedule, starts_at, ends_at, run_at FROM automations
         WHERE user_id = app_user() AND timezone = $1 AND timezone <> $2 FOR UPDATE",
    )
    .bind(from)
    .bind(&to)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    let mut moved = 0;
    for a in all {
        let mut run_at = a.run_at;
        let next = match a.trigger {
            Trigger::Once => {
                let at = a
                    .run_at
                    .filter(|t| *t > now)
                    .and_then(|t| same_clock(t, &old, &new));
                let Some(at) = at.filter(|t| *t > now) else {
                    continue;
                };
                run_at = Some(at);
                Some(at)
            }
            Trigger::Schedule => a
                .schedule_kind
                .as_deref()
                .zip(a.schedule.as_deref())
                .and_then(|(kind, expr)| Schedule::parse(kind, expr, &to, to_jiff(a.starts_at)).ok())
                .and_then(|s| s.next_after(to_jiff(now.max(a.starts_at - time::Duration::seconds(1)))))
                .map(from_jiff)
                .filter(|t| a.ends_at.is_none_or(|e| *t <= e)),
            // An event or a message: only the day it counts in changes.
            _ => None,
        };
        sqlx::query(
            "UPDATE automations SET timezone = $2, run_at = $3,
                next_run_at = CASE WHEN status = 'active' THEN $4 ELSE NULL END, updated_at = now()
             WHERE id = $1",
        )
        .bind(a.id)
        .bind(&to)
        .bind(run_at)
        .bind(next)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
        // What was proposed for it was shown with the old hours.
        care::outdated(tx, a.id).await?;
        moved += i64::from(matches!(a.trigger, Trigger::Once | Trigger::Schedule));
    }
    Ok(moved)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use time::macros::datetime;

    #[test]
    fn the_clock_shows_the_same_hour() {
        let zone = |name: &str| schedule::zone(name).unwrap();
        let (utc, paris, tokyo) = (zone("UTC"), zone("Europe/Paris"), zone("Asia/Tokyo"));
        // In winter, then in summer.
        let at = datetime!(2027-01-10 08:00 UTC);
        assert_eq!(
            same_clock(at, &utc, &paris),
            Some(datetime!(2027-01-10 07:00 UTC))
        );
        let at = datetime!(2027-07-10 08:00 UTC);
        assert_eq!(
            same_clock(at, &utc, &paris),
            Some(datetime!(2027-07-10 06:00 UTC))
        );
        assert_eq!(
            same_clock(datetime!(2027-01-10 07:00 UTC), &paris, &tokyo),
            Some(datetime!(2027-01-09 23:00 UTC))
        );
    }
}
