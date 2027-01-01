//! Conversations of the shared spaces, from a terminal (ADR-0271): the same as Shared spaces in the app.

use std::path::PathBuf;

use anyhow::{Context as _, Result, ensure};
use reqwest::Method;
use serde_json::{Value, json};

use crate::show::{answer, clean, short};
use crate::things::{self, Out, pick, rows, tail, text};
use crate::{ask, automations, talk};
use bragnan_paired::http::{Client, part};

/// What is sent to everybody in a space.
pub struct Sent {
    pub words: String,
    pub files: Vec<PathBuf>,
    /// The conversation it goes on with; without one, it begins another.
    pub within: Option<String>,
    pub detach: bool,
}

fn path_of(thread: &Value) -> String {
    format!("/api/v1/threads/{}", part(text(thread, "id")))
}

pub(crate) async fn shared(client: &mut Client) -> Result<Vec<Value>> {
    let me = client.get("/api/v1/me").await?;
    Ok(rows(&me["workspaces"])
        .iter()
        .filter(|w| text(w, "kind") != "personal")
        .cloned()
        .collect())
}

/// The conversations of a space, or of all of them, each with the name of its space.
async fn threads(client: &mut Client, space: Option<&str>) -> Result<Vec<Value>> {
    let mut spaces = shared(client).await?;
    if let Some(said) = space {
        spaces = vec![pick(&spaces, said, "id", "name")?.clone()];
    }
    let mut all = Vec::new();
    for space in spaces {
        let path = format!("/api/v1/workspaces/{}/threads", part(text(&space, "id")));
        let there = client.get(&path).await?;
        all.extend(rows(&there).iter().cloned().map(|mut thread| {
            thread["space"] = space["name"].clone();
            thread
        }));
    }
    all.sort_by(|a, b| text(b, "updated_at").cmp(text(a, "updated_at")));
    Ok(all)
}

async fn one(client: &mut Client, said: &str) -> Result<Value> {
    let all = threads(client, None).await?;
    Ok(pick(&all, said, "id", "title")?.clone())
}

pub async fn list(client: &mut Client, space: Option<&str>, out: Out) -> Result<()> {
    let all = threads(client, space).await?;
    let table = all
        .iter()
        .map(|t| {
            let new = if t["unread"] == true { "new" } else { "" };
            let people: Vec<&str> = rows(&t["people"]).iter().filter_map(Value::as_str).collect();
            vec![
                tail(text(t, "id")),
                things::when(t, "updated_at"),
                short(text(t, "space"), 24),
                short(text(t, "title"), 48),
                short(&people.join(", "), 32),
                new.to_owned(),
            ]
        })
        .collect();
    let none = "No conversation in a shared space yet. `bragnan spaces ask <space> <words>` begins one.";
    let titles = ["ID", "LAST", "SPACE", "CONVERSATION", "PEOPLE", ""];
    out.list(&json!(all), &titles, table, none);
    Ok(())
}

/// Who asked, or the automation that did.
fn asker(said: &Value) -> String {
    match said["automation"].as_str() {
        Some(name) => format!("{}, made by {}", clean(name), clean(text(said, "who"))),
        None => clean(text(said, "who")),
    }
}

/// What stands in the place of an answer that is not there.
fn state(status: &str) -> &'static str {
    match status {
        "queued" => "It has not begun yet.",
        "waiting_user" | "paused" => "It waits for who asked.",
        "failed" => "It could not be answered.",
        "cancelled" => "It was stopped.",
        "succeeded" => "It has no words.",
        _ => "Bragnan is working on it.",
    }
}

