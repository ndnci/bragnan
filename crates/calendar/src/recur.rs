//! Recurring events expanded for display (RFC 5545 §3.3.10, §3.8.5).
//!
//! A series repeats in wall-clock time in its own zone: a weekly meeting at 09:00 in Paris stays at
//! 09:00 across daylight saving changes. So the rule is expanded by the `rrule` crate on wall-clock
//! times (given to it as UTC, which has no transitions), and each occurrence is then placed in the
//! series' zone with jiff. `UNTIL` (an instant) is turned into the same wall clock first.

use chrono::{Datelike, TimeZone as _, Timelike};
use jiff::civil::DateTime;
use jiff::tz::TimeZone;
use rrule::{RRule, RRuleSet, Tz, Unvalidated};
use time::OffsetDateTime;

use crate::{EventTime, ical, instant_date};

/// Occurrences returned for one series and range at most.
pub const MAX_OCCURRENCES: u16 = 1000;

/// A recurring event as stored.
#[derive(Debug, Clone)]
pub struct Series<'a> {
    pub start: EventTime,
    pub end: EventTime,
    pub time_zone: Option<&'a str>,
    pub rrule: &'a str,
    pub rdates: &'a [OffsetDateTime],
    pub exdates: &'a [OffsetDateTime],
}

fn zone_of(name: Option<&str>) -> TimeZone {
    name.and_then(ical::zone).map(|(_, z)| z).unwrap_or(TimeZone::UTC)
}

fn wall(t: OffsetDateTime, zone: &TimeZone) -> DateTime {
    jiff::Timestamp::from_second(t.unix_timestamp())
        .unwrap_or_default()
        .to_zoned_datetime(zone.clone())
        .datetime()
}

fn to_chrono(dt: DateTime) -> Option<chrono::DateTime<Tz>> {
    Tz::UTC
        .with_ymd_and_hms(
            i32::from(dt.year()),
            dt.month() as u32,
            dt.day() as u32,
            dt.hour() as u32,
            dt.minute() as u32,
            dt.second() as u32,
        )
        .single()
}

fn from_chrono(c: &chrono::DateTime<Tz>) -> Option<DateTime> {
    let d = jiff::civil::Date::new(c.year() as i16, c.month() as i8, c.day() as i8).ok()?;
    let t = jiff::civil::Time::new(c.hour() as i8, c.minute() as i8, c.second() as i8, 0).ok()?;
    Some(d.to_datetime(t))
}

/// The rule with `UNTIL` in the series' wall clock (an all-day series ends with its day).
fn wall_rule(rule: &str, zone: &TimeZone, all_day: bool) -> String {
    rule.trim()
        .trim_start_matches("RRULE:")
        .split(';')
        .filter(|p| !p.is_empty())
        .map(|part| {
            let Some(v) = part
                .strip_prefix("UNTIL=")
                .or_else(|| part.strip_prefix("until="))
            else {
                return part.to_owned();
            };
            let until = if v.len() == 8 {
                ical::civil_date(v).map(|d| d.at(23, 59, 59, 0))
            } else {
                let p = ical::Prop::new("UNTIL", v);
                ical::read_time(&p, zone).map(|(t, _)| match t {
                    EventTime::At(at) if !all_day => wall(at, zone),
                    EventTime::At(at) => wall(at, &TimeZone::UTC),
                    EventTime::Date(d) => d.at(23, 59, 59, 0),
                })
            };
            match until {
                Some(u) => format!(
                    "UNTIL={:04}{:02}{:02}T{:02}{:02}{:02}Z",
                    u.year(),
                    u.month(),
                    u.day(),
                    u.hour(),
                    u.minute(),
                    u.second()
                ),
                None => String::new(),
            }
        })
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join(";")
}

