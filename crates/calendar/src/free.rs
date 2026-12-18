//! Free time: the gaps between busy events, within working hours of the person's zone.
//! All-day events and tentative ones do not make a person busy.

use jiff::civil::Time;
use jiff::tz::TimeZone;
use time::OffsetDateTime;

use crate::store::Occurrence;

/// Gaps returned at most.
pub const MAX_SLOTS: usize = 50;

/// What to look for.
#[derive(Debug, Clone)]
pub struct Ask {
    pub from: OffsetDateTime,
    pub to: OffsetDateTime,
    /// The shortest gap worth returning.
    pub length: time::Duration,
    /// Working hours in `zone` (a day from 00:00 to 24:00 when both are `None`).
    pub day_start: Option<Time>,
    pub day_end: Option<Time>,
    pub zone: TimeZone,
    /// Saturdays and Sundays are skipped.
    pub weekdays_only: bool,
}

fn ts(t: OffsetDateTime) -> jiff::Timestamp {
    jiff::Timestamp::from_second(t.unix_timestamp()).unwrap_or_default()
}

fn odt(z: &jiff::ZonedDateTime) -> Option<OffsetDateTime> {
    OffsetDateTime::from_unix_timestamp(z.timestamp().as_second()).ok()
}

/// The windows (working hours of each day) of `[from, to)`.
fn windows(a: &Ask) -> Vec<(OffsetDateTime, OffsetDateTime)> {
    let mut out = Vec::new();
    let first = ts(a.from).to_zoned_datetime(a.zone.clone()).date();
    let last = ts(a.to).to_zoned_datetime(a.zone.clone()).date();
    let mut day = first;
    let start_t = a.day_start.unwrap_or(Time::midnight());
    for _ in 0..400 {
        if day > last {
            break;
        }
        let weekend = matches!(
            day.weekday(),
            jiff::civil::Weekday::Saturday | jiff::civil::Weekday::Sunday
        );
        if !(a.weekdays_only && weekend) {
            let s = day
                .to_datetime(start_t)
                .to_zoned_datetime(a.zone.clone())
                .ok()
                .and_then(|z| odt(&z));
            let e = match a.day_end {
                Some(t) => day.to_datetime(t).to_zoned_datetime(a.zone.clone()).ok(),
                None => day
                    .tomorrow()
                    .ok()
                    .and_then(|d| d.to_zoned_datetime(a.zone.clone()).ok()),
            }
            .and_then(|z| odt(&z));
            if let (Some(s), Some(e)) = (s, e) {
                let (s, e) = (s.max(a.from), e.min(a.to));
                if e > s {
                    out.push((s, e));
                }
            }
        }
        match day.tomorrow() {
            Ok(d) => day = d,
            Err(_) => break,
        }
    }
    out
}

/// Free gaps of at least `ask.length` between the busy occurrences.
pub fn slots(ask: &Ask, events: &[Occurrence]) -> Vec<(OffsetDateTime, OffsetDateTime)> {
    let mut busy: Vec<(OffsetDateTime, OffsetDateTime)> = events
        .iter()
        .filter(|o| !o.all_day && o.status != "tentative" && o.end > o.start)
        .map(|o| (o.start, o.end))
        .collect();
    busy.sort();
    let mut out = Vec::new();
    for (ws, we) in windows(ask) {
        let mut cursor = ws;
        for (bs, be) in busy.iter().filter(|(bs, be)| *be > ws && *bs < we) {
            if *bs > cursor && *bs - cursor >= ask.length {
                out.push((cursor, (*bs).min(we)));
            }
            cursor = cursor.max(*be);
        }
        if we > cursor && we - cursor >= ask.length {
            out.push((cursor, we));
        }
        if out.len() >= MAX_SLOTS {
            out.truncate(MAX_SLOTS);
            break;
        }
    }
    out
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use time::macros::datetime;

    fn occ(s: OffsetDateTime, e: OffsetDateTime, all_day: bool) -> Occurrence {
        Occurrence {
            event_id: uuid::Uuid::nil(),
            calendar_id: uuid::Uuid::nil(),
            title: String::new(),
            description: None,
            location: None,
            all_day,
            start: s,
            end: e,
            start_date: None,
            end_date: None,
            time_zone: None,
            recurring: false,
            status: "confirmed".into(),
            writable: true,
        }
    }

    #[test]
    fn gaps_within_working_hours() {
        let ask = Ask {
            from: datetime!(2026-10-05 00:00 UTC),
            to: datetime!(2026-10-07 00:00 UTC),
            length: time::Duration::minutes(30),
            day_start: Some(Time::constant(9, 0, 0, 0)),
            day_end: Some(Time::constant(17, 0, 0, 0)),
            zone: TimeZone::get("Europe/Paris").unwrap(),
            weekdays_only: true,
        };
        // Paris is UTC+2 in October: the day is 07:00–15:00 UTC.
        let events = vec![
            occ(
                datetime!(2026-10-05 08:00 UTC),
                datetime!(2026-10-05 09:00 UTC),
                false,
            ),
            occ(
                datetime!(2026-10-05 09:10 UTC),
                datetime!(2026-10-05 14:50 UTC),
                false,
            ),
            occ(
                datetime!(2026-10-06 00:00 UTC),
                datetime!(2026-10-07 00:00 UTC),
                true,
            ),
        ];
        let got = slots(&ask, &events);
        assert_eq!(
            got,
            vec![
                (datetime!(2026-10-05 07:00 UTC), datetime!(2026-10-05 08:00 UTC)),
                (datetime!(2026-10-06 07:00 UTC), datetime!(2026-10-06 15:00 UTC)),
            ]
        );
    }
}
