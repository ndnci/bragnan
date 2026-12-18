//! Recurring events expanded for display (RFC 5545 §3.3.10, §3.8.5).
//!
//! A series repeats in wall-clock time in its own zone: a weekly meeting at 09:00 in Paris stays at
//! 09:00 across daylight saving changes. So the rule is expanded on wall-clock times by
//! [`crate::rrule`], and each occurrence is then placed in the series' zone with jiff: a time that
//! does not exist (the hour skipped in spring) moves forward by the length of the gap, a time that
//! exists twice (the hour repeated in autumn) is the first one (§3.3.5). `UNTIL` (an instant) is
//! turned into the same wall clock first.

use jiff::civil::DateTime;
use jiff::tz::TimeZone;
use time::OffsetDateTime;

use crate::rrule::{self, Freq, Rule, Until};
use crate::{EventTime, ical, instant_date};

/// Occurrences returned for one series and range at most.
pub const MAX_OCCURRENCES: u16 = 1000;

/// RDATEs of one series taken into account at most.
const MAX_RDATES: usize = 500;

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

/// `UNTIL` in the series' wall clock (an all-day series ends with its day; a floating time is read
/// in the series' zone).
fn until_wall(until: Until, zone: &TimeZone, all_day: bool) -> Option<DateTime> {
    let clock = if all_day { &TimeZone::UTC } else { zone };
    match until {
        Until::Date(d) => Some(d.at(23, 59, 59, 0)),
        Until::Utc(t) => ical::place(t, &TimeZone::UTC).map(|at| wall(at, clock)),
        Until::Local(t) => ical::place(t, zone).map(|at| wall(at, clock)),
    }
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
    let Ok(rule) = s.rrule.parse::<Rule>() else {
        return first();
    };
    // A series of days repeats daily at most.
    if all_day && rule.freq < Freq::Daily {
        return first();
    }
    let until = match rule.until {
        None => None,
        Some(u) => match until_wall(u, &zone, all_day) {
            Some(w) => Some(w),
            None => return first(),
        },
    };
    // A day of margin each side: the wall clock is within a day of the instant.
    let margin = time::Duration::days(1);
    let (after, before) = (wall(from - length - margin, &zone), wall(to + margin, &zone));
    let max = usize::from(MAX_OCCURRENCES);
    let mut found = rrule::expand(&rule, start_wall, all_day, until, after, before, max);
    found.extend(
        s.rdates
            .iter()
            .take(MAX_RDATES)
            .map(|r| wall(*r, &zone))
            .filter(|w| *w >= after && *w <= before),
    );
    found.sort_unstable();
    found.dedup();
    found.truncate(max);
    let excluded = |st: &EventTime| {
        s.exdates.iter().any(|x| match st {
            EventTime::Date(d) => instant_date(*x) == *d,
            EventTime::At(t) => x == t,
        })
    };
    let mut out: Vec<(EventTime, EventTime)> = Vec::new();
    for w in found {
        let start = if all_day {
            EventTime::Date(w.date())
        } else {
            match ical::place(w, &zone) {
                Some(t) => EventTime::At(t),
                None => continue,
            }
        };
        // Two wall times can be one instant (a time skipped in spring moves onto the next one).
        if out.last().is_some_and(|(last, _)| *last == start) {
            continue;
        }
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

    fn at(zone: &str, v: &str) -> OffsetDateTime {
        ical::place(ical::civil_datetime(v).unwrap(), &TimeZone::get(zone).unwrap()).unwrap()
    }

    fn timed<'a>(zone: &'a str, start: &str, rule: &'a str) -> Series<'a> {
        let st = at(zone, start);
        Series {
            start: EventTime::At(st),
            end: EventTime::At(st + time::Duration::hours(1)),
            time_zone: Some(zone),
            rrule: rule,
            rdates: &[],
            exdates: &[],
        }
    }

    /// The starts as wall-clock times in `zone`.
    fn walls(got: &[(EventTime, EventTime)], zone: &str) -> Vec<String> {
        let z = TimeZone::get(zone).unwrap();
        got.iter()
            .map(|(s, _)| wall(s.instant(), &z).strftime("%Y%m%dT%H%M%S").to_string())
            .collect()
    }

    fn utc_hours(got: &[(EventTime, EventTime)]) -> Vec<String> {
        got.iter()
            .map(|(s, _)| {
                let t = s.instant();
                format!("{:02}T{:02}{:02}", t.day(), t.hour(), t.minute())
            })
            .collect()
    }

    /// Days written `1997-09: 2,4,10-12,20-30/2; 1997-10: 1` at `time` (`T090000`).
    fn days(spec: &str, time: &str) -> Vec<String> {
        let mut out = Vec::new();
        for group in spec.split(';') {
            let (ym, list) = group.split_once(':').unwrap();
            let (y, m) = ym.trim().split_once('-').unwrap();
            for item in list.split(',') {
                let (range, step) = item.trim().split_once('/').unwrap_or((item.trim(), "1"));
                let (a, b) = range.split_once('-').unwrap_or((range, range));
                let (a, b, step): (u32, u32, usize) =
                    (a.parse().unwrap(), b.parse().unwrap(), step.parse().unwrap());
                for d in (a..=b).step_by(step) {
                    out.push(format!("{y}{m}{d:02}{time}"));
                }
            }
        }
        out
    }

    /// Start, rule, EXDATE, whether the rule ends, the starts expected.
    type Example = (
        &'static str,
        &'static str,
        Option<&'static str>,
        bool,
        Vec<String>,
    );

    /// Every example of RFC 5545 §3.8.5.3, in New York, with the dates the RFC lists. A rule
    /// with an end is expanded until 2010 (nothing more may come); one without is compared up to
    /// its last listed date.
    #[test]
    fn the_examples_of_rfc_5545() {
        const T: &str = "T090000";
        let every_20_minutes: Vec<String> = [2, 3]
            .iter()
            .flat_map(|d| {
                (9..=16).flat_map(move |h| [0, 20, 40].map(|m| format!("199709{d:02}T{h:02}{m:02}00")))
            })
            .collect();
        let cases: Vec<Example> = vec![
            (
                "19970902T090000",
                "FREQ=DAILY;COUNT=10",
                None,
                true,
                days("1997-09: 2-11", T),
            ),
            (
                "19970902T090000",
                "FREQ=DAILY;UNTIL=19971224T000000Z",
                None,
                true,
                days("1997-09: 2-30; 1997-10: 1-31; 1997-11: 1-30; 1997-12: 1-23", T),
            ),
            (
                "19970902T090000",
                "FREQ=DAILY;INTERVAL=2",
                None,
                false,
                days(
                    "1997-09: 2-30/2; 1997-10: 2-24/2, 26-30/2; 1997-11: 1-29/2; 1997-12: 1-3/2",
                    T,
                ),
            ),
            (
                "19970902T090000",
                "FREQ=DAILY;INTERVAL=10;COUNT=5",
                None,
                true,
                days("1997-09: 2,12,22; 1997-10: 2,12", T),
            ),
            (
                "19980101T090000",
                "FREQ=YEARLY;UNTIL=20000131T140000Z;BYMONTH=1;BYDAY=SU,MO,TU,WE,TH,FR,SA",
                None,
                true,
                days("1998-01: 1-31; 1999-01: 1-31; 2000-01: 1-31", T),
            ),
            (
                "19980101T090000",
                "FREQ=DAILY;UNTIL=20000131T140000Z;BYMONTH=1",
                None,
                true,
                days("1998-01: 1-31; 1999-01: 1-31; 2000-01: 1-31", T),
            ),
            (
                "19970902T090000",
                "FREQ=WEEKLY;COUNT=10",
                None,
                true,
                days("1997-09: 2,9,16,23,30; 1997-10: 7,14,21,28; 1997-11: 4", T),
            ),
            (
                "19970902T090000",
                "FREQ=WEEKLY;UNTIL=19971224T000000Z",
                None,
                true,
                days(
                    "1997-09: 2,9,16,23,30; 1997-10: 7,14,21,28; 1997-11: 4,11,18,25; 1997-12: 2,9,16,23",
                    T,
                ),
            ),
            (
                "19970902T090000",
                "FREQ=WEEKLY;INTERVAL=2;WKST=SU",
                None,
                false,
                days(
                    "1997-09: 2,16,30; 1997-10: 14,28; 1997-11: 11,25; 1997-12: 9,23; 1998-01: 6,20; 1998-02: 3,17",
                    T,
                ),
            ),
            (
                "19970902T090000",
                "FREQ=WEEKLY;UNTIL=19971007T000000Z;WKST=SU;BYDAY=TU,TH",
                None,
                true,
                days("1997-09: 2,4,9,11,16,18,23,25,30; 1997-10: 2", T),
            ),
            (
                "19970902T090000",
                "FREQ=WEEKLY;COUNT=10;WKST=SU;BYDAY=TU,TH",
                None,
                true,
                days("1997-09: 2,4,9,11,16,18,23,25,30; 1997-10: 2", T),
            ),
            (
                "19970901T090000",
                "FREQ=WEEKLY;INTERVAL=2;UNTIL=19971224T000000Z;WKST=SU;BYDAY=MO,WE,FR",
                None,
                true,
                days(
                    "1997-09: 1,3,5,15,17,19,29; 1997-10: 1,3,13,15,17,27,29,31; 1997-11: 10,12,14,24,26,28; \
                     1997-12: 8,10,12,22",
                    T,
                ),
            ),
            (
                "19970902T090000",
                "FREQ=WEEKLY;INTERVAL=2;COUNT=8;WKST=SU;BYDAY=TU,TH",
                None,
                true,
                days("1997-09: 2,4,16,18,30; 1997-10: 2,14,16", T),
            ),
            (
                "19970905T090000",
                "FREQ=MONTHLY;COUNT=10;BYDAY=1FR",
                None,
                true,
                days(
                    "1997-09: 5; 1997-10: 3; 1997-11: 7; 1997-12: 5; 1998-01: 2; 1998-02: 6; 1998-03: 6; \
                     1998-04: 3; 1998-05: 1; 1998-06: 5",
                    T,
                ),
            ),
            (
                "19970905T090000",
                "FREQ=MONTHLY;UNTIL=19971224T000000Z;BYDAY=1FR",
                None,
                true,
                days("1997-09: 5; 1997-10: 3; 1997-11: 7; 1997-12: 5", T),
            ),
            (
                "19970907T090000",
                "FREQ=MONTHLY;INTERVAL=2;COUNT=10;BYDAY=1SU,-1SU",
                None,
                true,
                days(
                    "1997-09: 7,28; 1997-11: 2,30; 1998-01: 4,25; 1998-03: 1,29; 1998-05: 3,31",
                    T,
                ),
            ),
            (
                "19970922T090000",
                "FREQ=MONTHLY;COUNT=6;BYDAY=-2MO",
                None,
                true,
                days(
                    "1997-09: 22; 1997-10: 20; 1997-11: 17; 1997-12: 22; 1998-01: 19; 1998-02: 16",
                    T,
                ),
            ),
            (
                "19970928T090000",
                "FREQ=MONTHLY;BYMONTHDAY=-3",
                None,
                false,
                days(
                    "1997-09: 28; 1997-10: 29; 1997-11: 28; 1997-12: 29; 1998-01: 29; 1998-02: 26",
                    T,
                ),
            ),
            (
                "19970902T090000",
                "FREQ=MONTHLY;COUNT=10;BYMONTHDAY=2,15",
                None,
                true,
                days(
                    "1997-09: 2,15; 1997-10: 2,15; 1997-11: 2,15; 1997-12: 2,15; 1998-01: 2,15",
                    T,
                ),
            ),
            (
                "19970930T090000",
                "FREQ=MONTHLY;COUNT=10;BYMONTHDAY=1,-1",
                None,
                true,
                days(
                    "1997-09: 30; 1997-10: 1,31; 1997-11: 1,30; 1997-12: 1,31; 1998-01: 1,31; 1998-02: 1",
                    T,
                ),
            ),
            (
                "19970910T090000",
                "FREQ=MONTHLY;INTERVAL=18;COUNT=10;BYMONTHDAY=10,11,12,13,14,15",
                None,
                true,
                days("1997-09: 10-15; 1999-03: 10-13", T),
            ),
            (
                "19970902T090000",
                "FREQ=MONTHLY;INTERVAL=2;BYDAY=TU",
                None,
                false,
                days(
                    "1997-09: 2,9,16,23,30; 1997-11: 4,11,18,25; 1998-01: 6,13,20,27; 1998-03: 3,10,17,24,31",
                    T,
                ),
            ),
            (
                "19970610T090000",
                "FREQ=YEARLY;COUNT=10;BYMONTH=6,7",
                None,
                true,
                days(
                    "1997-06: 10; 1997-07: 10; 1998-06: 10; 1998-07: 10; 1999-06: 10; 1999-07: 10; \
                     2000-06: 10; 2000-07: 10; 2001-06: 10; 2001-07: 10",
                    T,
                ),
            ),
            (
                "19970310T090000",
                "FREQ=YEARLY;INTERVAL=2;COUNT=10;BYMONTH=1,2,3",
                None,
                true,
                days(
                    "1997-03: 10; 1999-01: 10; 1999-02: 10; 1999-03: 10; 2001-01: 10; 2001-02: 10; \
                     2001-03: 10; 2003-01: 10; 2003-02: 10; 2003-03: 10",
                    T,
                ),
            ),
            (
                "19970101T090000",
                "FREQ=YEARLY;INTERVAL=3;COUNT=10;BYYEARDAY=1,100,200",
                None,
                true,
                days(
                    "1997-01: 1; 1997-04: 10; 1997-07: 19; 2000-01: 1; 2000-04: 9; 2000-07: 18; 2003-01: 1; \
                     2003-04: 10; 2003-07: 19; 2006-01: 1",
                    T,
                ),
            ),
            (
                "19970519T090000",
                "FREQ=YEARLY;BYDAY=20MO",
                None,
                false,
                days("1997-05: 19; 1998-05: 18; 1999-05: 17", T),
            ),
            (
                "19970512T090000",
                "FREQ=YEARLY;BYWEEKNO=20;BYDAY=MO",
                None,
                false,
                days("1997-05: 12; 1998-05: 11; 1999-05: 17", T),
            ),
            (
                "19970313T090000",
                "FREQ=YEARLY;BYMONTH=3;BYDAY=TH",
                None,
                false,
                days("1997-03: 13,20,27; 1998-03: 5,12,19,26; 1999-03: 4,11,18,25", T),
            ),
            (
                "19970605T090000",
                "FREQ=YEARLY;BYDAY=TH;BYMONTH=6,7,8",
                None,
                false,
                days(
                    "1997-06: 5,12,19,26; 1997-07: 3,10,17,24,31; 1997-08: 7,14,21,28; \
                     1998-06: 4,11,18,25; 1998-07: 2,9,16,23,30; 1998-08: 6,13,20,27; \
                     1999-06: 3,10,17,24; 1999-07: 1,8,15,22,29; 1999-08: 5,12,19,26",
                    T,
                ),
            ),
            (
                "19970902T090000",
                "FREQ=MONTHLY;BYDAY=FR;BYMONTHDAY=13",
                Some("19970902T090000"),
                false,
                days(
                    "1998-02: 13; 1998-03: 13; 1998-11: 13; 1999-08: 13; 2000-10: 13",
                    T,
                ),
            ),
            (
                "19970913T090000",
                "FREQ=MONTHLY;BYDAY=SA;BYMONTHDAY=7,8,9,10,11,12,13",
                None,
                false,
                days(
                    "1997-09: 13; 1997-10: 11; 1997-11: 8; 1997-12: 13; 1998-01: 10; 1998-02: 7; \
                     1998-03: 7; 1998-04: 11; 1998-05: 9; 1998-06: 13",
                    T,
                ),
            ),
            (
                "19961105T090000",
                "FREQ=YEARLY;INTERVAL=4;BYMONTH=11;BYDAY=TU;BYMONTHDAY=2,3,4,5,6,7,8",
                None,
                false,
                days("1996-11: 5; 2000-11: 7; 2004-11: 2", T),
            ),
            (
                "19970904T090000",
                "FREQ=MONTHLY;COUNT=3;BYDAY=TU,WE,TH;BYSETPOS=3",
                None,
                true,
                days("1997-09: 4; 1997-10: 7; 1997-11: 6", T),
            ),
            (
                "19970929T090000",
                "FREQ=MONTHLY;BYDAY=MO,TU,WE,TH,FR;BYSETPOS=-2",
                None,
                false,
                days(
                    "1997-09: 29; 1997-10: 30; 1997-11: 27; 1997-12: 30; 1998-01: 29; 1998-02: 26; 1998-03: 30",
                    T,
                ),
            ),
            // The RFC prints UNTIL=19970902T170000Z (13:00 in New York), which ends before 15:00;
            // its erratum 3883 corrects it to 21:00 UTC (17:00 in New York).
            (
                "19970902T090000",
                "FREQ=HOURLY;INTERVAL=3;UNTIL=19970902T210000Z",
                None,
                true,
                ["19970902T090000", "19970902T120000", "19970902T150000"]
                    .map(String::from)
                    .to_vec(),
            ),
            (
                "19970902T090000",
                "FREQ=HOURLY;INTERVAL=3;UNTIL=19970902T170000Z",
                None,
                true,
                ["19970902T090000", "19970902T120000"].map(String::from).to_vec(),
            ),
            (
                "19970902T090000",
                "FREQ=MINUTELY;INTERVAL=15;COUNT=6",
                None,
                true,
                ["090000", "091500", "093000", "094500", "100000", "101500"]
                    .map(|t| format!("19970902T{t}"))
                    .to_vec(),
            ),
            (
                "19970902T090000",
                "FREQ=MINUTELY;INTERVAL=90;COUNT=4",
                None,
                true,
                ["090000", "103000", "120000", "133000"]
                    .map(|t| format!("19970902T{t}"))
                    .to_vec(),
            ),
            (
                "19970902T090000",
                "FREQ=DAILY;BYHOUR=9,10,11,12,13,14,15,16;BYMINUTE=0,20,40",
                None,
                false,
                every_20_minutes.clone(),
            ),
            (
                "19970902T090000",
                "FREQ=MINUTELY;INTERVAL=20;BYHOUR=9,10,11,12,13,14,15,16",
                None,
                false,
                every_20_minutes,
            ),
            (
                "19970805T090000",
                "FREQ=WEEKLY;INTERVAL=2;COUNT=4;BYDAY=TU,SU;WKST=MO",
                None,
                true,
                days("1997-08: 5,10,19,24", T),
            ),
            (
                "19970805T090000",
                "FREQ=WEEKLY;INTERVAL=2;COUNT=4;BYDAY=TU,SU;WKST=SU",
                None,
                true,
                days("1997-08: 5,17,19,31", T),
            ),
            (
                "20070115T090000",
                "FREQ=MONTHLY;BYMONTHDAY=15,30;COUNT=5",
                None,
                true,
                days("2007-01: 15,30; 2007-02: 15; 2007-03: 15,30", T),
            ),
        ];
        const NY: &str = "America/New_York";
        for (start, rule, exdate, bounded, want) in cases {
            let exdates: Vec<OffsetDateTime> = exdate.map(|e| at(NY, e)).into_iter().collect();
            let s = Series {
                exdates: &exdates,
                ..timed(NY, start, rule)
            };
            let to = if bounded {
                utc(2010, 1, 1)
            } else {
                at(NY, want.last().unwrap()) + time::Duration::minutes(1)
            };
            let got = occurrences(&s, at(NY, start), to);
            assert_eq!(walls(&got, NY), want, "{rule}");
        }

        // 09:00 is 13:00 UTC in summer time and 14:00 UTC in winter time.
        let s = timed(NY, "19970902T090000", "FREQ=DAILY;UNTIL=19971224T000000Z");
        let got = occurrences(&s, utc(1997, 9, 1), utc(1998, 1, 1));
        let hours = utc_hours(&got);
        assert_eq!(hours[0], "02T1300");
        assert_eq!(hours[got.len() - 1], "23T1400");
        let edt = hours.iter().filter(|h| h.ends_with("1300")).count();
        assert_eq!(edt, 29 + 25, "summer time until 26 October");
    }

    #[test]
    fn a_time_skipped_or_repeated_by_daylight_saving_is_placed_as_rfc_5545_says() {
        const P: &str = "Europe/Paris";
        // 29 March 2026: 02:00 to 03:00 does not exist; 02:30 moves forward by the gap, to 03:30
        // summer time (01:30 UTC).
        let s = timed(P, "20260327T023000", "FREQ=DAILY;COUNT=4");
        let got = occurrences(&s, utc(2026, 3, 1), utc(2026, 4, 30));
        assert_eq!(utc_hours(&got), ["27T0130", "28T0130", "29T0130", "30T0030"]);
        // 25 October 2026: 02:00 to 03:00 happens twice; 02:30 is the first one (summer time).
        let s = timed(P, "20261024T023000", "FREQ=DAILY;COUNT=3");
        let got = occurrences(&s, utc(2026, 10, 1), utc(2026, 11, 30));
        assert_eq!(utc_hours(&got), ["24T0030", "25T0030", "26T0130"]);
        // Hourly across the gap: 02:00 becomes 03:00, which is there already, and is shown once.
        let s = timed(P, "20260329T000000", "FREQ=HOURLY;COUNT=5");
        let got = occurrences(&s, utc(2026, 3, 1), utc(2026, 4, 30));
        assert_eq!(utc_hours(&got), ["28T2300", "29T0000", "29T0100", "29T0200"]);
    }

    #[test]
    fn all_day_series_with_exdates_rdates_and_until() {
        let d = |m: i8, day: i8| EventTime::Date(Date::constant(2026, m, day));
        let exdates = [utc(2026, 1, 12)];
        let rdates = [utc(2026, 1, 7), utc(2026, 1, 19)];
        let s = Series {
            start: d(1, 5),
            end: d(1, 6),
            time_zone: Some("Europe/Paris"),
            rrule: "FREQ=WEEKLY;COUNT=4",
            rdates: &rdates,
            exdates: &exdates,
        };
        let got = occurrences(&s, utc(2026, 1, 1), utc(2026, 3, 1));
        // The 12th is excluded, the 7th added, the 19th given twice and shown once.
        assert_eq!(
            got,
            vec![
                (d(1, 5), d(1, 6)),
                (d(1, 7), d(1, 8)),
                (d(1, 19), d(1, 20)),
                (d(1, 26), d(1, 27))
            ]
        );
        // UNTIL as a date ends with that day; BYHOUR does not apply to days.
        let s = Series {
            rrule: "FREQ=DAILY;UNTIL=20260108;BYHOUR=9",
            rdates: &[],
            exdates: &[],
            ..s
        };
        let got = occurrences(&s, utc(2026, 1, 1), utc(2026, 3, 1));
        assert_eq!(
            got.iter().map(|(s, _)| *s).collect::<Vec<_>>(),
            [d(1, 5), d(1, 6), d(1, 7), d(1, 8)]
        );
        // A series of days does not repeat every hour.
        let s = Series {
            rrule: "FREQ=HOURLY;COUNT=3",
            ..s
        };
        assert_eq!(occurrences(&s, utc(2026, 1, 1), utc(2026, 3, 1)).len(), 1);
    }

    #[test]
    fn rdates_exdates_and_count() {
        const P: &str = "Europe/Paris";
        // COUNT counts the occurrences of the rule; an EXDATE does not give one back.
        let exdates = [at(P, "20260112T090000")];
        let s = Series {
            exdates: &exdates,
            ..timed(P, "20260105T090000", "FREQ=WEEKLY;COUNT=3")
        };
        let got = occurrences(&s, utc(2026, 1, 1), utc(2026, 6, 1));
        assert_eq!(walls(&got, P), ["20260105T090000", "20260119T090000"]);
        // An RDATE adds an occurrence (with the series' length), one already there stays one, an
        // EXDATE removes an RDATE too.
        let rdates = [
            at(P, "20260107T140000"),
            at(P, "20260119T090000"),
            at(P, "20260121T090000"),
        ];
        let exdates = [at(P, "20260121T090000")];
        let s = Series {
            rdates: &rdates,
            exdates: &exdates,
            ..timed(P, "20260105T090000", "FREQ=WEEKLY;COUNT=3")
        };
        let got = occurrences(&s, utc(2026, 1, 1), utc(2026, 6, 1));
        assert_eq!(
            walls(&got, P),
            [
                "20260105T090000",
                "20260107T140000",
                "20260112T090000",
                "20260119T090000"
            ]
        );
        assert!(
            got.iter()
                .all(|(st, en)| (en.instant() - st.instant()).whole_hours() == 1)
        );
        // DTSTART is the first occurrence and counts, even off the rule.
        let s = timed(P, "20260107T090000", "FREQ=MONTHLY;BYDAY=1MO;COUNT=3");
        let got = occurrences(&s, utc(2026, 1, 1), utc(2026, 12, 1));
        assert_eq!(
            walls(&got, P),
            ["20260107T090000", "20260202T090000", "20260302T090000"]
        );
    }

    #[test]
    fn until_in_utc_ends_a_series_in_another_zone_at_that_instant() {
        // 08:00 in Tokyo is 23:00 UTC the day before: until midnight UTC on the 10th takes the
        // 10th (23:00 UTC on the 9th) and not the 11th.
        const T: &str = "Asia/Tokyo";
        let s = timed(T, "20260105T080000", "FREQ=DAILY;UNTIL=20260110T000000Z");
        let got = occurrences(&s, utc(2026, 1, 1), utc(2026, 2, 1));
        assert_eq!(walls(&got, T).last().unwrap(), "20260110T080000");
        assert_eq!(got.len(), 6);
        // A floating UNTIL is read in the series' zone.
        let s = timed(T, "20260105T080000", "FREQ=DAILY;UNTIL=20260107T080000");
        assert_eq!(occurrences(&s, utc(2026, 1, 1), utc(2026, 2, 1)).len(), 3);
    }

    #[test]
    fn a_rule_that_never_ends_is_stopped_by_its_bounds() {
        let s = timed("UTC", "20260105T090000", "FREQ=SECONDLY");
        let got = occurrences(&s, utc(2026, 1, 1), utc(2056, 1, 1));
        assert_eq!(got.len(), usize::from(MAX_OCCURRENCES));
        // A rule that gives no date after its start.
        let s = timed("UTC", "20260105T090000", "FREQ=YEARLY;BYMONTH=2;BYMONTHDAY=30");
        assert_eq!(occurrences(&s, utc(2026, 1, 1), utc(2056, 1, 1)).len(), 1);
        // A series from long ago, read today, starts with the range.
        let s = timed("UTC", "19000101T090000", "FREQ=MINUTELY;INTERVAL=7");
        let got = occurrences(&s, utc(2026, 1, 5), utc(2026, 1, 6));
        assert!(!got.is_empty());
        assert!(
            got.iter()
                .all(|(st, _)| st.instant() >= utc(2026, 1, 5) - time::Duration::hours(1))
        );
    }

    #[test]
    fn windows_zone_names_are_understood() {
        let windows = Series {
            start: EventTime::At(paris(2026, 3, 2, 9)),
            end: EventTime::At(paris(2026, 3, 2, 10)),
            time_zone: Some("Romance Standard Time"),
            rrule: "FREQ=WEEKLY;COUNT=6",
            rdates: &[],
            exdates: &[],
        };
        let got = occurrences(&windows, utc(2026, 3, 1), utc(2026, 5, 1));
        // 09:00 in Paris: 08:00 UTC in winter, 07:00 UTC from 29 March.
        assert_eq!(
            utc_hours(&got),
            ["02T0800", "09T0800", "16T0800", "23T0800", "30T0700", "06T0700"]
        );
    }

    #[test]
    fn unknown_or_invalid_rules_give_the_first_occurrence_only() {
        for rule in [
            "",
            "FREQ=DAILY;X-UNKNOWN=1",
            "FREQ=DAILY;COUNT=2;COUNT=3",
            "FREQ=WEEKLY;BYMONTHDAY=1",
            "FREQ=DAILY;UNTIL=soon",
            "FREQ=DAILY;BYHOUR=25",
        ] {
            let s = timed("UTC", "20260105T090000", rule);
            assert_eq!(
                occurrences(&s, utc(2026, 1, 1), utc(2026, 3, 1)).len(),
                1,
                "{rule}"
            );
        }
    }
}
