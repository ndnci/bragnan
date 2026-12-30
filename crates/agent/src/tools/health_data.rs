//! `read_health` (ADR-0217): what the person's phone said of their days. Offered only with models of their own network, or
//! with the online ones they allowed ([`crate::health_data::Offer`]): the executor decides, the tool does not know.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::sync::LazyLock;
use std::time::Duration;

use bragnan_db::db_err;
use bragnan_providers::BoxFuture;
use serde_json::{Value, json};
use time::{Date, OffsetDateTime};

use super::{Effect, Risk, Tool, ToolCtx, ToolDef, ToolError, ToolOutput};
use crate::health_data::{self, Day, day};

pub const READ: &str = "read_health";

/// Days given one by one at most; further back, averages say more.
const MOST_DAYS: i64 = 62;
/// Days an average is made of at most: ten years.
const MOST_AVERAGED: i64 = 3_700;

static DEF: LazyLock<ToolDef> = LazyLock::new(|| ToolDef {
    name: READ,
    title: "Read health data",
    description: "Reads what the health app of the person's phone says of their days: steps, sleep, heart rate, weight \
                  and workouts. `by` gives each day, or the average of each week or month: ask for averages to compare \
                  periods, and never work them out yourself. Look only when the person asks about it. Say what the \
                  figures show, not what illness they would mean: you are not a doctor, and for a worry you send them \
                  to one.",
    parameters: json!({
        "type": "object",
        "properties": {
            "from": { "type": "string", "description": "The first day, YYYY-MM-DD. The last 7 days by default." },
            "to": { "type": "string", "description": "The last day, YYYY-MM-DD. Today by default." },
            "by": { "type": "string", "enum": ["day", "week", "month"], "description": "`day` by default, for 62 days at most." }
        },
        "additionalProperties": false
    }),
    effect: Effect::Read,
    risk: Risk::Low,
    timeout: Duration::from_secs(15),
    internal: false,
    core: false,
});

/// `online`: an online model may answer, so that what comes from an iPhone is left out.
pub struct ReadHealth {
    pub online: bool,
}

fn day_of(args: &Value, key: &str) -> Result<Option<Date>, ToolError> {
    args[key]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| day(s).ok_or_else(|| ToolError::Invalid(format!("`{key}` is a day: YYYY-MM-DD"))))
        .transpose()
}

fn hours(minutes: i64) -> String {
    format!("{} h {:02}", minutes / 60, minutes % 60)
}

/// One day as a line, without what is not known.
fn told(d: &Day) -> String {
    let mut parts: Vec<String> = Vec::new();
    if let Some(n) = d.steps {
        parts.push(format!("{n} steps"));
    }
    if let Some(m) = d.sleep_minutes {
        parts.push(format!("slept {}", hours(m.into())));
    }
    if let (Some(low), Some(high)) = (d.heart_low, d.heart_high) {
        let average = d
            .heart_average
            .map(|a| format!(", {a} on average"))
            .unwrap_or_default();
        parts.push(format!("heart {low} to {high} a minute{average}"));
    }
    if let Some(r) = d.heart_resting {
        parts.push(format!("resting heart {r}"));
    }
    if let Some(w) = d.weight {
        parts.push(format!("{w:.1} kg"));
    }
    for w in d.workouts.iter() {
        parts.push(format!("{} {} min", w.kind.replace('_', " "), w.minutes));
    }
    format!("- {}: {}\n", d.day, parts.join("; "))
}

/// The average of what is known, and of how many days it is.
fn average(of: impl Iterator<Item = f64>) -> Option<(f64, usize)> {
    let all: Vec<f64> = of.collect();
    (!all.is_empty()).then(|| (all.iter().sum::<f64>() / all.len() as f64, all.len()))
}

/// The days of one week or one month, as a line of averages.
fn averaged(name: &str, days: &[&Day]) -> String {
    let mut out = format!("- {name}, {} day(s):", days.len());
    let mut put = |what: String, n: usize| {
        let _ = write!(out, " {what}");
        if n < days.len() {
            let _ = write!(out, " (known for {n})");
        }
        out.push(';');
    };
    if let Some((a, n)) = average(days.iter().filter_map(|d| d.steps.map(f64::from))) {
        put(format!("{a:.0} steps a day"), n);
    }
    if let Some((a, n)) = average(days.iter().filter_map(|d| d.sleep_minutes.map(f64::from))) {
        put(format!("{} of sleep a night", hours(a.round() as i64)), n);
    }
    if let Some((a, n)) = average(days.iter().filter_map(|d| d.heart_average.map(f64::from))) {
        put(format!("heart {a:.0} a minute"), n);
    }
    if let Some((a, n)) = average(days.iter().filter_map(|d| d.heart_resting.map(f64::from))) {
        put(format!("resting heart {a:.0}"), n);
    }
    if let Some((a, n)) = average(days.iter().filter_map(|d| d.weight)) {
        put(format!("{a:.1} kg"), n);
    }
    let workouts: Vec<i32> = days
        .iter()
        .flat_map(|d| d.workouts.iter().map(|w| w.minutes))
        .collect();
    if !workouts.is_empty() {
        put(
            format!(
                "{} workout(s), {} min in all",
                workouts.len(),
                workouts.iter().sum::<i32>()
            ),
            days.len(),
        );
    }
    out.pop();
    out.push('\n');
    out
}

