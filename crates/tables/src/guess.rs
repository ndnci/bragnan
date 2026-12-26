// What spreadsheets write for yes and no, and labels of a test. cspell:ignore vrai faux oui
//! What the columns of an imported file hold, guessed from their values: the person sees it, and changes it, before
//! anything is made. And the reading of those values, which are written in many more ways than those of the app.

use std::collections::{BTreeMap, BTreeSet};

use jiff::civil::{Date, DateTime, Time};
use jiff::tz::TimeZone;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::value::{self, Choice, Kind, Options};
use crate::{COLORS, Field};

/// Choices a guess offers at most: past this, a column of repeated words stays a text.
const MOST_CHOICES: usize = 30;

/// How the days of a column are written, when the file does not say it: `03/04/2026`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = TableDayOrder)]
pub enum DayOrder {
    #[default]
    DayFirst,
    MonthFirst,
}

#[derive(Debug, Clone, PartialEq, Serialize, utoipa::ToSchema)]
#[schema(as = GuessedColumn)]
pub struct Guess {
    pub name: String,
    pub kind: Kind,
    pub options: Options,
    /// Only for days that can be read in two ways: the person says which one is right.
    pub day_order: Option<DayOrder>,
    /// Some of its values, as the file has them.
    pub samples: Vec<String>,
    /// Values that are not empty.
    pub filled: usize,
}

/// `usual`: how the person writes days, used when no value of the column settles it.
pub fn column(name: &str, first: bool, values: &[&str], usual: DayOrder) -> Guess {
    let filled: Vec<&str> = values.iter().copied().filter(|v| !v.is_empty()).collect();
    let (kind, options, day_order) = kind(first, &filled, usual);
    let mut samples: Vec<String> = Vec::new();
    for v in &filled {
        let one: String = v.chars().take(120).collect();
        if !samples.contains(&one) {
            samples.push(one);
        }
        if samples.len() == 3 {
            break;
        }
    }
    Guess {
        name: name.to_owned(),
        kind,
        options,
        day_order,
        samples,
        filled: filled.len(),
    }
}

fn kind(first: bool, filled: &[&str], usual: DayOrder) -> (Kind, Options, Option<DayOrder>) {
    let plain = |k: Kind| (k, Options::default(), None);
    if filled.is_empty() {
        return plain(Kind::Text);
    }
    let all = |is: &dyn Fn(&str) -> bool| filled.iter().all(|v| is(v));
    if all(&|v| ticked(v).is_some_and(|_| !v.bytes().all(|b| b.is_ascii_digit()))) {
        return plain(Kind::Checkbox);
    }
    if all(&|v| money_or_number(v).is_some()) {
        let signs: BTreeSet<Option<&str>> = filled.iter().filter_map(|v| money_or_number(v)).collect();
        // One sign for all of them, or none: `12` among `€ 30` is still an amount.
        let mut said = signs.iter().flatten();
        return match (said.next(), said.next()) {
            (Some(&"%"), None) => (
                Kind::Number,
                Options {
                    unit: Some("%".into()),
                    ..Options::default()
                },
                None,
            ),
            (Some(code), None) => (
                Kind::Money,
                Options {
                    currency: Some((*code).to_owned()),
                    ..Options::default()
                },
                None,
            ),
            (None, _) => plain(Kind::Number),
            _ => plain(Kind::Text),
        };
    }
    if all(&|v| moment(v, usual).is_some() || moment(v, other(usual)).is_some()) {
        let order = [usual, other(usual)]
            .into_iter()
            .find(|o| all(&|v| moment(v, *o).is_some()));
        if let Some(order) = order {
            let timed = filled
                .iter()
                .any(|v| moment(v, order).is_some_and(|m| m.time.is_some()));
            let two_ways = all(&|v| moment(v, other(order)).is_some())
                && filled
                    .iter()
                    .any(|v| moment(v, order).map(|m| m.day) != moment(v, other(order)).map(|m| m.day));
            return (
                if timed { Kind::DateTime } else { Kind::Date },
                Options::default(),
                // Kept also when the values settle it the other way than usual: the reading needs it.
                (two_ways || order != usual).then_some(order),
            );
        }
    }
    if all(&|v| v.starts_with("http://") || v.starts_with("https://")) {
        return plain(Kind::Url);
    }
    if all(&is_email) {
        return plain(Kind::Email);
    }
    if all(&is_phone) {
        return plain(Kind::Phone);
    }
    if filled.iter().any(|v| v.contains('\n') || v.chars().count() > 200) {
        return plain(Kind::LongText);
    }
    // The first column names the row.
    if !first {
        if let Some(options) = choices(filled.iter().copied(), filled.len()) {
            return (Kind::Choice, options, None);
        }
        if filled.iter().any(|v| v.contains(", ")) {
            let parts: Vec<&str> = filled.iter().flat_map(|v| v.split(", ")).map(str::trim).collect();
            if let Some(options) = choices(parts.iter().copied(), parts.len()) {
                return (Kind::Tags, options, None);
            }
        }
    }
    plain(Kind::Text)
}