pub async fn show(client: &mut Client, said: &str, out: Out) -> Result<()> {
    let thread = one(client, said).await?;
    let page = client.get(&path_of(&thread)).await?;
    // Read up to now, as when the screen shows it.
    let mark = format!("{}/mark", path_of(&thread));
    client.put(&mark, &json!({ "seen": true })).await?;
    if out.json {
        println!("{}", things::json_text(&page));
        return Ok(());
    }
    let locale = talk::language(client).await?;
    println!(
        "{}  {}",
        out.ink.bold(&clean(text(&thread, "title"))),
        out.ink.quiet(&format!(
            "everybody in {} reads it",
            clean(text(&thread, "space"))
        ))
    );
    if page["more"] == true {
        println!("{}", out.ink.quiet("What was said before is in the app."));
    }
    for s in rows(&page["said"]) {
        println!(
            "\n{}  {}",
            out.ink.accent(&asker(s)),
            out.ink.quiet(&things::when(s, "asked_at"))
        );
        println!("{}", clean(text(s, "asked")));
        let files: Vec<String> = rows(&s["files"])
            .iter()
            .filter_map(Value::as_str)
            .map(clean)
            .collect();
        if !files.is_empty() {
            println!("{}", out.ink.quiet(&format!("Files: {}", files.join(", "))));
        }
        match s["answer"].as_str().filter(|a| !a.trim().is_empty()) {
            Some(said) => println!("\n{}", answer(said, &locale, "", out.ink).trim_end()),
            None => println!("\n{}", out.ink.quiet(state(text(s, "status")))),
        }
    }
    Ok(())
}

pub async fn say(client: &mut Client, space: &str, sent: Sent, out: Out) -> Result<u8> {
    let words = talk::whole(&sent.words)?;
    ensure!(!words.is_empty(), "say what you want to ask");
    let spaces = shared(client).await?;
    let space = pick(&spaces, space, "id", "name")?;
    let (id, name) = (text(space, "id"), clean(text(space, "name")));
    let thread = match &sent.within {
        Some(said) => {
            let there = threads(client, Some(id)).await?;
            pick(&there, said, "id", "title")?["id"].clone()
        }
        None => Value::Null,
    };
    let mut attachments = Vec::new();
    for path in &sent.files {
        // The members of the space open what goes with the message: it is kept there.
        let query = format!("&for_message=true&workspace_id={}", part(id));
        let kept = things::send(client, path, None, &query).await?;
        attachments.push(kept["id"].clone());
    }
    let body = json!({
        "text": words, "attachments": attachments, "workspace_id": id, "thread_id": thread, "shared": thread.is_null(),
    });
    let made = client.post("/api/v1/runs", &body).await?;
    let run = made["run"]["id"]
        .as_str()
        .context("the server's answer cannot be read")?
        .to_owned();
    if sent.detach {
        let said = format!(
            "Asked, for everybody in {name}. Its answer: bragnan spaces show {}",
            tail(text(&made["run"], "thread_id"))
        );
        out.done(&made["run"], &said);
        return Ok(0);
    }
    if !out.json {
        eprintln!("{}", out.ink.quiet(&format!("Everybody in {name} reads this.")));
    }
    talk::watched(client, &run, out).await
}

pub async fn rename(client: &mut Client, said: &str, name: &str, out: Out) -> Result<()> {
    let thread = one(client, said).await?;
    let now = client
        .call(Method::PATCH, &path_of(&thread), Some(&json!({ "title": name })))
        .await?;
    out.done(
        &now,
        &format!("Named {}, for everybody.", clean(text(&now, "title"))),
    );
    Ok(())
}

pub async fn tell(client: &mut Client, said: &str, told: bool, out: Out) -> Result<()> {
    let thread = one(client, said).await?;
    let path = format!("{}/mark", path_of(&thread));
    let now = client.put(&path, &json!({ "told": told })).await?;
    out.done(
        &now,
        match told {
            true => "You are told when somebody else is answered in it.",
            false => "You are no longer told of it.",
        },
    );
    Ok(())
}

pub async fn delete(client: &mut Client, said: &str, yes: bool, out: Out) -> Result<()> {
    let thread = one(client, said).await?;
    let sure = format!(
        "Delete “{}” for everybody in {}? What each of you wrote there goes with it, for good.",
        clean(text(&thread, "title")),
        clean(text(&thread, "space"))
    );
    if !yes && !ask::sure(&sure)? {
        return Ok(());
    }
    client.delete(&path_of(&thread)).await?;
    out.done(&json!({ "deleted": thread["id"] }), "Deleted, for everybody.");
    Ok(())
}

