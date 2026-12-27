//! What the person's phone says of their health, from a terminal (ADR-0217). Only the phone app sends it.

use anyhow::Result;
use serde_json::Value;

use crate::ask;
use crate::show::clean;
use crate::things::{Out, rows, text};
use bragnan_paired::http::{Client, part};

const PATH: &str = "/api/v1/health-data";

fn number(day: &Value, name: &str) -> String {
    day[name].as_i64().map(|n| n.to_string()).unwrap_or_default()
}

fn hours(day: &Value) -> String {
    day["sleep_minutes"]
        .as_i64()
        .map(|m| format!("{}:{:02}", m / 60, m % 60))
        .unwrap_or_default()
}

fn workouts(day: &Value) -> String {
    let all: Vec<String> = rows(&day["workouts"])
        .iter()
        .map(|w| {
            format!(
                "{} {} min",
                clean(text(w, "kind")).replace('_', " "),
                number(w, "minutes")
            )
        })
        .collect();
    all.join(", ")
}

pub async fn days(client: &mut Client, from: Option<&str>, to: Option<&str>, out: Out) -> Result<()> {
    let mut query = Vec::new();
    for (name, said) in [("from", from), ("to", to)] {
        if let Some(said) = said {
            query.push(format!("{name}={}", part(said)));
        }
    }
    let found = client.get(&format!("{PATH}/days?{}", query.join("&"))).await?;
    let table = rows(&found)
        .iter()
        .map(|d| {
            vec![
                clean(text(d, "day")),
                number(d, "steps"),
                hours(d),
                number(d, "heart_average"),
                number(d, "heart_resting"),
                d["weight"]
                    .as_f64()
                    .map(|w| format!("{w:.1}"))
                    .unwrap_or_default(),
                workouts(d),
            ]
        })
        .collect();
    out.list(
        &found,
        &["DAY", "STEPS", "SLEEP", "HEART", "RESTING", "KG", "WORKOUTS"],
        table,
        "Nothing for these days. The phone app sends them: More, Settings, Health data.",
    );
    Ok(())
}

pub async fn remove(client: &mut Client, yes: bool, out: Out) -> Result<()> {
    let sure = "Delete all your health data from Bragnan? Your phone keeps its own. Turn it off in the phone app too, or it \
                sends the last days again.";
    if !yes && !ask::sure(sure)? {
        return Ok(());
    }
    let gone = client.delete(PATH).await?;
    out.done(&gone, "Deleted.");
    Ok(())
}
