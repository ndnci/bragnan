//! The checks people write themselves, from a terminal (ADR-0212): the same as My Bragnan, Permissions.

use std::path::Path;

use anyhow::{Context, Result, bail};
use reqwest::Method;
use serde_json::{Value, json};

use crate::ask;
use crate::show::{clean, short};
use crate::things::{Out, pick, rows, tail, text};
use bragnan_paired::http::{Client, part};

const PATH: &str = "/api/v1/checks";

fn state(c: &Value) -> String {
    if c["enabled"] != true {
        return "off".into();
    }
    match text(c, "problem") {
        "" => "on".into(),
        "time" => "does not work: it takes too long".into(),
        "memory" => "does not work: it takes too much memory".into(),
        _ => "does not work".into(),
    }
}

/// Before an action, after it, or both.
fn when(c: &Value) -> &'static str {
    match (c["has_before"] == true, c["has_after"] == true) {
        (true, true) => "before and after",
        (false, true) => "after",
        _ => "before",
    }
}

fn on_what(c: &Value) -> String {
    let tools: Vec<&str> = rows(&c["tools"]).iter().filter_map(Value::as_str).collect();
    if tools.is_empty() {
        "every action".into()
    } else {
        tools.join(", ")
    }
}

pub async fn list(client: &mut Client, out: Out) -> Result<()> {
    let all = client.get(PATH).await?;
    let table = rows(&all["checks"])
        .iter()
        .map(|c| {
            vec![
                tail(text(c, "id")),
                clean(text(c, "name")),
                if c["instance"] == true { "everyone" } else { "you" }.into(),
                when(c).into(),
                short(&on_what(c), 40),
                state(c),
            ]
        })
        .collect();
    let none = if all["on"] == true {
        "No check yet. `bragnan checks add <name> <file.js>` adds one."
    } else {
        "Your own checks are off on this instance: an administrator turns them on in Administration, Features."
    };
    out.list(
        &all,
        &["ID", "NAME", "FOR", "RUNS", "ACTIONS", "STATE"],
        table,
        none,
    );
    Ok(())
}

async fn one(client: &mut Client, said: &str) -> Result<Value> {
    let all = client.get(PATH).await?;
    Ok(pick(rows(&all["checks"]), said, "id", "name")?.clone())
}

fn path_of(c: &Value) -> String {
    format!("{PATH}/{}", part(text(c, "id")))
}

pub async fn show(client: &mut Client, said: &str, out: Out) -> Result<()> {
    let c = one(client, said).await?;
    let mut lines = vec![
        format!("{} ({})", clean(text(&c, "name")), state(&c)),
        format!("Runs {} {}", when(&c), on_what(&c)),
    ];
    if let Some(said) = c["problem_said"].as_str() {
        lines.push(format!("What it said: {}", clean(said)));
    }
    lines.push(String::new());
    lines.push(match c["code"].as_str() {
        Some(code) => code.lines().map(clean).collect::<Vec<_>>().join("\n"),
        None => "Its program is for administrators.".into(),
    });
    out.done(&c, &lines.join("\n"));
    Ok(())
}

fn program(file: &Path) -> Result<String> {
    std::fs::read_to_string(file).with_context(|| format!("{} cannot be read", file.display()))
}

pub async fn add(
    client: &mut Client,
    name: &str,
    file: &Path,
    tools: &[String],
    everyone: bool,
    out: Out,
) -> Result<()> {
    let body = json!({ "name": name, "code": program(file)?, "tools": tools, "instance": everyone });
    let made = client.post(PATH, &body).await?;
    out.done(
        &made,
        &format!(
            "Added: {}. It runs {} {}.",
            clean(text(&made, "name")),
            when(&made),
            on_what(&made)
        ),
    );
    Ok(())
}

