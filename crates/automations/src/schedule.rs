//! Recurrence: 5-field cron and RFC 5545 RRULE, evaluated in an IANA time zone.
//!
//! Occurrences are wall-clock times in the automation's time zone. Across daylight-saving changes:
//! - a time that does not exist (spring forward) runs at the first instant after the gap;
//! - a time that happens twice (fall back) runs once, at the first of the two;
//! - two wall-clock times that map to the same instant run once.
//!
//! Only what is implemented is accepted: unsupported RRULE parts are refused, never ignored.

use jiff::civil::{Date, DateTime, Time, Weekday};
use jiff::tz::TimeZone;
use jiff::{Timestamp, ZonedDateTime};

/// Days searched ahead for the next occurrence (29 February rules need up to 8 years).
const HORIZON_DAYS: i64 = 366 * 9;
const MAX_COUNT: u32 = 10_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScheduleError {
    /// Field code for the API (`schedule`, `timezone`, …).
    pub field: &'static str,
    /// Machine code: `invalid`, `unsupported`, `never`.
    pub code: &'static str,
}

fn invalid() -> ScheduleError {
    ScheduleError {
        field: "schedule",
        code: "invalid",
    }
}

fn unsupported() -> ScheduleError {
    ScheduleError {
        field: "schedule",
        code: "unsupported",
    }
}

// ── Calendar helpers ────────────────────────────────────────────────────────

/// Days since 1970-01-01 (proleptic Gregorian).
fn day_number(d: Date) -> i64 {
    let (y, m, dd) = (i64::from(d.year()), i64::from(d.month()), i64::from(d.day()));
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + dd - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Monday = 0 … Sunday = 6.
fn weekday_index(w: Weekday) -> i64 {
    i64::from(w.to_monday_zero_offset())
}

fn days_in_month(d: Date) -> i8 {
    d.days_in_month()
}

/// The instant of a wall-clock time (compatible disambiguation: gaps move forward, folds take the
/// earlier instant).
fn instant(dt: DateTime, tz: &TimeZone) -> Option<Timestamp> {
    dt.to_zoned_datetime(tz.clone()).ok().map(|z| z.timestamp())
}

fn local(ts: Timestamp, tz: &TimeZone) -> ZonedDateTime {
    ts.to_zoned_datetime(tz.clone())
}

// ── Cron ────────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cron {
    minutes: Vec<i8>,
    hours: Vec<i8>,
    days: Vec<i8>,
    months: Vec<i8>,
    /// 0 = Sunday … 6 = Saturday.
    weekdays: Vec<i8>,
    days_star: bool,
    weekdays_star: bool,
}

fn names(field: &str, table: &[&str], base: i32) -> String {
    let mut out = field.to_ascii_uppercase();
    for (i, n) in table.iter().enumerate() {
        out = out.replace(n, &(base + i as i32).to_string());
    }
    out
}

fn cron_field(field: &str, lo: i32, hi: i32) -> Result<Vec<i8>, ScheduleError> {
    let mut out = Vec::new();
    for part in field.split(',') {
        let (range, step) = match part.split_once('/') {
            Some((r, s)) => (r, s.parse::<i32>().map_err(|_| invalid())?),
            None => (part, 1),
        };
        if step < 1 || step > hi - lo + 1 {
            return Err(invalid());
        }
        let (a, b) = if range == "*" {
            (lo, hi)
        } else if let Some((a, b)) = range.split_once('-') {
            (
                a.parse().map_err(|_| invalid())?,
                b.parse().map_err(|_| invalid())?,
            )
        } else {
            let a: i32 = range.parse().map_err(|_| invalid())?;
            // `5/15` means from 5 to the end, every 15.
            (a, if part.contains('/') { hi } else { a })
        };
        if a < lo || b > hi || a > b {
            return Err(invalid());
        }
        let mut v = a;
        while v <= b {
            out.push(v as i8);
            v += step;
        }
    }
    out.sort_unstable();
    out.dedup();
    Ok(out)
}