/// A few short words that come back, in the order they are met.
fn choices<'a>(said: impl Iterator<Item = &'a str>, total: usize) -> Option<Options> {
    let mut names: Vec<&str> = Vec::new();
    let mut seen: BTreeSet<String> = BTreeSet::new();
    for one in said {
        if one.is_empty() || one.chars().count() > 40 {
            return None;
        }
        if seen.insert(one.to_lowercase()) {
            names.push(one);
            if names.len() > MOST_CHOICES {
                return None;
            }
        }
    }
    if total < 4 || names.len() * 2 > total {
        return None;
    }
    Some(Options {
        choices: names
            .iter()
            .enumerate()
            .map(|(i, name)| Choice {
                id: value::new_choice_id(),
                name: (*name).to_owned(),
                color: COLORS[i % COLORS.len()].to_owned(),
            })
            .collect(),
        ..Options::default()
    })
}

fn other(o: DayOrder) -> DayOrder {
    match o {
        DayOrder::DayFirst => DayOrder::MonthFirst,
        DayOrder::MonthFirst => DayOrder::DayFirst,
    }
}

fn ticked(said: &str) -> Option<bool> {
    match said.to_lowercase().as_str() {
        "true" | "yes" | "checked" | "x" | "✓" | "✔" | "☑" | "vrai" | "oui" | "1" => Some(true),
        "false" | "no" | "unchecked" | "☐" | "faux" | "non" | "0" => Some(false),
        _ => None,
    }
}

const SIGNS: [(&str, &str); 6] = [
    ("€", "eur"),
    ("£", "gbp"),
    ("¥", "jpy"),
    ("$", "usd"),
    ("CHF", "chf"),
    ("%", "%"),
];

/// A number and nothing else, with the sign or the code of a currency when it has one. A reference with zeros in front, or
/// a number of a phone, is not one.
#[allow(clippy::option_option)]
fn money_or_number(said: &str) -> Option<Option<&'static str>> {
    let mut rest = said.trim();
    let mut sign = None;
    for (s, code) in SIGNS {
        let without = rest
            .strip_prefix(s)
            .or_else(|| rest.strip_suffix(s))
            .or_else(|| rest.strip_prefix('-').and_then(|r| r.strip_prefix(s)));
        if let Some(without) = without {
            rest = without.trim();
            sign = Some(code);
            break;
        }
    }
    let digits = rest.strip_prefix('-').unwrap_or(rest);
    if !digits.starts_with(|c: char| c.is_ascii_digit())
        || !digits.ends_with(|c: char| c.is_ascii_digit())
        || digits
            .chars()
            .any(|c| !c.is_ascii_digit() && !matches!(c, '.' | ',' | ' ' | '\u{a0}' | '\u{202f}' | '\'' | '\u{2019}'))
        || (digits.len() > 1 && digits.starts_with('0') && !digits.starts_with("0.") && !digits.starts_with("0,"))
        // More digits than a number keeps: a card, a code.
        || digits.bytes().filter(u8::is_ascii_digit).count() > 15
        // Spaces only between thousands.
        || !digits
            .split([' ', '\u{a0}', '\u{202f}'])
            .skip(1)
            .all(|p| p.split(['.', ',']).next().is_some_and(|p| p.len() == 3))
    {
        return None;
    }
    value::number(rest).map(|_| sign)
}

