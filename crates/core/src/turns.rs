//! Whose turn it is (ADR-0304): people in an order, a rhythm, and what was passed or exchanged. The web and the phone work out
//! the same (`packages/client/src/turns.ts`), and `contracts/turns.json` holds cases for both. The server keeps it
//! (`bragnan_pages::turns`), and the terminal reads it.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use time::{Date, Duration, Month};

/// Turns that are over, when they go by what is done.
pub const MAX_COUNT: i64 = 1_000_000_000;
/// The years a turn can begin in: far enough for anyone, and no sum of days goes too far.
const YEARS: std::ops::RangeInclusive<i32> = 1970..=2200;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rhythm {
    Day,
    Week,
    Month,
    Done,
}

pub fn rhythm(said: &str) -> Option<Rhythm> {
    Some(match said {
        "day" => Rhythm::Day,
        "week" => Rhythm::Week,
        "month" => Rhythm::Month,
        "done" => Rhythm::Done,
        _ => return None,
    })
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Swap {
    pub n: i64,
    pub who: String,
}

/// What the widget keeps: where the order began, and what was exchanged since, by the number of the turn.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Turn {
    pub from: String,
    pub first: String,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub count: i64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub swaps: Vec<Swap>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub done: Option<String>,
}

#[allow(clippy::trivially_copy_pass_by_ref)] // What serde asks for.
fn is_zero(n: &i64) -> bool {
    *n == 0
}

/// A widget as it is kept.
#[derive(Debug, Clone)]
pub struct Order {
    pub people: Vec<String>,
    pub every: Rhythm,
    pub each: i64,
    from: Date,
    pub turn: Turn,
}

pub fn day(said: &str) -> Option<Date> {
    Date::parse(said, time::macros::format_description!("[year]-[month]-[day]"))
        .ok()
        .filter(|d| YEARS.contains(&d.year()))
}

/// The same day so many months later, or the last one of a shorter month.
fn months_later(from: Date, months: i64) -> Date {
    let all = i64::from(from.year()) * 12 + i64::from(u8::from(from.month())) - 1 + months;
    let year = i32::try_from(all.div_euclid(12)).unwrap_or(from.year());
    let month = u8::try_from(all.rem_euclid(12) + 1)
        .ok()
        .and_then(|m| Month::try_from(m).ok())
        .unwrap_or(from.month());
    Date::from_calendar_date(year, month, from.day().min(month.length(year))).unwrap_or(from)
}

impl Order {
    pub fn read(config: &Value) -> Option<Self> {
        let turn: Turn = serde_json::from_value(config["turn"].clone()).ok()?;
        let people: Vec<String> = config["items"]
            .as_array()?
            .iter()
            // Their account is closed or out of reach: they take no turn until they are back (ADR-0308).
            .filter(|i| i["gone"] != true)
            .filter_map(|i| i["id"].as_str().map(str::to_owned))
            .collect();
        (!people.is_empty()).then_some(Self {
            people,
            every: rhythm(config["every"].as_str().unwrap_or_default())?,
            each: config["each"].as_i64().unwrap_or(1).max(1),
            from: day(&turn.from)?,
            turn,
        })
    }

    pub fn count(&self) -> i64 {
        self.people.len() as i64
    }

    /// The first day of a turn; none when it goes by what is done.
    pub fn starts(&self, n: i64) -> Option<Date> {
        let days = match self.every {
            Rhythm::Done => return None,
            Rhythm::Month => return Some(months_later(self.from, n * self.each)),
            Rhythm::Week => n * self.each * 7,
            Rhythm::Day => n * self.each,
        };
        self.from.checked_add(Duration::days(days))
    }

    /// The number of the turn of that day.
    pub fn now(&self, today: Date) -> i64 {
        let days = (today - self.from).whole_days();
        let n = match self.every {
            Rhythm::Done => return self.turn.count,
            Rhythm::Day => days.div_euclid(self.each),
            Rhythm::Week => days.div_euclid(7 * self.each),
            Rhythm::Month => {
                let months = |d: Date| i64::from(d.year()) * 12 + i64::from(u8::from(d.month()));
                let n = (months(today) - months(self.from)).div_euclid(self.each);
                n - i64::from(self.starts(n).is_some_and(|d| d > today))
            }
        };
        n.max(0)
    }

    pub fn place(&self, who: &str) -> Option<i64> {
        self.people.iter().position(|p| p == who).map(|i| i as i64)
    }