impl Cron {
    pub fn parse(expr: &str) -> Result<Self, ScheduleError> {
        let expr = match expr.trim() {
            "@hourly" => "0 * * * *",
            "@daily" | "@midnight" => "0 0 * * *",
            "@weekly" => "0 0 * * 0",
            "@monthly" => "0 0 1 * *",
            "@yearly" | "@annually" => "0 0 1 1 *",
            other => other,
        };
        let f: Vec<&str> = expr.split_whitespace().collect();
        if f.len() != 5 {
            return Err(invalid());
        }
        const MONTHS: [&str; 12] = [
            "JAN", "FEB", "MAR", "APR", "MAY", "JUN", "JUL", "AUG", "SEP", "OCT", "NOV", "DEC",
        ];
        const DAYS: [&str; 7] = ["SUN", "MON", "TUE", "WED", "THU", "FRI", "SAT"];
        let mut weekdays = cron_field(&names(f[4], &DAYS, 0), 0, 7)?;
        for w in &mut weekdays {
            if *w == 7 {
                *w = 0;
            }
        }
        weekdays.sort_unstable();
        weekdays.dedup();
        Ok(Self {
            minutes: cron_field(f[0], 0, 59)?,
            hours: cron_field(f[1], 0, 23)?,
            days: cron_field(f[2], 1, 31)?,
            months: cron_field(&names(f[3], &MONTHS, 1), 1, 12)?,
            weekdays,
            days_star: f[2].starts_with('*'),
            weekdays_star: f[4].starts_with('*'),
        })
    }

    fn day_matches(&self, d: Date) -> bool {
        if !self.months.contains(&d.month()) {
            return false;
        }
        let dom = self.days.contains(&d.day());
        let dow = self.weekdays.contains(&(d.weekday().to_sunday_zero_offset()));
        // Vixie cron: when both day fields are restricted, either may match.
        match (self.days_star, self.weekdays_star) {
            (true, true) => true,
            (false, true) => dom,
            (true, false) => dow,
            (false, false) => dom || dow,
        }
    }

    fn times(&self) -> Vec<Time> {
        let mut out = Vec::with_capacity(self.hours.len() * self.minutes.len());
        for h in &self.hours {
            for m in &self.minutes {
                if let Ok(t) = Time::new(*h, *m, 0, 0) {
                    out.push(t);
                }
            }
        }
        out
    }
}