fn is_email(v: &str) -> bool {
    let v = v.strip_prefix("mailto:").unwrap_or(v);
    !v.contains(char::is_whitespace)
        && v.split_once('@')
            .is_some_and(|(who, at)| !who.is_empty() && at.contains('.') && !at.contains('@'))
}

fn is_phone(v: &str) -> bool {
    v.starts_with(['+', '0', '('])
        && (8..=16).contains(&v.bytes().filter(u8::is_ascii_digit).count())
        && v.chars()
            .all(|c| c.is_ascii_digit() || matches!(c, '+' | ' ' | '\u{a0}' | '-' | '.' | '(' | ')' | '/'))
}

/// A day, with its hour when it has one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Moment {
    day: Date,
    time: Option<Time>,
}

const MONTHS: [&str; 12] = [
    "january",
    "february",
    "march",
    "april",
    "may",
    "june",
    "july",
    "august",
    "september",
    "october",
    "november",
    "december",
];

/// `2026-12-26`, `26/12/2026`, `12/26/26 3:00pm`, `December 26, 2026 9:30 AM`, and the first of the two of a period.
fn moment(said: &str, order: DayOrder) -> Option<Moment> {
    let said = said.split(" → ").next().unwrap_or(said).trim();
    if said.len() > 60 {
        return None;
    }
    // What the app itself and most programs write.
    if let Ok(at) = said.parse::<DateTime>()
        && said.get(4..5) == Some("-")
    {
        return Some(Moment {
            day: at.date(),
            time: (said.len() > 10).then(|| at.time()),
        });
    }
    let mut words = said.split_whitespace();
    let first = words.next()?;
    let (day, rest): (Date, Vec<&str>) =
        if first.starts_with(|c: char| c.is_ascii_digit()) && first.contains(['/', '.', '-']) {
            let parts: Vec<i16> = first
                .split(['/', '.', '-'])
                .map(|p| p.parse::<i16>().ok())
                .collect::<Option<_>>()?;
            let [a, b, c] = parts[..] else { return None };
            let (y, m, d) = if first.find(['/', '.', '-']) == Some(4) {
                (a, b, c)
            } else {
                let year = if (0..100).contains(&c) { 2000 + c } else { c };
                match order {
                    DayOrder::DayFirst => (year, b, a),
                    DayOrder::MonthFirst => (year, a, b),
                }
            };
            (
                Date::new(y, i8::try_from(m).ok()?, i8::try_from(d).ok()?).ok()?,
                words.collect(),
            )
        } else {
            // In words: `December 26, 2026`, `26 Dec 2026`.
            let mut three = [first, words.next()?, words.next()?].map(|w| w.trim_end_matches([',', '.']));
            if three[0].starts_with(|c: char| c.is_ascii_digit()) {
                three.swap(0, 1);
            }
            let low = three[0].to_lowercase();
            let month = (low.len() >= 3)
                .then(|| MONTHS.iter().position(|m| m.starts_with(&low)))
                .flatten()?;
            let day = Date::new(
                three[2].parse().ok()?,
                i8::try_from(month + 1).ok()?,
                three[1].parse().ok()?,
            )
            .ok()?;
            (day, words.collect())
        };
    let time = if rest.is_empty() {
        None
    } else {
        Some(hour(&rest.concat())?)
    };
    Some(Moment { day, time })
}

