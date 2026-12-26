//! The automations, from a terminal: what they do, their last runs, their pause, the programs that wait for an answer, and
//! asking Bragnan to repair or change one (ADR-0187).

use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};

use crate::ask;
use crate::show::{clean, short};
use crate::talk;
use crate::things::{Out, pick, rows, tail, text};
use bragnan_paired::http::{Client, part};

const PATH: &str = "/api/v1/automations";

/// What is asked when nothing is said.
const REPAIR: &str = "Repair this automation: find out why its last run failed, and correct it.";

fn state(a: &Value) -> &'static str {
    if a["script_pending"] == true {
        "program to approve"
    } else if text(a, "status") == "active" {
        "on"
    } else {
        "paused"
    }
}

fn when(a: &Value) -> String {
    match text(a, "trigger") {
        "schedule" => format!("{} ({})", text(a, "schedule"), text(a, "timezone")),
        "event" => format!("on {}", text(a, "event_kind")),
        "once" => text(a, "run_at").to_owned(),
        other => other.to_owned(),
    }
}

async fn all(client: &mut Client) -> Result<Value> {
    let all = client.get(PATH).await?;
    // Reminders have a place of their own.
    Ok(Value::Array(
        rows(&all)
            .iter()
            .filter(|a| text(a, "purpose") != "reminder")
            .cloned()
            .collect(),
    ))
}

async fn one(client: &mut Client, said: &str) -> Result<Value> {
    let all = all(client).await?;
    Ok(pick(rows(&all), said, "id", "name")?.clone())
}

fn path_of(a: &Value, rest: &str) -> String {
    format!("{PATH}/{}{rest}", part(text(a, "id")))
}

pub async fn list(client: &mut Client, out: Out) -> Result<()> {
    let all = all(client).await?;
    let table = rows(&all)
        .iter()
        .map(|a| {
            vec![
                tail(text(a, "id")),
                state(a).to_owned(),
                short(&when(a), 40),
                short(text(a, "name"), 60),
            ]
        })
        .collect();
    let none = "No automation yet. Ask Bragnan for something to watch or to repeat.";
    out.list(&all, &["ID", "STATE", "WHEN", "NAME"], table, none);
    Ok(())
}

/// One run: when, how it ended, and why.
fn ran(r: &Value) -> String {
    let why = match (text(r, "error_code"), text(r, "ending")) {
        ("", "") => String::new(),
        ("", ending) => format!(" ({ending})"),
        (code, _) => format!(" ({code})"),
    };
    clean(&format!(
        "{} {}{why}",
        text(r, "scheduled_for"),
        text(r, "status")
    ))
}

pub async fn show(client: &mut Client, said: &str, out: Out) -> Result<()> {
    let a = one(client, said).await?;
    let mut lines = vec![
        clean(text(&a, "name")),
        format!("{}, {}", clean(&when(&a)), state(&a)),
    ];
    let asked = text(&a["action_config"], "prompt");
    if !asked.is_empty() {
        lines.push(format!("Asks Bragnan: {}", clean(asked)));
    }
    if a["script_pending"] == true {
        lines.push(format!(
            "A program waits for you: bragnan automations approve {}",
            tail(text(&a, "id"))
        ));
    }
    if a["script_always"] == true {
        lines.push("New versions of its program run without asking, within the one that runs.".to_owned());
    }
    let runs = client.get(&path_of(&a, "/runs?limit=5")).await?;
    lines.extend(rows(&runs).iter().map(|r| format!("  {}", ran(r))));
    if rows(&runs).first().is_some_and(|r| text(r, "status") == "failed") {
        lines.push(format!(
            "\nThe last run failed. bragnan automations ask {} asks Bragnan to repair it.",
            tail(text(&a, "id"))
        ));
    }
    out.done(&a, &lines.join("\n"));
    Ok(())
}

pub async fn pause(client: &mut Client, said: &str, paused: bool, out: Out) -> Result<()> {
    let a = one(client, said).await?;
    let now = client
        .put(&path_of(&a, "/paused"), &json!({ "paused": paused }))
        .await?;
    out.done(&now, &format!("{}: {}.", clean(text(&now, "name")), state(&now)));
    Ok(())
}

pub async fn run(client: &mut Client, said: &str, out: Out) -> Result<()> {
    let a = one(client, said).await?;
    let queued = client.post(&path_of(&a, "/run"), &json!({})).await?;
    out.done(&queued, "It starts within a minute.");
    Ok(())
}