/// What is done to an automation of a space: paused for everybody, or told of to the person alone.
pub enum Done {
    Stop,
    Tell(bool),
    /// In their morning brief, always alone, or as the brief says.
    Brief(Option<bool>),
}

/// Those that answer everybody in a space, or what is done to one of them.
/// The spaces a morning brief tells: all of them, none, or those named.
pub async fn for_brief(client: &mut Client, said: &[String]) -> Result<(&'static str, Vec<String>)> {
    match said {
        [one] if one == "all" => Ok(("all", Vec::new())),
        [one] if one == "none" => Ok(("none", Vec::new())),
        names => {
            let spaces = shared(client).await?;
            let mut ids = Vec::new();
            for name in names {
                ids.push(text(pick(&spaces, name.trim(), "id", "name")?, "id").to_owned());
            }
            Ok(("only", ids))
        }
    }
}

pub async fn automations(
    client: &mut Client,
    space: &str,
    done: Option<(&str, Done)>,
    out: Out,
) -> Result<()> {
    let spaces = shared(client).await?;
    let space = pick(&spaces, space, "id", "name")?;
    let path = format!("/api/v1/workspaces/{}/automations", part(text(space, "id")));
    let all = client.get(&path).await?;
    let Some((said, done)) = done else {
        let table = rows(&all)
            .iter()
            .map(|a| {
                vec![
                    tail(text(a, "id")),
                    text(a, "status").to_owned(),
                    short(&automations::when(a), 32),
                    short(text(a, "name"), 40),
                    short(text(a, "who"), 24),
                    if a["told"] == true { "yes" } else { "no" }.to_owned(),
                    match text(a, "in_brief") {
                        "told" => "tells it",
                        "after" => "comes before it",
                        _ => "",
                    }
                    .to_owned(),
                    tail(text(a, "thread_id")),
                ]
            })
            .collect();
        let none = "No automation answers this space yet. In the app, Shared spaces, Automations makes one.";
        let titles = [
            "ID",
            "STATE",
            "WHEN",
            "NAME",
            "MADE BY",
            "TELLS ME",
            "MY BRIEF",
            "ANSWERS IN",
        ];
        out.list(&all, &titles, table, none);
        return Ok(());
    };
    let a = pick(rows(&all), said, "id", "name")?;
    if let Done::Tell(told) = done {
        let at = format!("{path}/{}/told", part(text(a, "id")));
        client.put(&at, &json!({ "told": told })).await?;
        let said = match told {
            true => "You are told of what it answers.",
            false => "You are no longer told of it. The others still are.",
        };
        out.done(&json!({ "id": a["id"], "told": told }), said);
        return Ok(());
    }
    if let Done::Brief(chosen) = done {
        let at = format!("{path}/{}/in-brief", part(text(a, "id")));
        client.put(&at, &json!({ "in_brief": chosen })).await?;
        let said = match chosen {
            Some(true) => "Your morning brief tells what it answers, on the days both come.",
            Some(false) => "It always comes alone.",
            None => "As your morning brief says for your shared spaces: bragnan brief",
        };
        out.done(&json!({ "id": a["id"], "in_brief": chosen }), said);
        return Ok(());
    }
    client
        .post(&format!("{path}/{}/pause", part(text(a, "id"))), &json!({}))
        .await?;
    let said = format!(
        "{} is paused. {} is told, and alone turns it on again.",
        clean(text(a, "name")),
        clean(text(a, "who"))
    );
    out.done(&json!({ "paused": a["id"] }), &said);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_has_no_answer_says_why() {
        assert_eq!(state("queued"), "It has not begun yet.");
        assert_eq!(state("waiting_user"), "It waits for who asked.");
        assert_eq!(state("running"), "Bragnan is working on it.");
    }

    #[test]
    fn an_automation_is_named_before_who_made_it() {
        let said = json!({ "who": "Bob", "automation": "The weather" });
        assert_eq!(asker(&said), "The weather, made by Bob");
        assert_eq!(asker(&json!({ "who": "Bob", "automation": null })), "Bob");
    }
}