/// `9:30`, `09:30:12`, `3:00pm`.
fn hour(said: &str) -> Option<Time> {
    let low = said.to_lowercase();
    let (clock, afternoon) = match (low.strip_suffix("pm"), low.strip_suffix("am")) {
        (Some(c), _) => (c, Some(true)),
        (_, Some(c)) => (c, Some(false)),
        _ => (low.as_str(), None),
    };
    let mut parts = clock.split(':').map(|p| p.parse::<i8>().ok());
    let (h, m) = (parts.next()??, parts.next()??);
    let s = match parts.next() {
        Some(s) => s?,
        None => 0,
    };
    let h = match afternoon {
        Some(_) if !(1..=12).contains(&h) => return None,
        Some(true) if h < 12 => h + 12,
        Some(false) if h == 12 => 0,
        _ => h,
    };
    Time::new(h, m, s, 0).ok()
}

/// A value of the file, as the table keeps it in `field`; the code of what is wrong otherwise.
pub fn read(
    field: &Field,
    said: &str,
    order: DayOrder,
    zone: &TimeZone,
) -> Result<Option<Value>, &'static str> {
    if said.is_empty() {
        return Ok(None);
    }
    let given = match field.kind {
        Kind::Checkbox => match ticked(said) {
            Some(yes) => json!(yes),
            None => json!(said),
        },
        Kind::Date => match moment(said, order) {
            Some(m) => json!(m.day.to_string()),
            None => json!(said),
        },
        Kind::DateTime => match moment(said, order) {
            // With its own place in time, it is read as it is.
            Some(_) if said.ends_with('Z') || said.rfind('+').is_some_and(|at| at > 10) => json!(said),
            Some(m) => {
                let at = m
                    .day
                    .to_datetime(m.time.unwrap_or(Time::midnight()))
                    .to_zoned_datetime(zone.clone())
                    .map_err(|_| "invalid")?;
                json!(at.timestamp().to_string())
            }
            None => json!(said),
        },
        _ => json!(said),
    };
    value::read(field, &given)
}

/// How somebody writes days: the month first in American English, the day first elsewhere.
pub fn usual(locale: &str, zone: &str) -> DayOrder {
    if locale == "en"
        && (zone.starts_with("America/") || zone.starts_with("US/") || zone == "Pacific/Honolulu")
    {
        DayOrder::MonthFirst
    } else {
        DayOrder::DayFirst
    }
}

