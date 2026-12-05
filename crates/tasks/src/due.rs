//! Due dates: a day (all day, in the user's time zone) or an exact instant.

use bragnan_core::error::Error;
use bragnan_db::{Tx, db_err, sqlx};
use time::OffsetDateTime;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Due {
    /// All day, in the user's time zone.
    Day(jiff::civil::Date),
    At(OffsetDateTime),
}

impl Due {
    /// `YYYY-MM-DD` (a day) or an RFC 3339 instant.
    pub fn parse(s: &str) -> Option<Self> {
        let s = s.trim();
        if let Ok(at) = OffsetDateTime::parse(s, &time::format_description::well_known::Rfc3339) {
            return Some(Due::At(at));
        }
        if s.len() == 10 {
            return s.parse::<jiff::civil::Date>().ok().map(Due::Day);
        }
        None
    }

    /// The instant to store and whether it has a time. A day becomes the start of that day in the
    /// caller's time zone.
    pub async fn resolve(self, tx: &mut Tx) -> Result<(OffsetDateTime, bool), Error> {
        match self {
            Due::At(at) => Ok((at, true)),
            Due::Day(d) => {
                let tz: String = sqlx::query_scalar("SELECT timezone FROM users WHERE id = app_user()")
                    .fetch_optional(&mut **tx)
                    .await
                    .map_err(db_err)?
                    .unwrap_or_else(|| "UTC".into());
                Ok((start_of_day(d, &tz)?, false))
            }
        }
    }
}

/// The first instant of `d` in time zone `tz` (UTC when the zone is unknown).
pub fn start_of_day(d: jiff::civil::Date, tz: &str) -> Result<OffsetDateTime, Error> {
    let zone = jiff::tz::TimeZone::get(tz).unwrap_or(jiff::tz::TimeZone::UTC);
    // A missing local midnight (DST gap) resolves to the first instant after it.
    let zoned = d
        .to_datetime(jiff::civil::Time::midnight())
        .to_zoned_datetime(zone)
        .map_err(|_| Error::field("due", "invalid"))?;
    OffsetDateTime::from_unix_timestamp(zoned.timestamp().as_second())
        .map_err(|_| Error::field("due", "invalid"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_and_instants_parse() {
        assert!(matches!(Due::parse("2027-03-14"), Some(Due::Day(_))));
        assert!(matches!(
            Due::parse("2027-03-14T09:30:00+01:00"),
            Some(Due::At(_))
        ));
        assert_eq!(Due::parse("tomorrow"), None);
        assert_eq!(Due::parse("2027-02-30"), None);
    }

    #[test]
    fn a_day_starts_at_local_midnight() {
        let d: jiff::civil::Date = "2027-07-01".parse().unwrap_or_default();
        let paris = start_of_day(d, "Europe/Paris")
            .map(|t| t.unix_timestamp())
            .unwrap_or(0);
        let utc = start_of_day(d, "UTC").map(|t| t.unix_timestamp()).unwrap_or(0);
        assert_eq!(utc - paris, 2 * 3600);
        // Unknown zones fall back to UTC.
        assert_eq!(
            start_of_day(d, "Mars/Olympus")
                .map(|t| t.unix_timestamp())
                .unwrap_or(0),
            utc
        );
    }
}