/// What a version of a program may do, one thing a line.
fn may(v: &Value) -> Vec<String> {
    let list = |v: &Value| {
        rows(v)
            .iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join(", ")
    };
    let sites = list(&v["sites"]);
    let wakes = v["max_wakes_per_day"].as_i64().unwrap_or(0);
    let mut lines = vec![
        format!("Reaches: {}", if sites.is_empty() { "no site" } else { &sites }),
        match wakes {
            0 => "Wakes Bragnan: never".to_owned(),
            n => format!(
                "Wakes Bragnan: at most {n} a day, and asks: {}",
                text(v, "wake_prompt")
            ),
        },
    ];
    lines.extend(rows(&v["permissions"]).iter().map(|p| {
        format!(
            "Without asking you: {}, up to {} a day",
            text(p, "label"),
            p["per_day"]
        )
    }));
    lines.push(match v["test"]["ok"].as_bool() {
        Some(true) => "Test: passed".to_owned(),
        Some(false) => "Test: failed".to_owned(),
        None => "Test: none".to_owned(),
    });
    lines.iter().map(|l| clean(l)).collect()
}

/// Answers the version of the program that waits, once it was shown whole.
pub async fn answer(client: &mut Client, said: &str, how: Answer, yes: bool, out: Out) -> Result<()> {
    let a = one(client, said).await?;
    let versions = client.get(&path_of(&a, "/script")).await?;
    let v = rows(&versions)
        .iter()
        .find(|v| text(v, "status") == "pending")
        .with_context(|| format!("no program of “{}” waits for you", clean(text(&a, "name"))))?;
    let path = path_of(&a, &format!("/script/{}", part(text(v, "id"))));
    if how == Answer::No {
        let now = client.post(&format!("{path}/reject"), &json!({})).await?;
        out.done(&now, "Declined. This version will never run.");
        return Ok(());
    }
    if !yes {
        let shown: Vec<String> = text(v, "code").lines().map(clean).collect();
        eprintln!("{}\n\n{}\n", clean(text(v, "summary")), may(v).join("\n"));
        eprintln!("{}\n", shown.join("\n"));
        let question = match how {
            Answer::Always => {
                "Approve this program, and let the next versions run without asking you, as long as their test \
                 passes and they go no further?"
            }
            _ => "Approve this program?",
        };
        if !ask::sure(question)? {
            return Ok(());
        }
    }
    let always = how == Answer::Always;
    let now = client
        .post(&format!("{path}/approve?always={always}"), &json!({}))
        .await?;
    out.done(&now, "Approved. It runs from its next time.");
    Ok(())
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    Once,
    /// And the next versions, within this one.
    Always,
    No,
}

/// The next versions of its program run without asking, or ask again.
pub async fn always(client: &mut Client, said: &str, on: bool, out: Out) -> Result<()> {
    let a = one(client, said).await?;
    let now = client
        .put(&path_of(&a, "/script/always"), &json!({ "always": on }))
        .await?;
    out.done(
        &now,
        if on {
            "New versions run once their test passes, unless they go further than the one that runs."
        } else {
            "Each new version asks you."
        },
    );
    Ok(())
}

/// Asks Bragnan to repair or change it, and follows the answer: each change is approved here like in any request.
pub async fn ask(client: &mut Client, said: &str, words: &str, out: Out) -> Result<u8> {
    let a = one(client, said).await?;
    let wanted = match words.trim() {
        "" => REPAIR,
        words => words,
    };
    let asked = client
        .post(&path_of(&a, "/ask"), &json!({ "text": wanted }))
        .await?;
    let id = text(&asked["run"], "id").to_owned();
    ensure!(!id.is_empty(), "the instance did not say which request it is");
    talk::watched(client, &id, out).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_automation_says_how_it_is_and_how_it_went() {
        let a = json!({ "status": "active", "trigger": "schedule", "schedule": "0 8 * * *", "timezone": "Europe/Paris" });
        assert_eq!((state(&a), when(&a).as_str()), ("on", "0 8 * * * (Europe/Paris)"));
        let a = json!({ "status": "paused", "trigger": "event", "event_kind": "table.row_added" });
        assert_eq!((state(&a), when(&a).as_str()), ("paused", "on table.row_added"));
        let r = json!({ "scheduled_for": "2027-01-04T07:00:00Z", "status": "failed", "error_code": "no_provider" });
        assert_eq!(ran(&r), "2027-01-04T07:00:00Z failed (no_provider)");
    }

    #[test]
    fn a_program_says_all_it_may_do_before_it_is_approved() {
        let v = json!({
            "sites": ["a.example", "b.example"], "max_wakes_per_day": 2, "wake_prompt": "Sum it up.",
            "permissions": [{ "tool": "browser_act", "per_day": 3, "label": "job applications" }],
            "test": { "ok": false },
        });
        assert_eq!(
            may(&v),
            [
                "Reaches: a.example, b.example",
                "Wakes Bragnan: at most 2 a day, and asks: Sum it up.",
                "Without asking you: job applications, up to 3 a day",
                "Test: failed",
            ]
        );
        let v = json!({ "sites": [], "max_wakes_per_day": 0, "permissions": [], "test": null });
        assert_eq!(
            may(&v),
            ["Reaches: no site", "Wakes Bragnan: never", "Test: none"]
        );
    }
}
