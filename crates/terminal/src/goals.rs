//! The goals the assistant keeps at, from a terminal (ADR-0193): the same as Tasks, Goals.

use anyhow::Result;
use reqwest::Method;
use serde_json::{Value, json};

use crate::ask;
use crate::show::{clean, short};
use crate::things::{Out, pick, rows, tail, text};
use bragnan_paired::http::{Client, part};

const PATH: &str = "/api/v1/goals";

fn state(g: &Value) -> String {
    match (text(g, "state"), text(g, "reason")) {
        ("waiting", "day_limit") => "waits: enough turns for today".into(),
        ("waiting", "budget") => "waits: your budget is spent".into(),
        ("waiting", _) => "goes on in a moment".into(),
        ("working", _) if text(g, "run_status") == "waiting_user" => {
            "needs your answer: bragnan inbox".into()
        }
        ("working", _) => "at work".into(),
        ("checking", _) => "being checked".into(),
        ("paused", "turns") => "on hold: its turns are used up".into(),
        ("paused", "needs_person") => "on hold: only you can help now".into(),
        ("paused", "failed") => "on hold: a turn failed".into(),
        ("paused", "unchecked") => "on hold: its last turn could not be checked".into(),
        ("paused", "role") => "on hold: your role does not allow it".into(),
        ("paused", _) => "on hold".into(),
        ("reached", _) => "reached".into(),
        (_, _) => "given up".into(),
    }
}

fn turns(g: &Value) -> String {
    let n = |name: &str| g[name].as_i64().unwrap_or(0);
    format!("{}/{}", n("turns"), n("max_turns"))
}

pub async fn list(client: &mut Client, out: Out) -> Result<()> {
    let all = client.get(PATH).await?;
    let table = rows(&all["goals"])
        .iter()
        .map(|g| {
            vec![
                tail(text(g, "id")),
                turns(g),
                state(g),
                short(text(g, "goal"), 60),
            ]
        })
        .collect();
    let none = "No goal yet. `bragnan goals add <what you want to reach>` gives one.";
    out.list(&all, &["ID", "TURNS", "STATE", "GOAL"], table, none);
    Ok(())
}

async fn one(client: &mut Client, said: &str) -> Result<Value> {
    let all = client.get(PATH).await?;
    Ok(pick(rows(&all["goals"]), said, "id", "goal")?.clone())
}

fn path_of(g: &Value) -> String {
    format!("{PATH}/{}", part(text(g, "id")))
}

pub async fn show(client: &mut Client, said: &str, out: Out) -> Result<()> {
    let g = one(client, said).await?;
    let mut lines = vec![clean(text(&g, "goal"))];
    if let Some(when) = g["done_when"].as_str() {
        lines.push(format!("Reached when: {}", clean(when)));
    }
    lines.push(format!("Turns {}, {}", turns(&g), state(&g)));
    for t in rows(&g["done"]) {
        let verdict = text(t, "verdict").replace('_', " ");
        lines.push(format!(
            "  {}. {} {}",
            t["turn"].as_i64().unwrap_or(0),
            if verdict.is_empty() {
                "not checked".to_owned()
            } else {
                verdict
            },
            clean(text(t, "note"))
        ));
    }
    out.done(&g, &lines.join("\n"));
    Ok(())
}

pub async fn add(
    client: &mut Client,
    goal: &str,
    when: Option<&str>,
    turns: Option<i16>,
    out: Out,
) -> Result<()> {
    let made = client
        .post(PATH, &json!({ "goal": goal, "done_when": when, "turns": turns }))
        .await?;
    out.done(
        &made,
        &format!(
            "Begun: {}\nYou are told when it is reached, or when you are needed.",
            clean(text(&made, "goal"))
        ),
    );
    Ok(())
}

/// `action`: `pause` or `resume`.
pub async fn act(client: &mut Client, said: &str, action: &str, out: Out) -> Result<()> {
    let g = one(client, said).await?;
    let now = client
        .call(Method::PATCH, &path_of(&g), Some(&json!({ "action": action })))
        .await?;
    out.done(&now, &format!("{}: {}.", clean(text(&now, "goal")), state(&now)));
    Ok(())
}

pub async fn turns_of(client: &mut Client, said: &str, turns: i16, out: Out) -> Result<()> {
    let g = one(client, said).await?;
    let now = client
        .call(Method::PATCH, &path_of(&g), Some(&json!({ "turns": turns })))
        .await?;
    out.done(
        &now,
        &format!("{}: {turns} turns at most.", clean(text(&now, "goal"))),
    );
    Ok(())
}

pub async fn stop(client: &mut Client, said: &str, yes: bool, out: Out) -> Result<()> {
    let g = one(client, said).await?;
    let sure = format!(
        "Give up {}? What is being done for it stops; what is done stays.",
        clean(text(&g, "goal"))
    );
    if !yes && !ask::sure(&sure)? {
        return Ok(());
    }
    let now = client
        .call(Method::PATCH, &path_of(&g), Some(&json!({ "action": "stop" })))
        .await?;
    out.done(&now, "Given up.");
    Ok(())
}

pub async fn remove(client: &mut Client, said: &str, out: Out) -> Result<()> {
    let g = one(client, said).await?;
    let gone = client.delete(&path_of(&g)).await?;
    out.done(&gone, "Removed from the list. Its conversation stays.");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_goal_says_where_it_stands() {
        let g = json!({ "state": "paused", "reason": "turns", "turns": 10, "max_turns": 10 });
        assert_eq!(state(&g), "on hold: its turns are used up");
        assert_eq!(turns(&g), "10/10");
        let g = json!({ "state": "working", "reason": null, "run_status": "waiting_user" });
        assert_eq!(state(&g), "needs your answer: bragnan inbox");
    }
}
