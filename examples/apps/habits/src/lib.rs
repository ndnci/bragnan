//! Habits: check habits off day by day and see your streaks. Data stays in the app's own database.

use bragnan_app::{Error, Output, db, export, json};
use serde::{Deserialize, Serialize};

#[derive(Deserialize)]
pub struct LogArgs {
    habit: String,
    /// `YYYY-MM-DD`; today (server date) when missing.
    #[serde(default)]
    date: Option<String>,
}

#[derive(Deserialize)]
pub struct RemoveArgs {
    habit: String,
}

#[derive(Deserialize)]
pub struct NoArgs {}

#[derive(Serialize, Debug, PartialEq)]
pub struct Habit {
    habit: String,
    /// Consecutive days up to today (or yesterday, if today is not done yet).
    streak: u32,
    total: u32,
    done_today: bool,
    /// The last seven days, oldest first.
    last_7_days: Vec<bool>,
}

fn clean_name(name: &str) -> Result<String, Error> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 60 {
        return Err(Error::invalid("a habit name has 1 to 60 characters"));
    }
    Ok(name.to_string())
}

/// Days since 1970-01-01 for a `YYYY-MM-DD` date (proleptic Gregorian calendar).
fn day_number(date: &str) -> Option<i64> {
    let mut parts = date.splitn(3, '-');
    let (y, m, d): (i64, i64, i64) = (
        parts.next()?.parse().ok()?,
        parts.next()?.parse().ok()?,
        parts.next()?.parse().ok()?,
    );
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) || date.len() != 10 {
        return None;
    }
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some(era * 146_097 + doe - 719_468)
}

fn today() -> Result<String, Error> {
    #[derive(Deserialize)]
    struct Row {
        today: String,
    }
    let rows: Vec<Row> = db::query("SELECT date('now', 'localtime') AS today", &[])?;
    rows.into_iter()
        .next()
        .map(|r| r.today)
        .ok_or_else(|| Error::failed("no date"))
}

fn log_habit(args: LogArgs) -> Result<Output, Error> {
    let habit = clean_name(&args.habit)?;
    let date = match args.date {
        Some(d) if day_number(&d).is_some() => d,
        Some(_) => return Err(Error::invalid("date must be YYYY-MM-DD")),
        None => today()?,
    };
    db::execute(
        "INSERT INTO habits (name) VALUES (?1) ON CONFLICT (name) DO NOTHING",
        &[json!(habit)],
    )?;
    let added = db::execute(
        "INSERT INTO checkins (habit, day) SELECT name, ?2 FROM habits WHERE name = ?1 ON CONFLICT DO NOTHING",
        &[json!(habit), json!(date)],
    )?;
    let summary = if added.changes == 0 {
        format!("{habit} was already done on {date}")
    } else {
        format!("{habit} done on {date}")
    };
    Ok(Output::text(summary.clone(), summary))
}

fn summarize(name: String, days: &[i64], today: i64) -> Habit {
    let done = |d: i64| days.binary_search(&d).is_ok();
    let start = if done(today) { today } else { today - 1 };
    let mut streak = 0;
    while done(start - i64::from(streak)) {
        streak += 1;
    }
    Habit {
        habit: name,
        streak,
        total: days.len() as u32,
        done_today: done(today),
        last_7_days: (0..7).rev().map(|i| done(today - i)).collect(),
    }
}

fn habit_summary(_: NoArgs) -> Result<Output, Error> {
    #[derive(Deserialize)]
    struct Row {
        name: String,
        day: Option<String>,
    }
    let today = day_number(&today()?).ok_or_else(|| Error::failed("bad date"))?;
    let rows: Vec<Row> = db::query(
        "SELECT h.name AS name, c.day AS day FROM habits h LEFT JOIN checkins c ON c.habit = h.name
         ORDER BY h.name, c.day",
        &[],
    )?;
    let mut habits: Vec<Habit> = Vec::new();
    let mut current: Option<(String, Vec<i64>)> = None;
    for r in rows {
        if current.as_ref().is_none_or(|(n, _)| *n != r.name) {
            if let Some((n, d)) = current.take() {
                habits.push(summarize(n, &d, today));
            }
            current = Some((r.name.clone(), Vec::new()));
        }
        if let (Some((_, days)), Some(d)) = (current.as_mut(), r.day.as_deref().and_then(day_number)) {
            days.push(d);
        }
    }
    if let Some((n, d)) = current {
        habits.push(summarize(n, &d, today));
    }
    let summary = match habits.len() {
        0 => "No habits yet".to_string(),
        1 => "1 habit".to_string(),
        n => format!("{n} habits"),
    };
    Ok(Output::json(json!({ "habits": habits }), summary))
}

fn remove_habit(args: RemoveArgs) -> Result<Output, Error> {
    let habit = clean_name(&args.habit)?;
    db::execute("DELETE FROM checkins WHERE habit = ?1", &[json!(habit)])?;
    let gone = db::execute("DELETE FROM habits WHERE name = ?1", &[json!(habit)])?;
    if gone.changes == 0 {
        return Err(Error::invalid(format!("there is no habit called {habit}")));
    }
    Ok(Output::text(
        format!("{habit} removed"),
        format!("{habit} removed"),
    ))
}

export! {
    "log_habit" => log_habit,
    "habit_summary" => habit_summary,
    "remove_habit" => remove_habit,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn day_numbers() {
        assert_eq!(day_number("1970-01-01"), Some(0));
        assert_eq!(day_number("2000-03-01"), Some(11_017));
        assert_eq!(
            day_number("2024-02-29").unwrap() + 1,
            day_number("2024-03-01").unwrap()
        );
        assert_eq!(day_number("2024-13-01"), None);
        assert_eq!(day_number("yesterday"), None);
    }

    #[test]
    fn streaks_count_back_from_today_or_yesterday() {
        let t = day_number("2027-05-10").unwrap();
        let h = summarize("Run".into(), &[t - 3, t - 2, t - 1], t);
        assert_eq!((h.streak, h.done_today, h.total), (3, false, 3));
        assert_eq!(h.last_7_days, vec![false, false, false, true, true, true, false]);
        let h = summarize("Run".into(), &[t - 5, t - 1, t], t);
        assert_eq!((h.streak, h.done_today), (2, true));
        assert_eq!(summarize("Run".into(), &[t - 3], t).streak, 0);
    }

    #[test]
    fn names_and_dates_are_checked() {
        bragnan_app::testing::mock(|_| Ok(json!({"changes": 1, "last_insert_rowid": 1})));
        assert_eq!(call_tool("log_habit", json!({"habit": "  "}))["invalid"], true);
        assert_eq!(
            call_tool("log_habit", json!({"habit": "Read", "date": "May 3"}))["invalid"],
            true
        );
        let out = call_tool("log_habit", json!({"habit": "Read", "date": "2027-05-03"}));
        assert_eq!(out["summary"], "Read done on 2027-05-03");
    }
}
