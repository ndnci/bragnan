//! Recurrence rules (RFC 5545 §3.3.10): an `RRULE` value read and expanded on wall-clock time.
//!
//! The expansion knows no time zone: it works on civil date-times, and the caller places each one
//! in the series' zone ([`crate::recur`]), so that a rule keeps its wall clock across daylight
//! saving changes. Inside, a day is counted from 1970-01-01 and a time in seconds from its
//! midnight, which keeps the period arithmetic (every third hour, every eighteenth month) exact;
//! jiff checks the dates at the edges.
//!
//! Every part of the rule is understood: `FREQ` from `SECONDLY` to `YEARLY`, `INTERVAL`, `COUNT`,
//! `UNTIL`, `BYSECOND`, `BYMINUTE`, `BYHOUR`, `BYDAY` (with ordinals), `BYMONTHDAY`,
//! `BYYEARDAY`, `BYWEEKNO`, `BYMONTH`, `BYSETPOS` and `WKST`, with the expand and limit table of
//! §3.3.10. `DTSTART` is always the first occurrence and counts in `COUNT` (§3.3.10, §3.8.5.3).
//! An invalid date (30 February) is skipped, never moved. The rule comes from outside: it is
//! bounded in size, and its expansion in periods looked at, so a rule that never gives a date
//! stops.

use std::collections::HashSet;
use std::str::FromStr;

use jiff::civil::{Date, DateTime};

/// Periods (years, months, weeks, days, hours, minutes or seconds) looked at in one expansion at
/// most, whether they give occurrences or not.
pub const MAX_PERIODS: u32 = 100_000;

/// Length of a rule read at most, in bytes.
const MAX_RULE_LEN: usize = 2_000;

const DAY: i64 = 86_400;

/// How often a rule repeats (`FREQ`), from the shortest period to the longest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Freq {
    Secondly,
    Minutely,
    Hourly,
    Daily,
    Weekly,
    Monthly,
    Yearly,
}

/// The end of a rule (`UNTIL`), as written: a date, a floating date-time or a UTC date-time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Until {
    Date(Date),
    Local(DateTime),
    Utc(DateTime),
}

/// A day of the week in `BYDAY`, with its ordinal (`2MO`, `-1FR`; 0 for every such day).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct WeekdayNum {
    pub nth: i8,
    /// 0 for Monday … 6 for Sunday.
    pub weekday: u8,
}

/// A recurrence rule, read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rule {
    pub freq: Freq,
    pub interval: u32,
    pub count: Option<u32>,
    pub until: Option<Until>,
    pub by_second: Vec<u8>,
    pub by_minute: Vec<u8>,
    pub by_hour: Vec<u8>,
    pub by_day: Vec<WeekdayNum>,
    pub by_month_day: Vec<i8>,
    pub by_year_day: Vec<i16>,
    pub by_week_no: Vec<i8>,
    pub by_month: Vec<u8>,
    pub by_set_pos: Vec<i16>,
    /// The first day of the week (0 for Monday, the default).
    pub wkst: u8,
}

/// Why a rule was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvalidRule(pub &'static str);

impl std::fmt::Display for InvalidRule {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "invalid recurrence rule: {}", self.0)
    }
}

impl std::error::Error for InvalidRule {}

fn weekday_code(v: &str) -> Option<u8> {
    Some(match v.to_ascii_uppercase().as_str() {
        "MO" => 0,
        "TU" => 1,
        "WE" => 2,
        "TH" => 3,
        "FR" => 4,
        "SA" => 5,
        "SU" => 6,
        _ => return None,
    })
}