/// The averages of each period, the latest first.
fn periods(days: &[Day], name: impl Fn(Date) -> String) -> String {
    let mut all: BTreeMap<String, Vec<&Day>> = BTreeMap::new();
    for d in days {
        if let Some(on) = day(&d.day) {
            all.entry(name(on)).or_default().push(d);
        }
    }
    all.iter().rev().map(|(n, days)| averaged(n, days)).collect()
}

fn week(on: Date) -> String {
    let monday = on - time::Duration::days(on.weekday().number_days_from_monday().into());
    format!("week of {monday}")
}

fn month(on: Date) -> String {
    format!("{:04}-{:02}", on.year(), u8::from(on.month()))
}

impl Tool for ReadHealth {
    fn def(&self) -> &ToolDef {
        &DEF
    }

    fn call(&self, ctx: ToolCtx, args: Value) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let to = day_of(&args, "to")?
                .unwrap_or_else(|| OffsetDateTime::now_utc().date() + time::Duration::DAY);
            let from = day_of(&args, "from")?.unwrap_or(to - time::Duration::days(7));
            if from > to {
                return Err(ToolError::Invalid("`from` is after `to`".into()));
            }
            let by = args["by"].as_str().unwrap_or("day");
            let most = if by == "day" { MOST_DAYS } else { MOST_AVERAGED };
            let mut tx = ctx.db.scoped(ctx.scope).await?;
            let phones = health_data::phones(&mut tx).await?;
            let mut days = health_data::read(&mut tx, from, to, self.online, most + 1).await?;
            tx.commit().await.map_err(db_err)?;
            let kept_back = self.online && phones.iter().any(|p| p.source == "apple");
            let iphone = "What comes from an iPhone is only read by a model on the person's own network: Apple does not let an app \
                          pass it on. They choose the profile that stays there in My Bragnan, Models.";
            if days.is_empty() {
                let content = match phones.iter().max_by(|a, b| a.last_day.cmp(&b.last_day)) {
                    _ if kept_back => iphone.to_owned(),
                    None => "No phone sent anything yet. The person turns it on in the phone app: More, Settings, Health data."
                        .to_owned(),
                    Some(p) => format!("Nothing for these days. There is something until {}.", p.last_day),
                };
                return Ok(ToolOutput {
                    content,
                    summary: said!("Found 0 day(s)."),
                    subject: None,
                });
            }
            let more = days.len() as i64 > most;
            days.truncate(most as usize);
            let count = days.len();
            let mut content = match by {
                "week" => periods(&days, week),
                "month" => periods(&days, month),
                _ => days.iter().map(told).collect(),
            };
            if more {
                content.push_str("There are more days: ask for a shorter period, or for averages.\n");
            }
            if kept_back {
                content.push_str(iphone);
            }
            Ok(ToolOutput {
                content,
                summary: said!("Found {count} day(s).", count = count),
                subject: None,
            })
        })
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::health_data::Workout;

    fn of(day: &str, steps: Option<i32>, sleep: Option<i32>) -> Day {
        Day {
            day: day.into(),
            steps,
            sleep_minutes: sleep,
            ..Day::default()
        }
    }

    #[test]
    fn a_day_is_told_without_what_is_not_known() {
        let mut d = of("2026-05-04", Some(8120), Some(425));
        (d.heart_low, d.heart_high, d.heart_average) = (Some(48), Some(151), Some(71));
        d.weight = Some(68.4);
        d.workouts.push(Workout {
            kind: "swimming_pool".into(),
            minutes: 35,
        });
        assert_eq!(
            told(&d),
            "- 2026-05-04: 8120 steps; slept 7 h 05; heart 48 to 151 a minute, 71 on average; 68.4 kg; swimming pool 35 min\n"
        );
        assert_eq!(told(&of("2026-05-05", Some(0), None)), "- 2026-05-05: 0 steps\n");
    }

    #[test]
    fn an_average_only_counts_the_days_that_are_known() {
        let days = [
            of("2026-05-10", Some(3000), Some(480)),
            of("2026-05-04", Some(5000), None),
            of("2026-05-03", Some(100), None),
        ];
        assert_eq!(
            periods(&days, week),
            "- week of 2026-05-04, 2 day(s): 4000 steps a day; 8 h 00 of sleep a night (known for 1)\n\
             - week of 2026-04-27, 1 day(s): 100 steps a day\n"
        );
        assert!(periods(&days, month).starts_with("- 2026-05, 3 day(s): 2700 steps a day"));
    }
}