// ── RRULE ───────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Freq {
    Hourly,
    Daily,
    Weekly,
    Monthly,
    Yearly,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rrule {
    freq: Freq,
    interval: i64,
    count: Option<u32>,
    until: Option<Until>,
    by_month: Vec<i8>,
    by_month_day: Vec<i8>,
    /// (ordinal, weekday Monday = 0); ordinal 0 = every such weekday.
    by_day: Vec<(i8, i64)>,
    by_hour: Vec<i8>,
    by_minute: Vec<i8>,
    start: DateTime,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Until {
    Instant(Timestamp),
    Local(DateTime),
}

fn list<T: std::str::FromStr>(v: &str, ok: impl Fn(&T) -> bool) -> Result<Vec<T>, ScheduleError> {
    v.split(',')
        .map(|p| p.trim().parse::<T>().ok().filter(|x| ok(x)).ok_or_else(invalid))
        .collect()
}

fn weekday_code(s: &str) -> Option<i64> {
    ["MO", "TU", "WE", "TH", "FR", "SA", "SU"]
        .iter()
        .position(|w| *w == s)
        .map(|i| i as i64)
}

impl Rrule {
    /// Parses `FREQ=…;…` (an optional `RRULE:` prefix is accepted). `start` is DTSTART, the
    /// wall-clock time the rule is anchored to.
    pub fn parse(expr: &str, start: DateTime) -> Result<Self, ScheduleError> {
        let body = expr.trim().trim_start_matches("RRULE:");
        let mut r = Rrule {
            freq: Freq::Daily,
            interval: 1,
            count: None,
            until: None,
            by_month: vec![],
            by_month_day: vec![],
            by_day: vec![],
            by_hour: vec![],
            by_minute: vec![],
            start: start
                .with()
                .second(0)
                .subsec_nanosecond(0)
                .build()
                .map_err(|_| invalid())?,
        };
        let mut freq = None;
        for part in body.split(';').filter(|p| !p.is_empty()) {
            let (k, v) = part.split_once('=').ok_or_else(invalid)?;
            let v = v.trim().to_ascii_uppercase();
            match k.trim().to_ascii_uppercase().as_str() {
                "FREQ" => {
                    freq = Some(match v.as_str() {
                        "HOURLY" => Freq::Hourly,
                        "DAILY" => Freq::Daily,
                        "WEEKLY" => Freq::Weekly,
                        "MONTHLY" => Freq::Monthly,
                        "YEARLY" => Freq::Yearly,
                        "SECONDLY" | "MINUTELY" => return Err(unsupported()),
                        _ => return Err(invalid()),
                    })
                }
                "INTERVAL" => {
                    r.interval = v
                        .parse()
                        .ok()
                        .filter(|i| (1..=1000).contains(i))
                        .ok_or_else(invalid)?
                }
                "COUNT" => {
                    r.count = Some(
                        v.parse()
                            .ok()
                            .filter(|c| (1..=MAX_COUNT).contains(c))
                            .ok_or_else(invalid)?,
                    )
                }
                "UNTIL" => r.until = Some(parse_until(&v)?),
                "BYMONTH" => r.by_month = list(&v, |m: &i8| (1..=12).contains(m))?,
                "BYMONTHDAY" => r.by_month_day = list(&v, |d: &i8| *d != 0 && (-31..=31).contains(d))?,
                "BYHOUR" => r.by_hour = list(&v, |h: &i8| (0..24).contains(h))?,
                "BYMINUTE" => r.by_minute = list(&v, |m: &i8| (0..60).contains(m))?,
                "BYDAY" => {
                    for d in v.split(',') {
                        let d = d.trim();
                        if d.len() < 2 {
                            return Err(invalid());
                        }
                        let (ord, code) = d.split_at(d.len() - 2);
                        let w = weekday_code(code).ok_or_else(invalid)?;
                        let n: i8 = if ord.is_empty() {
                            0
                        } else {
                            ord.trim_start_matches('+')
                                .parse()
                                .ok()
                                .filter(|n: &i8| *n != 0 && (-53..=53).contains(n))
                                .ok_or_else(invalid)?
                        };
                        r.by_day.push((n, w));
                    }
                }
                "WKST" if v == "MO" => {}
                "WKST" | "BYSETPOS" | "BYWEEKNO" | "BYYEARDAY" | "BYSECOND" => return Err(unsupported()),
                _ => return Err(invalid()),
            }
        }
        r.freq = freq.ok_or_else(invalid)?;
        if r.count.is_some() && r.until.is_some() {
            return Err(invalid());
        }
        let ordinals = r.by_day.iter().any(|(n, _)| *n != 0);
        if ordinals && !matches!(r.freq, Freq::Monthly | Freq::Yearly) {
            return Err(invalid());
        }
        if !r.by_month_day.is_empty() && r.freq == Freq::Weekly {
            return Err(invalid());
        }
        r.by_hour.sort_unstable();
        r.by_hour.dedup();
        r.by_minute.sort_unstable();
        r.by_minute.dedup();
        Ok(r)
    }

    fn day_matches(&self, d: Date) -> bool {
        let s = self.start.date();
        if d < s {
            return false;
        }
        let in_period = match self.freq {
            Freq::Hourly => true,
            Freq::Daily => (day_number(d) - day_number(s)) % self.interval == 0,
            Freq::Weekly => {
                let week = |x: Date| (day_number(x) - weekday_index(x.weekday())).div_euclid(7);
                (week(d) - week(s)) % self.interval == 0
            }
            Freq::Monthly => {
                let m = |x: Date| i64::from(x.year()) * 12 + i64::from(x.month());
                (m(d) - m(s)) % self.interval == 0
            }
            Freq::Yearly => (i64::from(d.year()) - i64::from(s.year())) % self.interval == 0,
        };
        if !in_period {
            return false;
        }
        if !self.by_month.is_empty() && !self.by_month.contains(&d.month()) {
            return false;
        }
        let last = days_in_month(d);
        if !self.by_month_day.is_empty()
            && !self.by_month_day.iter().any(|n| {
                if *n > 0 {
                    *n == d.day()
                } else {
                    last + 1 + *n == d.day()
                }
            })
        {
            return false;
        }
        if !self.by_day.is_empty() {
            let wd = weekday_index(d.weekday());
            let ok = self.by_day.iter().any(|(n, w)| {
                if *w != wd {
                    return false;
                }
                if *n == 0 {
                    return true;
                }
                // Position of this weekday within the month (or the year, for a yearly rule
                // without BYMONTH).
                let (pos, total) = if self.freq == Freq::Yearly && self.by_month.is_empty() {
                    let doy = i64::from(d.day_of_year());
                    let days = if d.in_leap_year() { 366 } else { 365 };
                    ((doy - 1) / 7 + 1, (days - doy) / 7 + (doy - 1) / 7 + 1)
                } else {
                    let day = i64::from(d.day());
                    ((day - 1) / 7 + 1, (i64::from(last) - day) / 7 + (day - 1) / 7 + 1)
                };
                let n = i64::from(*n);
                if n > 0 { pos == n } else { total + 1 + n == pos }
            });
            if !ok {
                return false;
            }
        }
        // Implicit parts taken from DTSTART (RFC 5545 §3.3.10).
        let no_day_rule = self.by_day.is_empty() && self.by_month_day.is_empty();
        match self.freq {
            Freq::Weekly if self.by_day.is_empty() => d.weekday() == s.weekday(),
            Freq::Monthly if no_day_rule => d.day() == s.day(),
            Freq::Yearly if no_day_rule => {
                (self.by_month.is_empty() && d.month() == s.month() || !self.by_month.is_empty())
                    && d.day() == s.day()
            }
            _ => true,
        }
    }

    fn times(&self, d: Date) -> Vec<Time> {
        let s = self.start;
        let minutes = if self.by_minute.is_empty() {
            vec![s.minute()]
        } else {
            self.by_minute.clone()
        };
        let hours: Vec<i8> = if self.freq == Freq::Hourly {
            let offset = (day_number(d) - day_number(s.date())) * 24 - i64::from(s.hour());
            (0..24)
                .filter(|h| (offset + i64::from(*h)).rem_euclid(self.interval) == 0)
                .filter(|h| self.by_hour.is_empty() || self.by_hour.contains(h))
                .collect()
        } else if self.by_hour.is_empty() {
            vec![s.hour()]
        } else {
            self.by_hour.clone()
        };
        let mut out = Vec::new();
        for h in &hours {
            for m in &minutes {
                if let Ok(t) = Time::new(*h, *m, 0, 0)
                    && (d > s.date() || t >= s.time())
                {
                    out.push(t);
                }
            }
        }
        out
    }
}

fn parse_until(v: &str) -> Result<Until, ScheduleError> {
    let bad = invalid;
    let date = |s: &str| -> Result<Date, ScheduleError> {
        if s.len() != 8 {
            return Err(bad());
        }
        Date::new(
            s[0..4].parse().map_err(|_| bad())?,
            s[4..6].parse().map_err(|_| bad())?,
            s[6..8].parse().map_err(|_| bad())?,
        )
        .map_err(|_| bad())
    };
    match v.split_once('T') {
        None => Ok(Until::Local(
            date(v)?.to_datetime(Time::new(23, 59, 59, 0).map_err(|_| bad())?),
        )),
        Some((d, t)) => {
            let (t, utc) = match t.strip_suffix('Z') {
                Some(t) => (t, true),
                None => (t, false),
            };
            if t.len() != 6 {
                return Err(bad());
            }
            let time = Time::new(
                t[0..2].parse().map_err(|_| bad())?,
                t[2..4].parse().map_err(|_| bad())?,
                t[4..6].parse().map_err(|_| bad())?,
                0,
            )
            .map_err(|_| bad())?;
            let dt = date(d)?.to_datetime(time);
            Ok(if utc {
                Until::Instant(instant(dt, &TimeZone::UTC).ok_or_else(bad)?)
            } else {
                Until::Local(dt)
            })
        }
    }
}

// ── Schedule ────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq, Eq)]
enum Rule {
    Cron(Cron),
    Rrule(Rrule),
}

/// A recurrence in a time zone.
#[derive(Debug, Clone)]
pub struct Schedule {
    rule: Rule,
    tz: TimeZone,
}

/// Validates an IANA zone name.
pub fn zone(name: &str) -> Result<TimeZone, ScheduleError> {
    TimeZone::get(name).map_err(|_| ScheduleError {
        field: "timezone",
        code: "invalid",
    })
}

impl Schedule {
    /// `kind` is `cron` or `rrule`; `start` anchors an RRULE (DTSTART, in `tz`).
    pub fn parse(kind: &str, expr: &str, tz: &str, start: Timestamp) -> Result<Self, ScheduleError> {
        let tz = zone(tz)?;
        if expr.len() > 500 {
            return Err(invalid());
        }
        let rule = match kind {
            "cron" => Rule::Cron(Cron::parse(expr)?),
            "rrule" => Rule::Rrule(Rrule::parse(expr, local(start, &tz).datetime())?),
            _ => {
                return Err(ScheduleError {
                    field: "schedule_kind",
                    code: "invalid",
                });
            }
        };
        Ok(Self { rule, tz })
    }

    pub fn timezone(&self) -> &TimeZone {
        &self.tz
    }

    fn day_times(&self, d: Date) -> Vec<Time> {
        match &self.rule {
            Rule::Cron(c) if c.day_matches(d) => c.times(),
            Rule::Rrule(r) if r.day_matches(d) => r.times(d),
            _ => vec![],
        }
    }

    fn until_ok(&self, ts: Timestamp, dt: DateTime) -> bool {
        match &self.rule {
            Rule::Rrule(Rrule {
                until: Some(Until::Instant(u)),
                ..
            }) => ts <= *u,
            Rule::Rrule(Rrule {
                until: Some(Until::Local(u)),
                ..
            }) => dt <= *u,
            _ => true,
        }
    }

    /// Occurrences strictly after `after`, in order, at most `limit`.
    pub fn after(&self, after: Timestamp, limit: usize) -> Vec<Timestamp> {
        let mut out = Vec::new();
        if limit == 0 {
            return out;
        }
        // With COUNT, occurrences are numbered from DTSTART: walk from there.
        let (count, from) = match &self.rule {
            Rule::Rrule(r) if r.count.is_some() => (r.count, r.start.date()),
            // Start a day early: a wall-clock time on the previous local date may still be ahead
            // of `after` once converted (gaps, folds).
            _ => (
                None,
                local(after, &self.tz)
                    .date()
                    .yesterday()
                    .unwrap_or(local(after, &self.tz).date()),
            ),
        };
        let mut seen = 0u32;
        let mut last: Option<Timestamp> = None;
        let mut day = from;
        for _ in 0..(HORIZON_DAYS + if count.is_some() { 366 * 30 } else { 0 }) {
            for t in self.day_times(day) {
                let dt = day.to_datetime(t);
                let Some(ts) = instant(dt, &self.tz) else { continue };
                if last.is_some_and(|l| ts <= l) {
                    continue; // fold or gap collapsed onto an instant already produced
                }
                if !self.until_ok(ts, dt) {
                    return out;
                }
                last = Some(ts);
                seen += 1;
                if count.is_some_and(|c| seen > c) {
                    return out;
                }
                if ts > after {
                    out.push(ts);
                    if out.len() >= limit {
                        return out;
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

    pub fn next_after(&self, after: Timestamp) -> Option<Timestamp> {
        self.after(after, 1).into_iter().next()
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn ts(s: &str) -> Timestamp {
        s.parse().unwrap()
    }

    fn sched(kind: &str, expr: &str, tz: &str, start: &str) -> Schedule {
        Schedule::parse(kind, expr, tz, ts(start)).unwrap()
    }

    fn strs(v: Vec<Timestamp>) -> Vec<String> {
        v.into_iter().map(|t| t.to_string()).collect()
    }

    #[test]
    fn day_numbers_match_unix_days() {
        assert_eq!(day_number(Date::new(1970, 1, 1).unwrap()), 0);
        assert_eq!(day_number(Date::new(2000, 3, 1).unwrap()), 11_017);
        assert_eq!(day_number(Date::new(1969, 12, 31).unwrap()), -1);
    }

    #[test]
    fn cron_fields() {
        let c = Cron::parse("*/15 9-17 * * MON-FRI").unwrap();
        assert_eq!(c.minutes, vec![0, 15, 30, 45]);
        assert_eq!(c.hours.len(), 9);
        assert_eq!(c.weekdays, vec![1, 2, 3, 4, 5]);
        assert_eq!(Cron::parse("0 0 * * 7").unwrap().weekdays, vec![0]);
        assert_eq!(Cron::parse("5/20 * * * *").unwrap().minutes, vec![5, 25, 45]);
        for bad in [
            "* * * *",
            "60 * * * *",
            "* * 0 * *",
            "*/0 * * * *",
            "a b c d e",
            "5-1 * * * *",
        ] {
            assert!(Cron::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn cron_in_a_time_zone() {
        // Every weekday at 08:30 in Paris (UTC+1 in winter).
        let s = sched("cron", "30 8 * * 1-5", "Europe/Paris", "2027-01-01T00:00:00Z");
        assert_eq!(
            strs(s.after(ts("2027-01-08T12:00:00Z"), 3)),
            vec![
                "2027-01-11T07:30:00Z",
                "2027-01-12T07:30:00Z",
                "2027-01-13T07:30:00Z"
            ]
        );
        // Day-of-month OR day-of-week when both are restricted.
        let s = sched("cron", "0 12 13 * 5", "UTC", "2027-01-01T00:00:00Z");
        assert_eq!(
            strs(s.after(ts("2027-08-01T00:00:00Z"), 3)),
            vec![
                "2027-08-06T12:00:00Z",
                "2027-08-13T12:00:00Z",
                "2027-08-20T12:00:00Z"
            ]
        );
        // 31st only in long months; 30 February never.
        let s = sched("cron", "0 0 31 * *", "UTC", "2027-01-01T00:00:00Z");
        assert_eq!(
            strs(s.after(ts("2027-01-31T00:00:00Z"), 1)),
            vec!["2027-03-31T00:00:00Z"]
        );
        assert!(
            sched("cron", "0 0 30 2 *", "UTC", "2027-01-01T00:00:00Z")
                .next_after(ts("2027-01-01T00:00:00Z"))
                .is_none()
        );
    }

    #[test]
    fn daylight_saving_gaps_and_folds() {
        // 2027-03-28: Paris skips 02:00–03:00. A 02:30 job runs at 03:00 local (01:00 UTC).
        let s = sched("cron", "30 2 * * *", "Europe/Paris", "2027-01-01T00:00:00Z");
        assert_eq!(
            strs(s.after(ts("2027-03-27T12:00:00Z"), 2)),
            vec!["2027-03-28T01:30:00Z", "2027-03-29T00:30:00Z"]
        );
        // 2027-10-31: 02:30 happens twice; it runs once, at the first.
        assert_eq!(
            strs(s.after(ts("2027-10-30T12:00:00Z"), 2)),
            vec!["2027-10-31T00:30:00Z", "2027-11-01T01:30:00Z"]
        );
        // Every 30 minutes through the gap: no duplicate, no time before the previous one.
        let s = sched("cron", "*/30 * * * *", "Europe/Paris", "2027-01-01T00:00:00Z");
        let v = s.after(ts("2027-03-28T00:00:00Z"), 4);
        assert_eq!(
            strs(v),
            vec![
                "2027-03-28T00:30:00Z",
                "2027-03-28T01:00:00Z",
                "2027-03-28T01:30:00Z",
                "2027-03-28T02:00:00Z"
            ]
        );
    }

    #[test]
    fn rrule_weekly_monthly_yearly() {
        // DTSTART Monday 2027-01-04 09:00 Paris.
        let start = "2027-01-04T08:00:00Z";
        let s = sched(
            "rrule",
            "FREQ=WEEKLY;INTERVAL=2;BYDAY=MO,TH",
            "Europe/Paris",
            start,
        );
        assert_eq!(
            strs(s.after(ts("2027-01-01T00:00:00Z"), 4)),
            vec![
                "2027-01-04T08:00:00Z",
                "2027-01-07T08:00:00Z",
                "2027-01-18T08:00:00Z",
                "2027-01-21T08:00:00Z"
            ]
        );
        // Last Friday of the month at 17:00.
        let s = sched(
            "rrule",
            "RRULE:FREQ=MONTHLY;BYDAY=-1FR;BYHOUR=17;BYMINUTE=0",
            "Europe/Paris",
            start,
        );
        assert_eq!(
            strs(s.after(ts("2027-01-04T00:00:00Z"), 3)),
            vec![
                "2027-01-29T16:00:00Z",
                "2027-02-26T16:00:00Z",
                "2027-03-26T16:00:00Z"
            ]
        );
        // Last day of the month.
        let s = sched(
            "rrule",
            "FREQ=MONTHLY;BYMONTHDAY=-1",
            "UTC",
            "2027-01-31T06:00:00Z",
        );
        assert_eq!(
            strs(s.after(ts("2027-01-31T07:00:00Z"), 2)),
            vec!["2027-02-28T06:00:00Z", "2027-03-31T06:00:00Z"]
        );
        // Monthly on the 31st skips short months (RFC 5545).
        let s = sched("rrule", "FREQ=MONTHLY", "UTC", "2027-01-31T06:00:00Z");
        assert_eq!(
            strs(s.after(ts("2027-01-31T07:00:00Z"), 1)),
            vec!["2027-03-31T06:00:00Z"]
        );
        // Yearly on DTSTART's date, with COUNT.
        let s = sched("rrule", "FREQ=YEARLY;COUNT=2", "UTC", "2027-05-10T10:00:00Z");
        assert_eq!(
            strs(s.after(ts("2020-01-01T00:00:00Z"), 5)),
            vec!["2027-05-10T10:00:00Z", "2028-05-10T10:00:00Z"]
        );
        assert!(s.next_after(ts("2028-05-10T10:00:00Z")).is_none());
        // Thanksgiving: fourth Thursday of November.
        let s = sched(
            "rrule",
            "FREQ=YEARLY;BYMONTH=11;BYDAY=4TH",
            "UTC",
            "2027-01-01T12:00:00Z",
        );
        assert_eq!(
            strs(s.after(ts("2027-01-01T13:00:00Z"), 1)),
            vec!["2027-11-25T12:00:00Z"]
        );
    }

    #[test]
    fn rrule_until_hourly_and_daily() {
        let s = sched(
            "rrule",
            "FREQ=DAILY;UNTIL=20270103",
            "UTC",
            "2027-01-01T09:00:00Z",
        );
        assert_eq!(s.after(ts("2026-12-31T00:00:00Z"), 10).len(), 3);
        let s = sched("rrule", "FREQ=HOURLY;INTERVAL=6", "UTC", "2027-01-01T03:15:00Z");
        assert_eq!(
            strs(s.after(ts("2027-01-01T04:00:00Z"), 3)),
            vec![
                "2027-01-01T09:15:00Z",
                "2027-01-01T15:15:00Z",
                "2027-01-01T21:15:00Z"
            ]
        );
        let s = sched(
            "rrule",
            "FREQ=DAILY;BYDAY=SA,SU;BYHOUR=10,18;BYMINUTE=0",
            "UTC",
            "2027-01-01T00:00:00Z",
        );
        assert_eq!(
            strs(s.after(ts("2027-01-01T00:00:00Z"), 3)),
            vec![
                "2027-01-02T10:00:00Z",
                "2027-01-02T18:00:00Z",
                "2027-01-03T10:00:00Z"
            ]
        );
    }

    #[test]
    fn unsupported_and_invalid_rules_are_refused() {
        let at = ts("2027-01-01T00:00:00Z");
        let err = |kind: &str, e: &str| Schedule::parse(kind, e, "UTC", at).unwrap_err().code;
        assert_eq!(err("rrule", "FREQ=MINUTELY"), "unsupported");
        assert_eq!(
            err("rrule", "FREQ=MONTHLY;BYSETPOS=-1;BYDAY=MO,TU"),
            "unsupported"
        );
        assert_eq!(err("rrule", "FREQ=WEEKLY;BYDAY=1MO"), "invalid");
        assert_eq!(err("rrule", "BYDAY=MO"), "invalid");
        assert_eq!(err("rrule", "FREQ=DAILY;COUNT=2;UNTIL=20280101"), "invalid");
        assert_eq!(err("cron", "* * *"), "invalid");
        assert_eq!(
            Schedule::parse("cron", "@daily", "Mars/Olympus", at)
                .unwrap_err()
                .field,
            "timezone"
        );
    }
}