    /// Whose turn it is by the order alone.
    fn usual(&self, n: i64) -> &str {
        let first = self.place(&self.turn.first).unwrap_or(0);
        &self.people[(first + n).rem_euclid(self.count()) as usize]
    }

    pub fn who(&self, n: i64) -> &str {
        self.turn
            .swaps
            .iter()
            .find(|s| s.n == n)
            .and_then(|s| self.people.iter().find(|p| **p == s.who))
            .map_or_else(|| self.usual(n), String::as_str)
    }

    /// An exchange that changes nothing, or that is behind, is not kept.
    fn tidy(&mut self, now: i64) {
        let swaps = std::mem::take(&mut self.turn.swaps);
        self.turn.swaps = swaps
            .into_iter()
            .filter(|s| s.n >= now && self.place(&s.who).is_some() && self.usual(s.n) != s.who)
            .collect();
        self.turn.swaps.sort_by_key(|s| s.n);
    }

    /// The one after takes this turn, and the order goes on from them: everybody comes one turn earlier.
    pub fn skip(&mut self, n: i64) {
        self.turn.first = self.people
            [((self.place(&self.turn.first).unwrap_or(0) + 1).rem_euclid(self.count())) as usize]
            .clone();
        self.turn.swaps.retain(|s| s.n > n);
        for s in &mut self.turn.swaps {
            s.n -= 1;
        }
        self.tidy(n);
    }

    /// They take this turn, and give the next one that was theirs.
    pub fn swap(&mut self, n: i64, with: &str) {
        let gives = self.who(n).to_owned();
        let last = self.turn.swaps.iter().map(|s| s.n).max().unwrap_or(n).max(n);
        let theirs = (n + 1..=last + self.count()).find(|k| self.who(*k) == with);
        self.turn.swaps.retain(|s| s.n != n && Some(s.n) != theirs);
        self.turn.swaps.push(Swap {
            n,
            who: with.to_owned(),
        });
        if let Some(k) = theirs {
            self.turn.swaps.push(Swap { n: k, who: gives });
        }
        self.tidy(n);
    }

    pub fn done(&mut self, today: Date) {
        self.turn.count += 1;
        self.turn.done = Some(today.to_string());
        self.tidy(self.turn.count);
    }
}

/// Whose turn it is, and until which day, as the assistant says it: nothing for a widget that cannot be read.
pub fn told(config: &Value, today: Date) -> Option<(String, Option<Date>, Option<String>)> {
    let order = Order::read(config)?;
    let n = order.now(today);
    let name = |id: &str| {
        config["items"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|i| i["id"] == id)
            .and_then(|i| i["text"].as_str())
            .map(str::to_owned)
    };
    Some((name(order.who(n))?, order.starts(n + 1), name(order.who(n + 1))))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use serde_json::json;

    use super::*;

    fn cases() -> Value {
        serde_json::from_str(include_str!("../../../contracts/turns.json")).unwrap()
    }
    fn config(c: &Value) -> Value {
        let people: Vec<Value> = c["people"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| {
                let gone = c["gone"].as_array().is_some_and(|g| g.contains(p));
                json!({ "id": p, "text": p, "gone": gone })
            })
            .collect();
        json!({ "text": "The bins", "items": people, "every": c["every"], "each": c["each"], "turn": c["turn"] })
    }
    fn on(c: &Value) -> Date {
        day(c["today"].as_str().unwrap()).unwrap()
    }

    #[test]
    fn whose_turn_it_is() {
        for c in cases()["states"].as_array().unwrap() {
            let order = Order::read(&config(c)).unwrap();
            let n = order.now(on(c));
            assert_eq!(order.who(n), c["who"], "{}", c["says"]);
            assert_eq!(json!(order.starts(n).map(|d| d.to_string())), c["since"]);
            assert_eq!(json!(order.starts(n + 1).map(|d| d.to_string())), c["until"]);
        }
    }

    #[test]
    fn what_a_press_does() {
        for c in cases()["acts"].as_array().unwrap() {
            let mut order = Order::read(&config(c)).unwrap();
            let n = order.now(on(c));
            match c["act"].as_str().unwrap() {
                "skip" => order.skip(n),
                "swap" => order.swap(n, c["with"].as_str().unwrap()),
                _ => order.done(on(c)),
            }
            assert_eq!(json!(order.turn), c["after"], "{}", c["says"]);
        }
    }
}