/// The columns a table already has under the names of the file: what goes where, before the person says otherwise.
pub fn same_names(columns: &[String], fields: &[Field]) -> BTreeMap<usize, String> {
    columns
        .iter()
        .enumerate()
        .filter_map(|(i, name)| {
            crate::find(fields, name)
                .filter(|f| f.kind != Kind::Formula)
                .map(|f| (i, f.key.clone()))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn guess(values: &[&str]) -> Guess {
        column("x", false, values, DayOrder::DayFirst)
    }

    #[test]
    fn each_column_is_what_its_values_say() {
        for (values, kind) in [
            (&["12", "1 234,50", "-3"][..], Kind::Number),
            (&["12 %", "3 %"], Kind::Number),
            (&["€ 30", "1.250,00 €", "12"], Kind::Money),
            (&["$1,200.50"], Kind::Money),
            // Two currencies are not one amount.
            (&["€ 30", "$ 12"], Kind::Text),
            // A postal code, a reference, a version, a room.
            (&["01000", "69003"], Kind::Text),
            (&["Room 12"], Kind::Text),
            (&["4242424242424242424"], Kind::Text),
            (&["Yes", "No"], Kind::Checkbox),
            (&["checked"], Kind::Checkbox),
            (&["VRAI", "FAUX"], Kind::Checkbox),
            (&["1", "0"], Kind::Number),
            (&["2026-12-26", "2027-01-02"], Kind::Date),
            (&["December 26, 2026", "Jan 2, 2027"], Kind::Date),
            (&["2026-12-26T09:30:00"], Kind::DateTime),
            (&["December 26, 2026 3:00 PM"], Kind::DateTime),
            (&["https://example.test/a"], Kind::Url),
            (&["ada@example.test"], Kind::Email),
            (&["+33 6 12 34 56 78", "01 23 45 67 89"], Kind::Phone),
            (&["one\ntwo"], Kind::LongText),
            (&["Sent", "Sent", "Refused", "sent"], Kind::Choice),
            (&["Sent", "Refused", "To send"], Kind::Text),
            (&["Rust, Remote", "Rust", "Remote, Rust", "Remote"], Kind::Tags),
            (&[], Kind::Text),
        ] {
            assert_eq!(guess(values).kind, kind, "{values:?}");
        }
        assert_eq!(guess(&["€ 30"]).options.currency.as_deref(), Some("eur"));
        assert_eq!(guess(&["12 %"]).options.unit.as_deref(), Some("%"));
        let stage = guess(&["Sent", "Sent", "Refused", "sent"]);
        assert_eq!(stage.options.choices.len(), 2);
        assert_eq!((stage.filled, stage.samples.len()), (4, 3));
        // The first column names the row, whatever comes back in it.
        let first = column("x", true, &["Sent", "Sent", "Sent", "Sent"], DayOrder::DayFirst);
        assert_eq!(first.kind, Kind::Text);
    }

    #[test]
    fn a_day_written_two_ways_is_asked() {
        let g = guess(&["03/04/2026", "05/06/2026"]);
        assert_eq!((g.kind, g.day_order), (Kind::Date, Some(DayOrder::DayFirst)));
        // One value settles it.
        let g = guess(&["03/04/2026", "12/26/2026"]);
        assert_eq!((g.kind, g.day_order), (Kind::Date, Some(DayOrder::MonthFirst)));
        assert_eq!(guess(&["26/12/2026", "01/02/2027"]).day_order, None);
        assert_eq!(guess(&["2026-04-03"]).day_order, None);
        // Nothing reads both.
        assert_eq!(guess(&["26/12/2026", "12/26/2026"]).kind, Kind::Text);
        assert_eq!(usual("en", "America/New_York"), DayOrder::MonthFirst);
        assert_eq!(usual("en", "Europe/London"), DayOrder::DayFirst);
    }

    #[test]
    fn values_are_read_as_the_file_writes_them() {
        let paris = TimeZone::get("Europe/Paris").unwrap();
        let field = |kind: Kind| Field {
            id: uuid::Uuid::nil(),
            table_id: uuid::Uuid::nil(),
            key: "x".into(),
            name: "x".into(),
            kind,
            options: Options::default(),
            required: false,
            unique: false,
            position: 0.0,
        };
        for (kind, said, order, kept) in [
            (Kind::Date, "12/26/26", DayOrder::MonthFirst, json!("2026-12-26")),
            (
                Kind::Date,
                "December 26, 2026 → December 28, 2026",
                DayOrder::DayFirst,
                json!("2026-12-26"),
            ),
            (
                Kind::DateTime,
                "26/12/2026 9:30",
                DayOrder::DayFirst,
                json!("2026-12-26T08:30:00Z"),
            ),
            (
                Kind::DateTime,
                "2026-12-26T09:30:00Z",
                DayOrder::DayFirst,
                json!("2026-12-26T09:30:00Z"),
            ),
            (Kind::Checkbox, "checked", DayOrder::DayFirst, json!(true)),
            (Kind::Money, "1.250,00 €", DayOrder::DayFirst, json!(1250.0)),
            (Kind::Text, "01000", DayOrder::DayFirst, json!("01000")),
        ] {
            assert_eq!(read(&field(kind), said, order, &paris), Ok(Some(kept)), "{said}");
        }
        assert_eq!(read(&field(Kind::Date), "", DayOrder::DayFirst, &paris), Ok(None));
        assert!(read(&field(Kind::Date), "soon", DayOrder::DayFirst, &paris).is_err());
        assert!(read(&field(Kind::Date), "31/02/2026", DayOrder::DayFirst, &paris).is_err());
    }
}
