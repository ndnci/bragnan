//! The morning brief from a terminal (ADR-0159): the same choices as My Bragnan, Morning brief.

use anyhow::{Context as _, Result, bail};
use reqwest::Method;
use serde_json::{Value, json};

use crate::show::clean;
use crate::things::{Out, text, when};
use bragnan_paired::http::{Client, part};

const PATH: &str = "/api/v1/me/brief";

/// What the person gave; the rest stays as it is.
pub struct Wanted {
    pub time: Option<String>,
    pub days: Option<Vec<String>>,
    pub reads: Option<Vec<String>>,
    pub words: Option<String>,
    pub past_limits: Option<bool>,
    pub gathers: Option<String>,
    /// Which shared spaces, and those named with `only`.
    pub spaces: Option<(&'static str, Vec<String>)>,
}

impl Wanted {
    /// Over what is there, or what a first brief looks like.
    fn over(self, there: &Value) -> Value {
        let (spaces, ids) = match self.spaces {
            Some((which, ids)) => (Some(json!(which)), Some(json!(ids))),
            None => (None, None),
        };
        let or = |given: Option<Value>, key: &str, first: Value| {
            given.unwrap_or_else(|| {
                // No brief yet, or a server that does not say this one.
                if there[key].is_null() {
                    first
                } else {
                    there[key].clone()
                }
            })
        };
        let upper = |v: Vec<String>| json!(v.iter().map(|d| d.trim().to_uppercase()).collect::<Vec<_>>());
        let lower = |v: Vec<String>| json!(v.iter().map(|d| d.trim().to_lowercase()).collect::<Vec<_>>());
        json!({
            "time": or(self.time.map(|t| json!(t)), "time", json!("07:30")),
            "days": or(self.days.map(upper), "days", json!(["MO", "TU", "WE", "TH", "FR"])),
            "reads": or(self.reads.map(lower), "reads", json!(["calendar", "tasks", "reminders", "inbox"])),
            "words": or(self.words.map(|w| json!(w)), "words", Value::Null),
            "past_limits": or(self.past_limits.map(|p| json!(p)), "past_limits", json!(true)),
            "gathers": or(self.gathers.map(|g| json!(g)), "gathers", json!("chosen")),
            "spaces": or(spaces, "spaces", json!("all")),
            "space_ids": or(ids, "space_ids", json!([])),
        })
    }
}

async fn mine(client: &mut Client) -> Result<Value> {
    Ok(client.get(PATH).await?["brief"].clone())
}

/// Its automation, which one pauses and runs.
async fn automation(client: &mut Client) -> Result<String> {
    let brief = mine(client).await?;
    let id = brief["automation_id"]
        .as_str()
        .context("you have no morning brief yet: bragnan brief set --time 07:30")?;
    Ok(format!("/api/v1/automations/{}", part(id)))
}

fn said(brief: &Value) -> String {
    let list = |key: &str| {
        brief[key]
            .as_array()
            .map(|all| {
                all.iter()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join(", ")
            })
            .unwrap_or_default()
    };
    let mut lines = vec![
        format!(
            "At {} ({}), {}",
            text(brief, "time"),
            text(brief, "timezone"),
            list("days")
        ),
        format!("Looks at: {}", list("reads")),
    ];
    if let Some(words) = brief["words"].as_str() {
        lines.push(format!("And: {}", clean(words)));
    }
    let gathers = match brief["gathers"].as_str() {
        Some("same_time") => "at the same time",
        Some("one_hour") => "within an hour",
        Some("two_hours") => "within two hours",
        Some("three_hours") => "within three hours",
        _ => "",
    };
    if !gathers.is_empty() {
        lines.push(format!("Tells what your automations ask {gathers} of it."));
    }
    let shared: Vec<String> = brief["from_spaces"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|a| a["stands"] == "told")
        .map(|a| format!("{} ({})", clean(text(a, "name")), clean(text(a, "space"))))
        .collect();
    if !shared.is_empty() {
        lines.push(format!("From your shared spaces: {}.", shared.join(", ")));
    }
    if brief["past_limits"] == false {
        lines.push("It stops at the limits of one request, with what it has.".to_owned());
    }
    lines.push(if brief["on"] == true {
        format!("Next one: {}", when(brief, "next_at"))
    } else {
        "Paused: bragnan brief on".to_owned()
    });
    lines.join("\n")
}

pub async fn show(client: &mut Client, out: Out) -> Result<()> {
    let brief = mine(client).await?;
    let words = if brief.is_null() {
        "No morning brief. Turn it on with: bragnan brief set --time 07:30".to_owned()
    } else {
        said(&brief)
    };
    out.done(&brief, &words);
    Ok(())
}

pub async fn set(client: &mut Client, wanted: Wanted, out: Out) -> Result<()> {
    let there = mine(client).await?;
    let made = client.call(Method::PUT, PATH, Some(&wanted.over(&there))).await?;
    out.done(&made, &said(&made));
    Ok(())
}

pub async fn pause(client: &mut Client, paused: bool, out: Out) -> Result<()> {
    let path = format!("{}/paused", automation(client).await?);
    let done = client
        .call(Method::PUT, &path, Some(&json!({ "paused": paused })))
        .await?;
    out.done(&done, if paused { "Paused." } else { "On again." });
    Ok(())
}

pub async fn now(client: &mut Client, out: Out) -> Result<()> {
    let path = format!("{}/run", automation(client).await?);
    let done = client.call(Method::POST, &path, None).await?;
    out.done(
        &done,
        "It is being written. It arrives in your inbox: bragnan inbox",
    );
    Ok(())
}

pub async fn remove(client: &mut Client, out: Out) -> Result<()> {
    if mine(client).await?.is_null() {
        bail!("you have no morning brief");
    }
    let done = client.call(Method::DELETE, PATH, None).await?;
    out.done(&done, "Removed, with its history.");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_left_out_stays_as_it_is() {
        let wanted = |time: Option<&str>, days: Option<Vec<&str>>| Wanted {
            time: time.map(str::to_owned),
            days: days.map(|d| d.into_iter().map(str::to_owned).collect()),
            reads: None,
            words: None,
            past_limits: None,
            gathers: None,
            spaces: None,
        };
        let first = wanted(None, Some(vec!["sa", " su"])).over(&Value::Null);
        assert_eq!(first["time"], "07:30");
        assert_eq!(first["days"], json!(["SA", "SU"]));
        assert_eq!(first["spaces"], "all");
        let there = json!({ "time": "06:00", "days": ["MO"], "reads": ["tasks"], "words": "The weather", "past_limits": false, "gathers": "one_hour",
            "spaces": "only", "space_ids": ["a"] });
        let changed = wanted(Some("08:15"), None).over(&there);
        assert_eq!(
            changed,
            json!({ "time": "08:15", "days": ["MO"], "reads": ["tasks"], "words": "The weather", "past_limits": false, "gathers": "one_hour",
                "spaces": "only", "space_ids": ["a"] })
        );
        let mut none = wanted(None, None);
        none.spaces = Some(("none", Vec::new()));
        let none = none.over(&there);
        assert_eq!(
            (&none["spaces"], &none["space_ids"]),
            (&json!("none"), &json!([]))
        );
    }
}