/// A comma-separated list of integers, each within `range` and not 0 when `signed`; sorted, once
/// each.
fn int_list<T>(v: &str, min: i32, max: i32, signed: bool, what: &'static str) -> Result<Vec<T>, InvalidRule>
where
    T: TryFrom<i32> + Ord,
{
    let mut out = Vec::new();
    for item in v.split(',') {
        let n: i32 = item.trim().parse().map_err(|_| InvalidRule(what))?;
        let in_range = if signed {
            n != 0 && (min..=max).contains(&n.abs())
        } else {
            (min..=max).contains(&n)
        };
        if !in_range {
            return Err(InvalidRule(what));
        }
        out.push(T::try_from(n).map_err(|_| InvalidRule(what))?);
    }
    out.sort_unstable();
    out.dedup();
    Ok(out)
}

fn by_day(v: &str) -> Result<Vec<WeekdayNum>, InvalidRule> {
    let mut out = Vec::new();
    for item in v.split(',') {
        let item = item.trim();
        let split = item.len().checked_sub(2).ok_or(InvalidRule("BYDAY"))?;
        let (nth, day) = (item.get(..split), item.get(split..));
        let weekday = day.and_then(weekday_code).ok_or(InvalidRule("BYDAY"))?;
        let nth = match nth {
            Some("") => 0,
            Some(n) => {
                let n: i8 = n.parse().map_err(|_| InvalidRule("BYDAY"))?;
                if n == 0 || n.unsigned_abs() > 53 {
                    return Err(InvalidRule("BYDAY"));
                }
                n
            }
            None => return Err(InvalidRule("BYDAY")),
        };
        out.push(WeekdayNum { nth, weekday });
    }
    out.sort_unstable();
    out.dedup();
    Ok(out)
}

fn until(v: &str) -> Result<Until, InvalidRule> {
    let v = v.trim();
    if v.len() == 8 {
        return crate::ical::civil_date(v)
            .map(Until::Date)
            .ok_or(InvalidRule("UNTIL"));
    }
    let dt = crate::ical::civil_datetime(v).ok_or(InvalidRule("UNTIL"))?;
    Ok(if v.ends_with(['Z', 'z']) {
        Until::Utc(dt)
    } else {
        Until::Local(dt)
    })
}

impl FromStr for Rule {
    type Err = InvalidRule;

    /// Reads a RECUR value (with or without its `RRULE:` name). Parts may come in any order and
    /// any case; a part given twice, an unknown part, a value out of its range and the
    /// combinations §3.3.10 forbids (`BYMONTHDAY` in a weekly rule, `BYYEARDAY` in a daily,
    /// weekly or monthly one, `BYWEEKNO` outside a yearly one) are refused.
    fn from_str(s: &str) -> Result<Rule, InvalidRule> {
        let s = s.trim();
        if s.len() > MAX_RULE_LEN {
            return Err(InvalidRule("too long"));
        }
        let s = match s.get(..6) {
            Some(p) if p.eq_ignore_ascii_case("RRULE:") => &s[6..],
            _ => s,
        };
        let mut seen = HashSet::new();
        let mut freq = None;
        let mut rule = Rule {
            freq: Freq::Daily,
            interval: 1,
            count: None,
            until: None,
            by_second: Vec::new(),
            by_minute: Vec::new(),
            by_hour: Vec::new(),
            by_day: Vec::new(),
            by_month_day: Vec::new(),
            by_year_day: Vec::new(),
            by_week_no: Vec::new(),
            by_month: Vec::new(),
            by_set_pos: Vec::new(),
            wkst: 0,
        };
        for part in s.split(';').map(str::trim).filter(|p| !p.is_empty()) {
            let (name, value) = part
                .split_once('=')
                .ok_or(InvalidRule("a part without a value"))?;
            let name = name.trim().to_ascii_uppercase();
            let value = value.trim();
            if value.is_empty() {
                return Err(InvalidRule("a part without a value"));
            }
            if !seen.insert(name.clone()) {
                return Err(InvalidRule("a part given twice"));
            }
            match name.as_str() {
                "FREQ" => {
                    freq = Some(match value.to_ascii_uppercase().as_str() {
                        "SECONDLY" => Freq::Secondly,
                        "MINUTELY" => Freq::Minutely,
                        "HOURLY" => Freq::Hourly,
                        "DAILY" => Freq::Daily,
                        "WEEKLY" => Freq::Weekly,
                        "MONTHLY" => Freq::Monthly,
                        "YEARLY" => Freq::Yearly,
                        _ => return Err(InvalidRule("FREQ")),
                    });
                }
                "UNTIL" => rule.until = Some(until(value)?),
                "COUNT" => {
                    let n: u32 = value.parse().map_err(|_| InvalidRule("COUNT"))?;
                    if n == 0 {
                        return Err(InvalidRule("COUNT"));
                    }
                    rule.count = Some(n);
                }
                "INTERVAL" => {
                    let n: u32 = value.parse().map_err(|_| InvalidRule("INTERVAL"))?;
                    if n == 0 {
                        return Err(InvalidRule("INTERVAL"));
                    }
                    rule.interval = n;
                }
                "BYSECOND" => rule.by_second = int_list(value, 0, 60, false, "BYSECOND")?,
                "BYMINUTE" => rule.by_minute = int_list(value, 0, 59, false, "BYMINUTE")?,
                "BYHOUR" => rule.by_hour = int_list(value, 0, 23, false, "BYHOUR")?,
                "BYDAY" => rule.by_day = by_day(value)?,
                "BYMONTHDAY" => rule.by_month_day = int_list(value, 1, 31, true, "BYMONTHDAY")?,
                "BYYEARDAY" => rule.by_year_day = int_list(value, 1, 366, true, "BYYEARDAY")?,
                "BYWEEKNO" => rule.by_week_no = int_list(value, 1, 53, true, "BYWEEKNO")?,
                "BYMONTH" => rule.by_month = int_list(value, 1, 12, false, "BYMONTH")?,
                "BYSETPOS" => rule.by_set_pos = int_list(value, 1, 366, true, "BYSETPOS")?,
                "WKST" => rule.wkst = weekday_code(value).ok_or(InvalidRule("WKST"))?,
                _ => return Err(InvalidRule("an unknown part")),
            }
        }
        rule.freq = freq.ok_or(InvalidRule("no FREQ"))?;
        if !rule.by_month_day.is_empty() && rule.freq == Freq::Weekly {
            return Err(InvalidRule("BYMONTHDAY in a weekly rule"));
        }
        if !rule.by_year_day.is_empty() && matches!(rule.freq, Freq::Daily | Freq::Weekly | Freq::Monthly) {
            return Err(InvalidRule("BYYEARDAY in a daily, weekly or monthly rule"));
        }
        if !rule.by_week_no.is_empty() && rule.freq != Freq::Yearly {
            return Err(InvalidRule("BYWEEKNO outside a yearly rule"));
        }
        Ok(rule)
    }
}

// Civil calendar arithmetic (proleptic Gregorian), after Howard Hinnant's `days_from_civil` and
// `civil_from_days` (https://howardhinnant.github.io/date_algorithms.html).

/// Days from 1970-01-01 to a date.
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// The date (year, month, day) that many days from 1970-01-01.
fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

fn is_leap(y: i64) -> bool {
    y % 4 == 0 && (y % 100 != 0 || y % 400 == 0)
}

fn days_in_month(y: i64, m: i64) -> i64 {
    match m {
        2 if is_leap(y) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

fn days_in_year(y: i64) -> i64 {
    if is_leap(y) { 366 } else { 365 }
}

/// The day of the week, 0 for Monday (1970-01-01 was a Thursday).
fn weekday(day: i64) -> u8 {
    (day + 3).rem_euclid(7) as u8
}

/// The first day of week 1 of a year: the week (starting on `wkst`) with at least four days in
/// the year (§3.3.10, ISO 8601).
fn week_one(y: i64, wkst: u8) -> i64 {
    let jan1 = days_from_civil(y, 1, 1);
    let before = (i64::from(weekday(jan1)) - i64::from(wkst)).rem_euclid(7);
    if before <= 3 {
        jan1 - before
    } else {
        jan1 + 7 - before
    }
}

/// The week number of a day of year `y` and the number of weeks of the year it falls in (the
/// last days of December can be in week 1 of the next year, the first of January in the last
/// week of the previous one).
fn week_of(day: i64, y: i64, wkst: u8) -> (i64, i64) {
    let this = week_one(y, wkst);
    let next = week_one(y + 1, wkst);
    if day < this {
        let prev = week_one(y - 1, wkst);
        ((day - prev) / 7 + 1, (this - prev) / 7)
    } else if day >= next {
        (1, (week_one(y + 2, wkst) - next) / 7)
    } else {
        ((day - this) / 7 + 1, (next - this) / 7)
    }
}

/// `n` (1-based, or negative from the end) names `value` among `len` values.
fn names(n: i64, value: i64, len: i64) -> bool {
    if n > 0 { value == n } else { value == len + 1 + n }
}

/// Seconds from 1970-01-01T00:00:00 to a wall-clock time.
fn to_civil(dt: DateTime) -> i64 {
    days_from_civil(dt.year().into(), dt.month().into(), dt.day().into()) * DAY
        + i64::from(dt.hour()) * 3_600
        + i64::from(dt.minute()) * 60
        + i64::from(dt.second())
}

fn from_civil(c: i64) -> Option<DateTime> {
    let (y, m, d) = civil_from_days(c.div_euclid(DAY));
    let s = c.rem_euclid(DAY);
    DateTime::new(
        i16::try_from(y).ok()?,
        i8::try_from(m).ok()?,
        i8::try_from(d).ok()?,
        i8::try_from(s / 3_600).ok()?,
        i8::try_from(s / 60 % 60).ok()?,
        i8::try_from(s % 60).ok()?,
        0,
    )
    .ok()
}

/// The last year a date can have (jiff's range).
const LAST_YEAR: i64 = 9_999;

struct Expansion<'a> {
    r: &'a Rule,
    start: i64,
    start_day: i64,
    start_date: (i64, i64, i64),
    /// The hours, minutes and seconds a day- or longer period expands to (the rule's, else the
    /// start's).
    hours: Vec<i64>,
    minutes: Vec<i64>,
    seconds: Vec<i64>,
    /// No `BYWEEKNO`, `BYYEARDAY`, `BYMONTHDAY` or `BYDAY`: the day comes from the start.
    day_from_start: bool,
    /// `BYDAY` ordinals count (monthly rules, yearly ones without `BYWEEKNO`).
    ordinals: bool,
}

impl Expansion<'_> {
    /// The day passes the rule's day parts, for the period kind of the rule.
    fn day_matches(&self, day: i64, y: i64, m: i64, d: i64) -> bool {
        let r = self.r;
        if !r.by_month.is_empty() && !r.by_month.iter().any(|&b| i64::from(b) == m) {
            return false;
        }
        if !r.by_week_no.is_empty() {
            let (week, weeks) = week_of(day, y, r.wkst);
            if !r.by_week_no.iter().any(|&n| names(n.into(), week, weeks)) {
                return false;
            }
        }
        let doy = day - days_from_civil(y, 1, 1) + 1;
        if !r.by_year_day.is_empty()
            && !r
                .by_year_day
                .iter()
                .any(|&n| names(n.into(), doy, days_in_year(y)))
        {
            return false;
        }
        let dim = days_in_month(y, m);
        if !r.by_month_day.is_empty() && !r.by_month_day.iter().any(|&n| names(n.into(), d, dim)) {
            return false;
        }
        let wd = weekday(day);
        if !r.by_day.is_empty() {
            // An ordinal counts in the month for monthly rules and yearly ones with BYMONTH, in
            // the year otherwise.
            let in_month = r.freq == Freq::Monthly || !r.by_month.is_empty();
            let ok = r.by_day.iter().any(|w| {
                w.weekday == wd
                    && (w.nth == 0
                        || !self.ordinals
                        || if in_month {
                            let nth = if w.nth > 0 {
                                (d - 1) / 7 + 1
                            } else {
                                -((dim - d) / 7 + 1)
                            };
                            nth == i64::from(w.nth)
                        } else {
                            let len = days_in_year(y);
                            let nth = if w.nth > 0 {
                                (doy - 1) / 7 + 1
                            } else {
                                -((len - doy) / 7 + 1)
                            };
                            nth == i64::from(w.nth)
                        })
            });
            if !ok {
                return false;
            }
        }
        if self.day_from_start {
            let (_, sm, sd) = self.start_date;
            return match r.freq {
                Freq::Yearly => (!r.by_month.is_empty() || m == sm) && d == sd,
                Freq::Monthly => d == sd,
                Freq::Weekly => wd == weekday(self.start_day),
                _ => true,
            };
        }
        true
    }

    fn day_matches_at(&self, day: i64) -> bool {
        let (y, m, d) = civil_from_days(day);
        self.day_matches(day, y, m, d)
    }

    /// Every time of a period of a day or longer, in order: its days that match, at each time.
    fn day_period(&self, days: impl Iterator<Item = (i64, i64, i64, i64)>, set: &mut Vec<i64>) {
        for (day, y, m, d) in days {
            if !self.day_matches(day, y, m, d) {
                continue;
            }
            for &h in &self.hours {
                for &mi in &self.minutes {
                    for &s in &self.seconds {
                        // Second 60 (a leap second) is not a wall-clock time: skipped.
                        if s < 60 {
                            set.push(day * DAY + h * 3_600 + mi * 60 + s);
                        }
                    }
                }
            }
        }
    }
}

fn days_of_month(y: i64, m: i64) -> impl Iterator<Item = (i64, i64, i64, i64)> {
    let first = days_from_civil(y, m, 1);
    (1..=days_in_month(y, m)).map(move |d| (first + d - 1, y, m, d))
}

/// `BYSETPOS`: the occurrences at these places of a period's set (sorted, once each).
fn set_pos(set: &[i64], pos: &[i16]) -> Vec<i64> {
    let len = set.len() as i64;
    let mut out: Vec<i64> = pos
        .iter()
        .filter_map(|&p| {
            let i = if p > 0 {
                i64::from(p) - 1
            } else {
                len + i64::from(p)
            };
            usize::try_from(i).ok().and_then(|i| set.get(i)).copied()
        })
        .collect();
    out.sort_unstable();
    out.dedup();
    out
}

/// The occurrences of a rule from `start` (the series' `DTSTART`, always the first one), in wall
/// clock, between `after` and `before` (both included), in order, `max` at most. `until` is the
/// rule's end in the same wall clock. A date series (`date_only`) has its occurrences at midnight
/// and ignores `BYHOUR`, `BYMINUTE` and `BYSECOND` (§3.3.10).
pub fn expand(
    rule: &Rule,
    start: DateTime,
    date_only: bool,
    until: Option<DateTime>,
    after: DateTime,
    before: DateTime,
    max: usize,
) -> Vec<DateTime> {
    let r = rule;
    let start_c = to_civil(start);
    let (after_c, before_c) = (to_civil(after), to_civil(before));
    let until_c = until.map(to_civil);
    let mut out = Vec::new();
    let mut left = r.count;
    let take = |t: i64, out: &mut Vec<DateTime>| {
        if t >= after_c
            && t <= before_c
            && let Some(dt) = from_civil(t)
        {
            out.push(dt);
        }
    };

    // DTSTART is the first occurrence and counts (§3.3.10).
    take(start_c, &mut out);
    if let Some(n) = left.as_mut() {
        *n -= 1;
    }
    if left == Some(0) || out.len() >= max || until_c.is_some_and(|u| u <= start_c) {
        return out;
    }

    let start_day = start_c.div_euclid(DAY);
    let tod = start_c.rem_euclid(DAY);
    let (sh, smi, ss) = (tod / 3_600, tod / 60 % 60, tod % 60);
    let list = |by: &[u8], default: i64| -> Vec<i64> {
        if date_only {
            vec![0]
        } else if by.is_empty() {
            vec![default]
        } else {
            by.iter().map(|&v| i64::from(v)).collect()
        }
    };
    let x = Expansion {
        r,
        start: start_c,
        start_day,
        start_date: civil_from_days(start_day),
        hours: list(&r.by_hour, sh),
        minutes: list(&r.by_minute, smi),
        seconds: list(&r.by_second, ss),
        day_from_start: r.by_week_no.is_empty()
            && r.by_year_day.is_empty()
            && r.by_month_day.is_empty()
            && r.by_day.is_empty(),
        ordinals: r.freq == Freq::Monthly || (r.freq == Freq::Yearly && r.by_week_no.is_empty()),
    };
    let (sy, sm, _) = x.start_date;
    let interval = i64::from(r.interval);
    let week_base = start_day - (i64::from(weekday(start_day)) - i64::from(r.wkst)).rem_euclid(7);
    // A sub-daily period: its length and the start of the first one.
    let (unit, sub_base) = match r.freq {
        Freq::Hourly => (3_600, start_c - start_c.rem_euclid(3_600)),
        Freq::Minutely => (60, start_c - start_c.rem_euclid(60)),
        _ => (1, start_c),
    };
    let step = unit * interval;

    // Without COUNT, the periods before the range cannot matter: start with the one holding it.
    let mut k: i64 = 0;
    if left.is_none() && after_c > start_c {
        let after_day = after_c.div_euclid(DAY);
        let (ay, am, _) = civil_from_days(after_day);
        k = match r.freq {
            Freq::Yearly => (ay - sy).div_euclid(interval),
            Freq::Monthly => (ay * 12 + am - (sy * 12 + sm)).div_euclid(interval),
            Freq::Weekly => (after_day - week_base).div_euclid(7 * interval),
            Freq::Daily => (after_day - start_day).div_euclid(interval),
            _ => (after_c - sub_base).div_euclid(step),
        }
        .max(0);
    }

    let mut set = Vec::new();
    for _ in 0..MAX_PERIODS {
        set.clear();
        // The period's first second, and its occurrences.
        let period_start = match r.freq {
            Freq::Yearly => {
                let y = sy + k * interval;
                if y > LAST_YEAR {
                    break;
                }
                let months: Vec<i64> = if !r.by_month.is_empty() {
                    r.by_month.iter().map(|&m| i64::from(m)).collect()
                } else if x.day_from_start {
                    vec![sm]
                } else {
                    (1..=12).collect()
                };
                x.day_period(months.into_iter().flat_map(|m| days_of_month(y, m)), &mut set);
                days_from_civil(y, 1, 1) * DAY
            }
            Freq::Monthly => {
                let index = sy * 12 + sm - 1 + k * interval;
                let (y, m) = (index.div_euclid(12), index.rem_euclid(12) + 1);
                if y > LAST_YEAR {
                    break;
                }
                x.day_period(days_of_month(y, m), &mut set);
                days_from_civil(y, m, 1) * DAY
            }
            Freq::Weekly | Freq::Daily => {
                let (first, len) = if r.freq == Freq::Weekly {
                    (week_base + 7 * k * interval, 7)
                } else {
                    (start_day + k * interval, 1)
                };
                if civil_from_days(first).0 > LAST_YEAR {
                    break;
                }
                x.day_period(
                    (first..first + len).map(|day| {
                        let (y, m, d) = civil_from_days(day);
                        (day, y, m, d)
                    }),
                    &mut set,
                );
                first * DAY
            }
            Freq::Hourly | Freq::Minutely | Freq::Secondly => {
                let p = sub_base + k * step;
                let day = p.div_euclid(DAY);
                if p > before_c || until_c.is_some_and(|u| p > u) || civil_from_days(day).0 > LAST_YEAR {
                    break;
                }
                // A part that fails skips to the next day, hour or minute that could pass.
                let skip_to = |target: i64| (target - sub_base + step - 1).div_euclid(step);
                let (h, mi, s) = (
                    p.rem_euclid(DAY) / 3_600,
                    p.rem_euclid(3_600) / 60,
                    p.rem_euclid(60),
                );
                if !x.day_matches_at(day) {
                    k = skip_to((day + 1) * DAY).max(k + 1);
                    continue;
                }
                if !r.by_hour.is_empty() && !r.by_hour.iter().any(|&b| i64::from(b) == h) {
                    k = skip_to(p - p.rem_euclid(3_600) + 3_600).max(k + 1);
                    continue;
                }
                if r.freq < Freq::Hourly
                    && !r.by_minute.is_empty()
                    && !r.by_minute.iter().any(|&b| i64::from(b) == mi)
                {
                    k = skip_to(p - p.rem_euclid(60) + 60).max(k + 1);
                    continue;
                }
                match r.freq {
                    Freq::Hourly => {
                        for &m in &x.minutes {
                            for &sec in &x.seconds {
                                if sec < 60 {
                                    set.push(p + m * 60 + sec);
                                }
                            }
                        }
                    }
                    Freq::Minutely => {
                        for &sec in &x.seconds {
                            if sec < 60 {
                                set.push(p + sec);
                            }
                        }
                    }
                    _ => {
                        if r.by_second.is_empty() || r.by_second.iter().any(|&b| i64::from(b) == s) {
                            set.push(p);
                        }
                    }
                }
                p
            }
        };
        if period_start > before_c || until_c.is_some_and(|u| period_start > u) {
            break;
        }
        let chosen = if r.by_set_pos.is_empty() {
            std::mem::take(&mut set)
        } else {
            set_pos(&set, &r.by_set_pos)
        };
        for t in chosen {
            // Before the start nothing counts; the start itself is already in.
            if t <= x.start {
                continue;
            }
            if until_c.is_some_and(|u| t > u) || t > before_c {
                return out;
            }
            take(t, &mut out);
            if out.len() >= max {
                return out;
            }
            if let Some(n) = left.as_mut() {
                *n -= 1;
                if *n == 0 {
                    return out;
                }
            }
        }
        k += 1;
    }
    out
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn dt(v: &str) -> DateTime {
        crate::ical::civil_datetime(v).unwrap()
    }

    fn run(rule: &str, start: &str, after: &str, before: &str) -> Vec<String> {
        let rule: Rule = rule.parse().unwrap();
        let until = rule.until.map(|u| match u {
            Until::Date(d) => d.at(23, 59, 59, 0),
            Until::Local(t) | Until::Utc(t) => t,
        });
        expand(&rule, dt(start), false, until, dt(after), dt(before), 1_000)
            .iter()
            .map(|t| t.strftime("%Y%m%dT%H%M%S").to_string())
            .collect()
    }

    #[test]
    fn the_civil_calendar_agrees_with_jiff() {
        let mut d = Date::constant(1599, 12, 25);
        for n in (days_from_civil(1599, 12, 25)..).take(200_000) {
            let (y, m, dd) = civil_from_days(n);
            assert_eq!((y, m, dd), (d.year().into(), d.month().into(), d.day().into()));
            assert_eq!(days_from_civil(y, m, dd), n);
            assert_eq!(weekday(n), d.weekday().to_monday_zero_offset() as u8);
            assert_eq!(days_in_month(y, m), i64::from(d.days_in_month()));
            assert_eq!(days_in_year(y), i64::from(d.days_in_year()));
            d = d.tomorrow().unwrap();
        }
        // ISO 8601 week numbers are the WKST=MO ones.
        let mut d = Date::constant(1990, 1, 1);
        for _ in 0..20_000 {
            let n = days_from_civil(d.year().into(), d.month().into(), d.day().into());
            let iso = d.iso_week_date();
            assert_eq!(week_of(n, d.year().into(), 0).0, i64::from(iso.week()));
            d = d.tomorrow().unwrap();
        }
    }

    #[test]
    fn every_part_is_read_and_bad_rules_are_refused() {
        let r: Rule = "RRULE:freq=yearly;INTERVAL=2;COUNT=3;BYSECOND=0,60;BYMINUTE=30;BYHOUR=9,9;\
                       BYDAY=+2MO,-1FR,SU;BYMONTHDAY=-1;BYYEARDAY=-366,1;BYWEEKNO=-53,1;BYMONTH=1,12;\
                       BYSETPOS=-1;WKST=SU"
            .parse()
            .unwrap();
        assert_eq!(r.freq, Freq::Yearly);
        assert_eq!((r.interval, r.count), (2, Some(3)));
        assert_eq!(r.by_second, vec![0, 60]);
        assert_eq!(r.by_hour, vec![9]);
        assert_eq!(
            r.by_day,
            vec![
                WeekdayNum { nth: -1, weekday: 4 },
                WeekdayNum { nth: 0, weekday: 6 },
                WeekdayNum { nth: 2, weekday: 0 }
            ]
        );
        assert_eq!(r.by_year_day, vec![-366, 1]);
        assert_eq!(r.by_week_no, vec![-53, 1]);
        assert_eq!(r.wkst, 6);
        assert_eq!(
            "FREQ=DAILY;UNTIL=20261231".parse::<Rule>().unwrap().until,
            Some(Until::Date(Date::constant(2026, 12, 31)))
        );
        assert_eq!(
            "FREQ=DAILY;UNTIL=20261231T120000Z".parse::<Rule>().unwrap().until,
            Some(Until::Utc(dt("20261231T120000")))
        );
        assert_eq!(
            "FREQ=DAILY;UNTIL=20261231T120000".parse::<Rule>().unwrap().until,
            Some(Until::Local(dt("20261231T120000")))
        );
        for bad in [
            "",
            "COUNT=3",
            "FREQ=SOMETIMES",
            "FREQ=DAILY;FREQ=WEEKLY",
            "FREQ=DAILY;X-NAME=1",
            "FREQ=DAILY;COUNT",
            "FREQ=DAILY;COUNT=",
            "FREQ=DAILY;COUNT=0",
            "FREQ=DAILY;COUNT=-1",
            "FREQ=DAILY;INTERVAL=0",
            "FREQ=DAILY;UNTIL=tomorrow",
            "FREQ=DAILY;UNTIL=20260230",
            "FREQ=DAILY;BYSECOND=61",
            "FREQ=DAILY;BYMINUTE=60",
            "FREQ=DAILY;BYHOUR=24",
            "FREQ=MONTHLY;BYDAY=0MO",
            "FREQ=MONTHLY;BYDAY=54MO",
            "FREQ=MONTHLY;BYDAY=XX",
            "FREQ=MONTHLY;BYDAY=M",
            "FREQ=MONTHLY;BYDAY=MO,",
            "FREQ=MONTHLY;BYMONTHDAY=0",
            "FREQ=MONTHLY;BYMONTHDAY=32",
            "FREQ=YEARLY;BYYEARDAY=367",
            "FREQ=YEARLY;BYWEEKNO=54",
            "FREQ=YEARLY;BYMONTH=13",
            "FREQ=YEARLY;BYSETPOS=0",
            "FREQ=YEARLY;WKST=XX",
            "FREQ=WEEKLY;BYMONTHDAY=1",
            "FREQ=MONTHLY;BYYEARDAY=1",
            "FREQ=DAILY;BYYEARDAY=1",
            "FREQ=MONTHLY;BYWEEKNO=1",
        ] {
            assert!(bad.parse::<Rule>().is_err(), "{bad}");
        }
        assert!(
            format!("FREQ=DAILY;BYHOUR={}", "1,".repeat(1_000))
                .parse::<Rule>()
                .is_err()
        );
    }

    #[test]
    fn year_days_week_numbers_and_ordinals_count_from_either_end() {
        // The last day of each year, a leap year included.
        assert_eq!(
            run(
                "FREQ=YEARLY;BYYEARDAY=-1;COUNT=3",
                "20231231T080000",
                "20230101T000000",
                "20300101T000000"
            ),
            ["20231231T080000", "20241231T080000", "20251231T080000"]
        );
        // The 60th day: 1 March, 29 February in a leap year.
        assert_eq!(
            run(
                "FREQ=YEARLY;BYYEARDAY=60;COUNT=2",
                "20230301T080000",
                "20230101T000000",
                "20300101T000000"
            ),
            ["20230301T080000", "20240229T080000"]
        );
        // The Monday of the last ISO week: 2026 has 53 weeks, 2027 52.
        assert_eq!(
            run(
                "FREQ=YEARLY;BYWEEKNO=-1;BYDAY=MO;COUNT=3",
                "20251222T080000",
                "20250101T000000",
                "20300101T000000"
            ),
            ["20251222T080000", "20261228T080000", "20271227T080000"]
        );
        // Week 53 exists only in some years (2026, 2032).
        assert_eq!(
            run(
                "FREQ=YEARLY;BYWEEKNO=53;BYDAY=TH;COUNT=2",
                "20261231T080000",
                "20260101T000000",
                "20400101T000000"
            ),
            ["20261231T080000", "20321230T080000"]
        );
        // The Monday of week 1 can be in December.
        assert_eq!(
            run(
                "FREQ=YEARLY;BYWEEKNO=1;BYDAY=MO;COUNT=3",
                "20240101T080000",
                "20230101T000000",
                "20300101T000000"
            ),
            ["20240101T080000", "20241230T080000", "20251229T080000"]
        );
        // The last Friday of the year, of the month.
        assert_eq!(
            run(
                "FREQ=YEARLY;BYDAY=-1FR;COUNT=2",
                "20261225T080000",
                "20260101T000000",
                "20300101T000000"
            ),
            ["20261225T080000", "20271231T080000"]
        );
        assert_eq!(
            run(
                "FREQ=MONTHLY;BYDAY=-1FR;COUNT=3",
                "20260130T080000",
                "20260101T000000",
                "20300101T000000"
            ),
            ["20260130T080000", "20260227T080000", "20260327T080000"]
        );
        // With BYMONTH, a yearly ordinal counts in the month: the fourth Thursday of November.
        assert_eq!(
            run(
                "FREQ=YEARLY;BYMONTH=11;BYDAY=4TH;COUNT=3",
                "20261126T120000",
                "20260101T000000",
                "20300101T000000"
            ),
            ["20261126T120000", "20271125T120000", "20281123T120000"]
        );
        // A fifth Monday exists in some months only.
        assert_eq!(
            run(
                "FREQ=MONTHLY;BYDAY=5MO;COUNT=3",
                "20260330T080000",
                "20260101T000000",
                "20300101T000000"
            ),
            ["20260330T080000", "20260629T080000", "20260831T080000"]
        );
        // The last workday of the month.
        assert_eq!(
            run(
                "FREQ=MONTHLY;BYDAY=MO,TU,WE,TH,FR;BYSETPOS=-1;COUNT=3",
                "20260130T170000",
                "20260101T000000",
                "20300101T000000"
            ),
            ["20260130T170000", "20260227T170000", "20260331T170000"]
        );
    }

    #[test]
    fn invalid_dates_are_skipped_never_moved() {
        // From 31 January: only the months that have a 31st.
        assert_eq!(
            run(
                "FREQ=MONTHLY;COUNT=4",
                "20260131T090000",
                "20260101T000000",
                "20300101T000000"
            ),
            [
                "20260131T090000",
                "20260331T090000",
                "20260531T090000",
                "20260731T090000"
            ]
        );
        // 30 February does not exist; -1 is the last day whatever the month.
        assert_eq!(
            run(
                "FREQ=YEARLY;BYMONTH=2;BYMONTHDAY=29,30,-1;COUNT=4",
                "20240229T090000",
                "20240101T000000",
                "20300101T000000"
            ),
            [
                "20240229T090000",
                "20250228T090000",
                "20260228T090000",
                "20270228T090000"
            ]
        );
    }

    #[test]
    fn sub_daily_rules_seconds_and_minutes() {
        assert_eq!(
            run(
                "FREQ=SECONDLY;INTERVAL=30;COUNT=3",
                "20260105T090000",
                "20260101T000000",
                "20300101T000000"
            ),
            ["20260105T090000", "20260105T090030", "20260105T090100"]
        );
        assert_eq!(
            run(
                "FREQ=MINUTELY;BYSECOND=0,30;COUNT=4",
                "20260105T090000",
                "20260101T000000",
                "20300101T000000"
            ),
            [
                "20260105T090000",
                "20260105T090030",
                "20260105T090100",
                "20260105T090130"
            ]
        );
        assert_eq!(
            run(
                "FREQ=SECONDLY;BYHOUR=10;BYMINUTE=5;BYSECOND=7;COUNT=3",
                "20260105T090000",
                "20260101T000000",
                "20300101T000000"
            ),
            ["20260105T090000", "20260105T100507", "20260106T100507"]
        );
        // Every hour on the first of the month only: the other days are skipped, not walked.
        assert_eq!(
            run(
                "FREQ=HOURLY;INTERVAL=5;BYMONTHDAY=1;BYHOUR=0,1,2,3,4,5,6,7,8,9,10;COUNT=4",
                "20260101T000000",
                "20260101T000000",
                "20300101T000000"
            ),
            [
                "20260101T000000",
                "20260101T050000",
                "20260101T100000",
                "20260201T010000"
            ]
        );
        // A leap second is no wall-clock time.
        assert_eq!(
            run(
                "FREQ=DAILY;BYSECOND=60;COUNT=2",
                "20260105T090000",
                "20260101T000000",
                "20260201T000000"
            ),
            ["20260105T090000"]
        );
    }

    #[test]
    fn rules_without_an_end_are_bounded() {
        // No date ever: stops at the period bound, with the start only.
        for rule in [
            "FREQ=YEARLY;BYMONTH=2;BYMONTHDAY=30",
            "FREQ=MONTHLY;BYMONTHDAY=31;BYMONTH=4,6,9,11",
            "FREQ=DAILY;BYMONTH=2;BYMONTHDAY=30",
            "FREQ=SECONDLY;BYMONTH=2;BYMONTHDAY=30",
            "FREQ=MINUTELY;BYMONTH=2;BYMONTHDAY=31;COUNT=10",
        ] {
            assert_eq!(
                run(rule, "20260105T090000", "20260101T000000", "99991231T235959"),
                ["20260105T090000"],
                "{rule}"
            );
        }
        // Forever: as many as asked for.
        assert_eq!(
            run(
                "FREQ=SECONDLY",
                "20260105T090000",
                "20260101T000000",
                "99991231T235959"
            )
            .len(),
            1_000
        );
        // A range far from the start goes straight to it.
        assert_eq!(
            run(
                "FREQ=SECONDLY;INTERVAL=7",
                "20000101T000000",
                "20260105T090000",
                "20260105T090020"
            ),
            ["20260105T090005", "20260105T090012", "20260105T090019"]
        );
    }
}