/// The occurrences of a series that overlap `[from, to)`, with their ends. An invalid rule gives
/// the first occurrence only (the event is still shown).
pub fn occurrences(s: &Series<'_>, from: OffsetDateTime, to: OffsetDateTime) -> Vec<(EventTime, EventTime)> {
    let all_day = s.start.is_date();
    let zone = if all_day {
        TimeZone::UTC
    } else {
        zone_of(s.time_zone)
    };
    let length = s.end.instant() - s.start.instant();
    let overlaps =
        |st: OffsetDateTime| st < to && st + length > from || (length.is_zero() && st >= from && st < to);
    let first = || {
        if overlaps(s.start.instant()) {
            vec![(s.start, s.end)]
        } else {
            Vec::new()
        }
    };
    let start_wall = match s.start {
        EventTime::Date(d) => d.at(0, 0, 0, 0),
        EventTime::At(t) => wall(t, &zone),
    };
    let Some(dt_start) = to_chrono(start_wall) else {
        return first();
    };
    let Ok(rule) = wall_rule(s.rrule, &zone, all_day).parse::<RRule<Unvalidated>>() else {
        return first();
    };
    let Ok(rule) = rule.validate(dt_start) else {
        return first();
    };
    let mut set = RRuleSet::new(dt_start).rrule(rule);
    for r in s.rdates.iter().take(500) {
        if let Some(c) = to_chrono(wall(*r, &zone)) {
            set = set.rdate(c);
        }
    }
    // A day of margin each side: the wall clock is within a day of the instant.
    let margin = time::Duration::days(1);
    let (Some(after), Some(before)) = (
        to_chrono(wall(from - length - margin, &zone)),
        to_chrono(wall(to + margin, &zone)),
    ) else {
        return first();
    };
    let found = set.after(after).before(before).all(MAX_OCCURRENCES);
    let excluded = |st: &EventTime| {
        s.exdates.iter().any(|x| match st {
            EventTime::Date(d) => instant_date(*x) == *d,
            EventTime::At(t) => x == t,
        })
    };
    let mut out = Vec::new();
    for c in &found.dates {
        let Some(w) = from_chrono(c) else { continue };
        let start = if all_day {
            EventTime::Date(w.date())
        } else {
            match ical::place(w, &zone) {
                Some(t) => EventTime::At(t),
                None => continue,
            }
        };
        if excluded(&start) || !overlaps(start.instant()) {
            continue;
        }
        let end = match start {
            EventTime::Date(d) => {
                let days = (length.whole_days()).max(1);
                EventTime::Date(d.checked_add(jiff::Span::new().days(days)).unwrap_or(d))
            }
            EventTime::At(t) => EventTime::At(t + length),
        };
        out.push((start, end));
    }
    out
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use jiff::civil::Date;

    fn paris(y: i16, m: i8, d: i8, h: i8) -> OffsetDateTime {
        ical::place(
            DateTime::new(y, m, d, h, 0, 0, 0).unwrap(),
            &TimeZone::get("Europe/Paris").unwrap(),
        )
        .unwrap()
    }

    fn utc(y: i32, m: u8, d: u8) -> OffsetDateTime {
        time::Date::from_calendar_date(y, time::Month::try_from(m).unwrap(), d)
            .unwrap()
            .midnight()
            .assume_utc()
    }

    #[test]
    fn a_weekly_meeting_keeps_its_wall_clock_across_daylight_saving() {
        // Mondays 09:00 in Paris; summer time ends on Sunday 25 October 2026.
        let s = Series {
            start: EventTime::At(paris(2026, 10, 5, 9)),
            end: EventTime::At(paris(2026, 10, 5, 10)),
            time_zone: Some("Europe/Paris"),
            rrule: "FREQ=WEEKLY;BYDAY=MO;COUNT=6",
            rdates: &[],
            exdates: &[paris(2026, 10, 19, 9)],
        };
        let got = occurrences(&s, utc(2026, 10, 1), utc(2026, 12, 1));
        let hours: Vec<u8> = got.iter().map(|(st, _)| st.instant().hour()).collect();
        // 07:00 UTC in summer, 08:00 UTC in winter; the 19th is excluded.
        assert_eq!(hours, vec![7, 7, 8, 8, 8]);
        assert!(
            got.iter()
                .all(|(st, en)| (en.instant() - st.instant()).whole_hours() == 1)
        );
        // Only what overlaps the range.
        let one = occurrences(&s, utc(2026, 11, 2), utc(2026, 11, 3));
        assert_eq!(one.len(), 1);
    }

    #[test]
    fn until_is_an_instant_and_all_day_series_stay_on_their_days() {
        let s = Series {
            start: EventTime::At(paris(2026, 3, 27, 23)),
            end: EventTime::At(paris(2026, 3, 27, 23) + time::Duration::minutes(30)),
            time_zone: Some("Europe/Paris"),
            // Until 22:00 UTC on the 29th = 00:00 on the 30th in Paris (summer time from the 29th).
            rrule: "FREQ=DAILY;UNTIL=20260329T220000Z",
            rdates: &[],
            exdates: &[],
        };
        assert_eq!(occurrences(&s, utc(2026, 3, 1), utc(2026, 4, 30)).len(), 3);

        let birthday = Series {
            start: EventTime::Date(Date::constant(2020, 2, 29)),
            end: EventTime::Date(Date::constant(2020, 3, 1)),
            time_zone: None,
            rrule: "FREQ=YEARLY",
            rdates: &[],
            exdates: &[],
        };
        let got = occurrences(&birthday, utc(2023, 1, 1), utc(2029, 1, 1));
        // RFC 5545: an invalid date (29 February) is skipped.
        assert_eq!(
            got.iter().map(|(s, _)| s.instant().year()).collect::<Vec<_>>(),
            vec![2024, 2028]
        );
        assert!(matches!(got[0], (EventTime::Date(_), EventTime::Date(_))));
    }

    #[test]
    fn a_broken_rule_still_shows_the_first_occurrence() {
        let s = Series {
            start: EventTime::At(utc(2026, 1, 5)),
            end: EventTime::At(utc(2026, 1, 5) + time::Duration::hours(1)),
            time_zone: None,
            rrule: "FREQ=SOMETIMES",
            rdates: &[],
            exdates: &[],
        };
        assert_eq!(occurrences(&s, utc(2026, 1, 1), utc(2026, 2, 1)).len(), 1);
        assert!(occurrences(&s, utc(2026, 2, 1), utc(2026, 3, 1)).is_empty());
    }
}