/// Another program, or other actions: what is not given stays.
pub async fn change(
    client: &mut Client,
    said: &str,
    file: Option<&Path>,
    tools: &[String],
    every: bool,
    out: Out,
) -> Result<()> {
    let c = one(client, said).await?;
    let code = match (file, c["code"].as_str()) {
        (Some(file), _) => program(file)?,
        (None, Some(code)) => code.to_owned(),
        (None, None) => bail!("Only an administrator changes a check that is for everyone."),
    };
    let tools = match (every, tools) {
        (true, _) => json!([]),
        (false, []) => c["tools"].clone(),
        (false, tools) => json!(tools),
    };
    let body = json!({ "name": c["name"], "code": code, "tools": tools, "enabled": c["enabled"] });
    let now = client.call(Method::PUT, &path_of(&c), Some(&body)).await?;
    out.done(
        &now,
        &format!(
            "{}: it runs {} {}.",
            clean(text(&now, "name")),
            when(&now),
            on_what(&now)
        ),
    );
    Ok(())
}

pub async fn turn(client: &mut Client, said: &str, on: bool, out: Out) -> Result<()> {
    let c = one(client, said).await?;
    let path = format!("{}/enabled", path_of(&c));
    let now = client
        .call(Method::PUT, &path, Some(&json!({ "enabled": on })))
        .await?;
    out.done(&now, &format!("{}: {}.", clean(text(&now, "name")), state(&now)));
    Ok(())
}

pub async fn remove(client: &mut Client, said: &str, yes: bool, out: Out) -> Result<()> {
    let c = one(client, said).await?;
    let sure = format!(
        "Remove {}? Bragnan goes on without this check.",
        clean(text(&c, "name"))
    );
    if !yes && !ask::sure(&sure)? {
        return Ok(());
    }
    let gone = client.delete(&path_of(&c)).await?;
    out.done(&gone, "Removed.");
    Ok(())
}

pub async fn attempt(
    client: &mut Client,
    file: &Path,
    tool: &str,
    args: Option<&str>,
    result: Option<&str>,
    out: Out,
) -> Result<()> {
    let args: Value = match args {
        Some(text) => serde_json::from_str(text)
            .context("--args is a JSON object, such as '{\"to\":[\"a@example.org\"]}'")?,
        None => json!({}),
    };
    let body =
        json!({ "code": program(file)?, "tool": tool, "args": args, "result": result.unwrap_or_default() });
    let tried = client.post(&format!("{PATH}/try"), &body).await?;
    out.done(&tried, &said(&tried, result.is_some()));
    Ok(())
}

fn said(t: &Value, with_result: bool) -> String {
    let mut lines: Vec<String> = rows(&t["logs"])
        .iter()
        .filter_map(Value::as_str)
        .map(|l| format!("  {}", clean(l)))
        .collect();
    let why = match text(t, "why") {
        "" => String::new(),
        why => format!(": {}", clean(why)),
    };
    if let Some(p) = t["problem"].as_object() {
        let said = p.get("said").and_then(Value::as_str).unwrap_or_default();
        lines.push(format!("It does not work: {}", clean(said)));
        lines.push("In a request, you would be asked each time.".into());
        return lines.join("\n");
    }
    match text(t, "verdict") {
        "pass" => lines.push("It lets the action go on; the other rules still hold.".into()),
        "ask" => lines.push(format!("You would be asked{why}")),
        "refuse" => lines.push(format!("It refuses the action{why}")),
        _ => {}
    }
    if with_result && let Some(result) = t["result"].as_str() {
        lines.push(format!("Bragnan would get: {}", clean(result)));
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_check_says_what_it_does() {
        let c = json!({ "enabled": true, "problem": "time", "has_before": true, "has_after": false, "tools": [] });
        assert_eq!(state(&c), "does not work: it takes too long");
        assert_eq!(when(&c), "before");
        assert_eq!(on_what(&c), "every action");
        let c = json!({ "enabled": false, "problem": "time", "tools": ["mail_send", "run_code"] });
        assert_eq!(state(&c), "off");
        assert_eq!(on_what(&c), "mail_send, run_code");
    }

    #[test]
    fn a_try_says_what_would_happen() {
        let t = json!({ "verdict": "refuse", "why": "Not ours.", "logs": ["hello"], "result": null });
        assert_eq!(said(&t, false), "  hello\nIt refuses the action: Not ours.");
        let t = json!({ "verdict": null, "why": "", "logs": [], "result": "[number]" });
        assert_eq!(said(&t, true), "Bragnan would get: [number]");
        let t = json!({ "verdict": null, "logs": [], "problem": { "kind": "time", "said": "too long" } });
        assert!(said(&t, false).starts_with("It does not work: too long"));
    }
}
