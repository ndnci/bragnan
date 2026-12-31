//! What the assistant works with, one command each: requests, the inbox, memory, files, tasks.

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context as _, Result, bail, ensure};
use futures_util::StreamExt as _;
use reqwest::Method;
use serde_json::{Value, json};

use crate::run::{decide_all, listed};
use crate::show::{Ink, clean, columns, short, size};
use crate::{ask, proposals};
use bragnan_paired::http::{Client, Refused, part};
use bragnan_paired::store;

/// How commands print.
#[derive(Clone, Copy)]
pub struct Out {
    pub json: bool,
    pub ink: Ink,
}

/// JSON for a script, safe to read on a terminal too: what drives one is written as an escape.
pub fn json_text(value: &Value) -> String {
    let mut out = String::new();
    for c in serde_json::to_string_pretty(value).unwrap_or_default().chars() {
        if c != '\n' && clean(&c.to_string()).is_empty() {
            out.push_str(&format!("\\u{:04x}", u32::from(c)));
        } else {
            out.push(c);
        }
    }
    out
}

impl Out {
    /// Rows under their titles, or all that the instance answered.
    pub fn list(self, all: &Value, titles: &[&str], rows: Vec<Vec<String>>, none: &str) {
        if self.json {
            println!("{}", json_text(all));
        } else if rows.is_empty() {
            eprintln!("{none}");
        } else {
            let mut table = vec![titles.iter().map(|&t| t.to_owned()).collect()];
            table.extend(rows);
            print!("{}", columns(&table, self.ink));
        }
    }

    pub fn done(self, all: &Value, said: &str) {
        if self.json {
            println!("{}", json_text(all));
        } else {
            eprintln!("{said}");
        }
    }
}

pub fn rows(value: &Value) -> &[Value] {
    value.as_array().map_or(&[], Vec::as_slice)
}

pub fn text<'a>(value: &'a Value, name: &str) -> &'a str {
    value[name].as_str().unwrap_or_default()
}

/// The end of an id, which is what differs between two made the same day.
pub fn tail(id: &str) -> String {
    clean(id.get(id.len().saturating_sub(8)..).unwrap_or(id))
}

/// A day and an hour, as the instance wrote them.
pub fn when(value: &Value, name: &str) -> String {
    clean(text(value, name))
        .chars()
        .take(16)
        .collect::<String>()
        .replace('T', " ")
}

/// The one a person means: its id, the end of its id, its name, or a part of its name only one has.
pub fn pick<'a>(among: &'a [Value], said: &str, id: &str, name: &str) -> Result<&'a Value> {
    let said = said.trim();
    ensure!(!said.is_empty(), "say which one");
    let low = said.to_lowercase();
    let tests: [&dyn Fn(&Value) -> bool; 5] = [
        &|v| text(v, id) == low,
        &|v| low.len() == 8 && text(v, id).ends_with(&low),
        &|v| text(v, name) == said,
        // The whole name before a part of another one, however its capitals are typed.
        &|v| text(v, name).to_lowercase() == low,
        &|v| text(v, name).to_lowercase().contains(&low),
    ];
    for test in tests {
        let found: Vec<&Value> = among.iter().filter(|v| test(v)).collect();
        match found.as_slice() {
            [] => {}
            [one] => return Ok(one),
            several => {
                let list: String = several
                    .iter()
                    .take(10)
                    .map(|v| format!("\n  {}  {}", clean(text(v, id)), short(text(v, name), 80)))
                    .collect();
                bail!(
                    "{} match “{}”: give the id of one{list}",
                    several.len(),
                    clean(said)
                );
            }
        }
    }
    bail!("nothing here is “{}”", clean(said))
}

// ── Requests ────────────────────────────────────────────────────────────────

pub async fn requests(client: &mut Client, search: Option<&str>, limit: u32, out: Out) -> Result<()> {
    let search = search.map(|q| format!("&q={}", part(q))).unwrap_or_default();
    let all = client
        .get(&format!("/api/v1/runs/recent?limit={limit}{search}"))
        .await?;
    let table = rows(&all)
        .iter()
        .map(|r| {
            vec![
                tail(text(r, "run_id")),
                when(r, "created_at"),
                clean(text(r, "status")).replace('_', " "),
                short(text(r, "question"), 60),
                short(text(r, "context_title"), 30),
            ]
        })
        .collect();
    out.list(
        &all,
        &["ID", "WHEN", "STATE", "REQUEST", "TOPIC"],
        table,
        "No request yet.",
    );
    Ok(())
}

/// How every topic is sorted: the latest, the most, or by name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum TopicSort {
    LastAsked,
    FirstAsked,
    Title,
    Requests,
    Tokens,
    Cost,
}

pub async fn topics_asked(
    client: &mut Client,
    words: &str,
    sort: TopicSort,
    reverse: bool,
    limit: u32,
    out: Out,
) -> Result<()> {
    let by = match sort {
        TopicSort::LastAsked => "last_asked",
        TopicSort::FirstAsked => "first_asked",
        TopicSort::Title => "title",
        TopicSort::Requests => "requests",
        TopicSort::Tokens => "tokens",
        TopicSort::Cost => "cost",
    };
    let ascending = (sort == TopicSort::Title) != reverse;
    let q = if words.is_empty() {
        String::new()
    } else {
        format!("&q={}", part(words))
    };
    let all = client
        .get(&format!(
            "/api/v1/runs/topics?sort={by}&ascending={ascending}&limit={limit}{q}"
        ))
        .await?;
    let table: Vec<_> = rows(&all["topics"])
        .iter()
        .map(|t| {
            vec![
                tail(text(t, "run_id")),
                when(t, "asked_at"),
                clean(text(t, "state")),
                t["requests"].to_string(),
                t["tokens"].to_string(),
                format!("{:.4}", t["cost_micros"].as_f64().unwrap_or_default() / 1e6),
                short(text(t, "title"), 40),
                short(text(t, "question"), 50),
            ]
        })
        .collect();
    let (shown, total) = (table.len(), all["total"].as_u64().unwrap_or_default());
    out.list(
        &all,
        &[
            "ID",
            "LAST",
            "STATE",
            "REQUESTS",
            "TOKENS",
            "COST",
            "TOPIC",
            "LAST REQUEST",
        ],
        table,
        "No topic.",
    );
    if !out.json && (shown as u64) < total {
        eprintln!("{shown} of {total}. More: --limit, or words to look for.");
    }
    Ok(())
}

pub async fn search_requests(client: &mut Client, words: &str, limit: u32, out: Out) -> Result<()> {
    let found = client
        .get(&format!("/api/v1/runs/search?q={}&limit={limit}", part(words)))
        .await?;
    let table = rows(&found)
        .iter()
        .map(|r| {
            vec![
                tail(text(r, "run_id")),
                when(r, "created_at"),
                short(text(r, "question"), 45),
                short(text(r, "excerpt"), 60),
            ]
        })
        .collect();
    out.list(
        &found,
        &["ID", "WHEN", "REQUEST", "WHERE IT IS SAID"],
        table,
        "No request has all these words.",
    );
    Ok(())
}

/// Asks the assistant to look for a request, or for anything there is in Bragnan; its own answer is the list.
pub async fn find_requests(client: &mut Client, said: &str, everywhere: bool) -> Result<String> {
    let made = client
        .call(
            Method::POST,
            "/api/v1/runs/find",
            Some(&json!({ "question": said, "everywhere": everywhere })),
        )
        .await?;
    Ok(text(&made["run"], "id").to_owned())
}

/// The id of a request someone names; the last one when they name none.
pub async fn request(client: &mut Client, said: Option<&str>) -> Result<String> {
    if let Some(id) = said.filter(|s| s.len() == 36) {
        return Ok(id.to_owned());
    }
    let recent = client.get("/api/v1/runs/recent?limit=100").await?;
    let one = match said {
        Some(said) => pick(rows(&recent), said, "run_id", "question")?,
        None => rows(&recent).first().context("no request yet")?,
    };
    Ok(text(one, "run_id").to_owned())
}

/// Makes a link that shows a copy of an answer to anyone who has it.
pub async fn share(client: &mut Client, said: Option<&str>, whole: bool, days: u32, out: Out) -> Result<()> {
    let run = request(client, said).await?;
    let made = client
        .call(
            Method::POST,
            &format!("/api/v1/runs/{}/links", part(&run)),
            Some(&json!({ "whole": whole, "expires_in_hours": days * 24 })),
        )
        .await?;
    let what = if whole { "this conversation" } else { "this answer" };
    out.done(
        &made,
        &format!(
            "{}\nAnyone who has this link reads a copy of {what} for {days} days. It is not shown again.",
            clean(text(&made, "url"))
        ),
    );
    Ok(())
}

/// The links that show an answer, or a stop for one of them.
pub async fn shared(client: &mut Client, stop: Option<&str>, out: Out) -> Result<()> {
    let all = client.get("/api/v1/me/answer-links").await?;
    if let Some(said) = stop {
        let one = pick(rows(&all), said, "id", "title")?;
        client
            .call(
                Method::DELETE,
                &format!("/api/v1/me/answer-links/{}", part(text(one, "id"))),
                None,
            )
            .await?;
        out.done(one, &format!("Stopped: {}", short(text(one, "title"), 60)));
        return Ok(());
    }
    let table = rows(&all)
        .iter()
        .map(|l| {
            vec![
                tail(text(l, "id")),
                when(l, "created_at"),
                when(l, "expires_at"),
                l["exchanges"].to_string(),
                l["opened"].to_string(),
                short(text(l, "title"), 50),
            ]
        })
        .collect();
    out.list(
        &all,
        &["ID", "MADE", "UNTIL", "ANSWERS", "OPENED", "WHAT"],
        table,
        "No link to an answer.",
    );
    Ok(())
}

/// Where a request looked, the pages it opened first (ADR-0235).
pub async fn sources(client: &mut Client, said: Option<&str>, out: Out) -> Result<()> {
    let run = request(client, said).await?;
    let all = client
        .get(&format!("/api/v1/runs/{}/sources", part(&run)))
        .await?;
    let table: Vec<_> = rows(&all)
        .iter()
        .map(|s| {
            let read = if s["read"] == true { "opened" } else { "found" };
            vec![
                read.to_owned(),
                short(text(s, "title"), 60),
                clean(text(s, "url")),
            ]
        })
        .collect();
    out.list(
        &all,
        &["HOW", "TITLE", "ADDRESS"],
        table,
        "This request looked at no page.",
    );
    Ok(())
}

/// Every helper of a request, those at work first, or a stop for one of them.
pub async fn helpers(client: &mut Client, said: Option<&str>, stop: Option<u32>, out: Out) -> Result<()> {
    let run = request(client, said).await?;
    let path = format!("/api/v1/runs/{}/helpers", part(&run));
    if let Some(number) = stop {
        let mut offset = 0;
        loop {
            let page = client.get(&format!("{path}?limit=200&offset={offset}")).await?;
            let there = rows(&page["helpers"]);
            if let Some(one) = there.iter().find(|h| h["number"] == number) {
                return act(client, text(one, "id"), "cancel", out).await;
            }
            ensure!(there.len() == 200, "this request has no helper {number}");
            offset += 200;
        }
    }
    let all = client.get(&format!("{path}?limit=200")).await?;
    let table: Vec<_> = rows(&all["helpers"])
        .iter()
        .map(|h| {
            vec![
                h["number"].to_string(),
                clean(text(h, "status")).replace('_', " "),
                short(text(h, "goal"), 50),
                clean(text(h, "tool")),
                h["actions"].to_string(),
                h["tokens"].to_string(),
                format!("{:.4}", h["cost_micros"].as_f64().unwrap_or_default() / 1e6),
                format!("{} s", h["elapsed_ms"].as_i64().unwrap_or_default() / 1000),
            ]
        })
        .collect();
    let (shown, total) = (table.len(), all["found"].as_u64().unwrap_or_default());
    out.list(
        &all,
        &[
            "NUMBER", "STATE", "ASKED", "DOING", "ACTIONS", "TOKENS", "COST", "TIME",
        ],
        table,
        "No helper was needed for this request.",
    );
    if !out.json && (shown as u64) < total {
        eprintln!("{shown} of {total}: those at work first.");
    }
    Ok(())
}

pub async fn act(client: &mut Client, id: &str, what: &str, out: Out) -> Result<()> {
    let run = client
        .call(Method::POST, &format!("/api/v1/runs/{}/{what}", part(id)), None)
        .await?;
    let state = clean(text(&run, "status")).replace('_', " ");
    let state = match what {
        "cancel" if run["cancel_requested"] == true && state != "cancelled" => {
            "it stops at its next step".into()
        }
        "pause" if state != "paused" => "it pauses at its next step".into(),
        _ => state,
    };
    out.done(&run, &format!("Request {}: {state}", tail(id)));
    Ok(())
}

/// Accepts beforehand what the assistant does in the conversation of a request, or not any more.
pub async fn accept_all(client: &mut Client, id: &str, on: bool) -> Result<()> {
    client
        .call(
            Method::PUT,
            &format!("/api/v1/runs/{}/accept-all", part(id)),
            Some(&json!({ "accept_all": on })),
        )
        .await?;
    Ok(())
}

/// Asks a request at work for a quick answer, or not any more. `false`: it is over.
pub async fn fast(client: &mut Client, id: &str, on: bool) -> Result<bool> {
    let path = format!("/api/v1/runs/{}", part(id));
    let run = client.get(&path).await?;
    if ["succeeded", "failed", "cancelled"].contains(&text(&run, "status")) {
        return Ok(false);
    }
    client
        .call(
            Method::PATCH,
            &format!("{path}/limits"),
            Some(&json!({ "fast": on })),
        )
        .await?;
    Ok(true)
}

/// Marks a request in progress as urgent, or not any more.
pub async fn urgent(client: &mut Client, said: &str, urgent: bool, out: Out) -> Result<()> {
    let id = request(client, Some(said)).await?;
    let run = client
        .call(
            Method::PUT,
            &format!("/api/v1/runs/{}/urgent", part(&id)),
            Some(&json!({ "urgent": urgent })),
        )
        .await?;
    let words = if urgent {
        "goes first. Your other requests go on by themselves after it"
    } else {
        "is not urgent any more. The others go on"
    };
    out.done(&run, &format!("Request {} {words}.", tail(&id)));
    Ok(())
}

/// Launches a request again: the same one, with what it had found, when it failed or was stopped; from the beginning
/// when it was answered, or with `anew`. The request to follow: a new one when it is from the beginning.
pub async fn retry(client: &mut Client, id: &str, anew: bool) -> Result<String> {
    let path = format!("/api/v1/runs/{}", part(id));
    let anew = anew || text(&client.get(&path).await?, "status") == "succeeded";
    let run = client
        .call(
            Method::POST,
            &format!("{path}/retry"),
            Some(&json!({ "anew": anew })),
        )
        .await?;
    Ok(text(&run, "id").to_owned())
}

/// Deletes a request with its answer, once the person has read which one it is.
pub async fn delete_request(client: &mut Client, said: &str, yes: bool, out: Out) -> Result<()> {
    let id = request(client, Some(said)).await?;
    let path = format!("/api/v1/runs/{}", part(&id));
    let what = short(text(&client.get(&path).await?, "question"), 100);
    if !yes && !ask::sure(&format!("Delete “{what}” and its answer for good?"))? {
        return Ok(());
    }
    let gone = client.call(Method::DELETE, &path, None).await?;
    out.done(&gone, "Deleted.");
    Ok(())
}

// ── The server ──────────────────────────────────────────────────────────────

/// `1.5 GB`, as people say a memory.
fn gigabytes(bytes: &Value) -> String {
    format!(
        "{:.1} GB",
        bytes.as_f64().unwrap_or_default() / f64::from(1 << 30)
    )
}

pub async fn server_work(client: &mut Client, stop: Option<&str>, late: bool, out: Out) -> Result<()> {
    let all = client.get("/api/v1/admin/work").await?;
    if let Some(said) = stop {
        let one = pick(rows(&all["work"]), said, "id", "kind")?;
        let (source, id, kind) = (text(one, "source"), text(one, "id"), clean(text(one, "kind")));
        let path = format!("/api/v1/admin/work/{}/{}/stop", part(source), part(id));
        let now = client.call(Method::POST, &path, None).await?;
        out.done(&now, &format!("Stopped: {kind} {}", tail(id)));
        return Ok(());
    }
    let used = client.get("/api/v1/admin/server/use").await?;
    if out.json {
        println!("{}", json_text(&json!({ "use": used, "work": all })));
        return Ok(());
    }
    println!(
        "Processor {:.0} %, memory {} of {}, disk {} of {}",
        used["cpu_percent"].as_f64().unwrap_or_default(),
        gigabytes(&used["memory_bytes"]),
        gigabytes(&used["memory_total_bytes"]),
        gigabytes(&used["disk_bytes"]),
        gigabytes(&used["disk_total_bytes"]),
    );
    // A server older than this terminal does not know it.
    if let Ok(disk) = client.get("/api/v1/admin/server/disk").await {
        let parts: Vec<String> = rows(&disk["parts"])
            .iter()
            .map(|p| format!("{} {}", clean(text(p, "kind")), gigabytes(&p["bytes"])))
            .collect();
        if !parts.is_empty() {
            println!("On the disk: {}", parts.join(", "));
        }
        if let Some(days) = disk["full_in_days"].as_i64() {
            println!("At this pace, the disk is full in about {days} days");
        }
    }
    let table = rows(&all["work"])
        .iter()
        .filter(|w| !late || w["late"] == true)
        .map(|w| {
            vec![
                tail(text(w, "id")),
                clean(text(w, "kind")),
                clean(w["person"].as_str().unwrap_or("the server")),
                clean(text(w, "state")),
                when(w, "since"),
                if w["late"] == true { "late" } else { "" }.to_owned(),
            ]
        })
        .collect();
    out.list(
        &all["work"],
        &["ID", "WHAT", "FOR", "STATE", "SINCE", ""],
        table,
        "Nothing is under way.",
    );
    Ok(())
}

// ── Inbox ───────────────────────────────────────────────────────────────────

pub async fn inbox(client: &mut Client, answer: bool, out: Out) -> Result<()> {
    let waiting = client.get("/api/v1/approvals").await?;
    if answer {
        decide_all(client, listed(&waiting, None), out.ink).await?;
        return proposals::answer(client, out.ink).await;
    }
    let asked = client.get(proposals::ASKED).await?;
    let news = client.get("/api/v1/notifications?unread=true&limit=50").await?;
    if out.json {
        println!(
            "{}",
            json_text(&json!({ "approvals": waiting, "proposals": asked, "notifications": news["items"] }))
        );
        return Ok(());
    }
    let table = |rows: Vec<Vec<String>>, none| out.list(&Value::Null, &["ID", "WHEN", "WHAT"], rows, none);
    let row = |r: &Value| {
        vec![
            tail(text(r, "id")),
            when(r, "created_at"),
            short(text(r, "title"), 90),
        ]
    };
    println!("{}", out.ink.bold("Waiting for your answer"));
    table(rows(&waiting).iter().map(row).collect(), "Nothing.");
    if !rows(&asked).is_empty() {
        println!("\n{}", out.ink.bold("Asked by people"));
        let row = |p: &Value| {
            let what = format!("{}: {}", text(p, "user_name"), text(p, "name"));
            vec![tail(text(p, "id")), when(p, "created_at"), short(&what, 90)]
        };
        table(rows(&asked).iter().map(row).collect(), "Nothing.");
    }
    if (!rows(&waiting).is_empty() || !rows(&asked).is_empty()) && ask::someone() {
        eprintln!("{}", out.ink.quiet("To answer them: bragnan inbox --answer"));
    }
    println!("\n{}", out.ink.bold("Not read yet"));
    table(rows(&news["items"]).iter().map(row).collect(), "Nothing.");
    Ok(())
}

// ── Memory ──────────────────────────────────────────────────────────────────

pub async fn memory_search(client: &mut Client, query: &str, out: Out) -> Result<()> {
    let found = client
        .post("/api/v1/memory/search", &json!({ "query": query }))
        .await?;
    let table = rows(&found["hits"])
        .iter()
        .map(|h| {
            vec![
                tail(text(h, "id")),
                clean(text(h, "kind")),
                short(text(h, "content"), 110),
            ]
        })
        .collect();
    out.list(&found, &["ID", "KIND", "WHAT"], table, "Nothing about this.");
    Ok(())
}

pub async fn memory_list(client: &mut Client, limit: u32, out: Out) -> Result<()> {
    let all = client.get(&format!("/api/v1/memory/items?limit={limit}")).await?;
    let table = rows(&all)
        .iter()
        .map(|m| {
            vec![
                tail(text(m, "id")),
                clean(text(m, "layer")),
                short(text(m, "content"), 110),
            ]
        })
        .collect();
    out.list(&all, &["ID", "KIND", "WHAT"], table, "Nothing is remembered yet.");
    Ok(())
}

pub async fn remember(client: &mut Client, content: &str, out: Out) -> Result<()> {
    let kept = client
        .post("/api/v1/memory/items", &json!({ "content": content }))
        .await?;
    out.done(&kept, "Remembered.");
    Ok(())
}

pub async fn forget(client: &mut Client, said: &str, yes: bool, out: Out) -> Result<()> {
    let all = client.get("/api/v1/memory/items?limit=200").await?;
    let one = pick(rows(&all), said, "id", "content")?;
    let what = short(text(one, "content"), 100);
    if !yes && !ask::sure(&format!("Forget “{what}” for good?"))? {
        return Ok(());
    }
    let gone = client
        .call(
            Method::DELETE,
            &format!("/api/v1/memory/items/{}", part(text(one, "id"))),
            None,
        )
        .await?;
    out.done(&gone, "Forgotten.");
    Ok(())
}

/// What is proposed for the memory: each proposal with its memories under it.
pub async fn tidy(client: &mut Client, out: Out) -> Result<()> {
    let all = client.get("/api/v1/memory/tidy").await?;
    let mut table = Vec::new();
    for p in rows(&all["proposals"]) {
        let what = match (text(p, "kind"), text(p, "status")) {
            ("merge", "done") => "put together",
            ("merge", _) => "say the same",
            (_, _) if text(p, "why") == "past" => "is over",
            _ => "never served",
        };
        for (n, m) in rows(&p["memories"]).iter().enumerate() {
            let first = n == 0;
            table.push(vec![
                if first { tail(text(p, "id")) } else { String::new() },
                if first { what.to_owned() } else { String::new() },
                short(text(m, "content"), 100),
            ]);
        }
        if let Some(one) = p["content"].as_str() {
            table.push(vec![String::new(), "as one".to_owned(), short(one, 100)]);
        }
    }
    let none = "Nothing to tidy. `bragnan memory tidy now` looks again.";
    out.list(&all, &["ID", "WHY", "MEMORIES"], table, none);
    Ok(())
}

pub async fn tidy_now(client: &mut Client, out: Out) -> Result<()> {
    let asked = client.post("/api/v1/memory/tidy", &json!({})).await?;
    out.done(
        &asked,
        "It looks over your memory now. What it finds will be here, and in your inbox.",
    );
    Ok(())
}

async fn tidied(client: &mut Client, said: &str) -> Result<String> {
    let all = client.get("/api/v1/memory/tidy").await?;
    Ok(text(pick(rows(&all["proposals"]), said, "id", "content")?, "id").to_owned())
}

pub async fn tidy_answer(
    client: &mut Client,
    said: &str,
    accept: bool,
    words: Option<&str>,
    out: Out,
) -> Result<()> {
    let id = tidied(client, said).await?;
    let done = client
        .post(
            &format!("/api/v1/memory/tidy/{}", part(&id)),
            &json!({ "accept": accept, "content": words }),
        )
        .await?;
    out.done(&done, if accept { "Done." } else { "Left as they are." });
    Ok(())
}

pub async fn tidy_undo(client: &mut Client, said: &str, out: Out) -> Result<()> {
    let id = tidied(client, said).await?;
    let done = client
        .post(&format!("/api/v1/memory/tidy/{}/undo", part(&id)), &json!({}))
        .await?;
    out.done(&done, "Taken apart again.");
    Ok(())
}

/// What was found in what the person wrote (ADR-0256).
pub async fn found(client: &mut Client, out: Out) -> Result<()> {
    let all = client.get("/api/v1/memory/finds").await?;
    let mut table = Vec::new();
    for f in rows(&all["finds"]) {
        let state = if text(f, "status") == "kept" {
            "remembered"
        } else {
            "waits for you"
        };
        table.push(vec![
            tail(text(f, "id")),
            state.to_owned(),
            short(text(f, "content"), 100),
            short(text(f, "quote"), 80),
        ]);
    }
    let none = "Nothing was found. `bragnan memory found now` reads what you wrote since the last time.";
    out.list(&all, &["ID", "STATE", "MEMORY", "YOU WROTE"], table, none);
    Ok(())
}

pub async fn found_now(client: &mut Client, out: Out) -> Result<()> {
    let asked = client.post("/api/v1/memory/finds", &json!({})).await?;
    out.done(
        &asked,
        "It reads what you wrote since the last time. What it finds will be here, and in your inbox.",
    );
    Ok(())
}

async fn found_id(client: &mut Client, said: &str) -> Result<String> {
    let all = client.get("/api/v1/memory/finds").await?;
    Ok(text(pick(rows(&all["finds"]), said, "id", "content")?, "id").to_owned())
}

pub async fn found_answer(
    client: &mut Client,
    said: &str,
    accept: bool,
    words: Option<&str>,
    out: Out,
) -> Result<()> {
    let id = found_id(client, said).await?;
    let done = client
        .post(
            &format!("/api/v1/memory/finds/{}", part(&id)),
            &json!({ "accept": accept, "content": words }),
        )
        .await?;
    out.done(&done, if accept { "Remembered." } else { "Not remembered." });
    Ok(())
}

pub async fn found_undo(client: &mut Client, said: &str, out: Out) -> Result<()> {
    let id = found_id(client, said).await?;
    let done = client
        .post(&format!("/api/v1/memory/finds/{}/undo", part(&id)), &json!({}))
        .await?;
    out.done(&done, "Taken back: it is not remembered any more.");
    Ok(())
}

/// How a folder kept in the memory is, in a few words.
fn folder_state(f: &Value) -> &'static str {
    match (f["stopped"] == true, f["error"].as_str()) {
        (true, _) => "given up",
        (_, Some("needs_sign_in")) => "sign in to its drive again",
        (_, Some("not_found")) => "not found",
        (_, Some("forgetting")) => "waits: nothing is remembered for now",
        (_, Some(_)) => "tried again later",
        (_, None) if f["seen_at"].is_null() || f["waiting"].as_i64().unwrap_or(0) > 0 => "being read",
        _ => "up to date",
    }
}

pub async fn kept_folders(client: &mut Client, out: Out) -> Result<()> {
    let all = client.get("/api/v1/memory/folders").await?;
    let table = rows(&all["folders"])
        .iter()
        .map(|f| {
            vec![
                tail(text(f, "id")),
                short(text(f, "name"), 60),
                short(text(f, "drive"), 40),
                f["documents"].as_i64().unwrap_or(0).to_string(),
                folder_state(f).to_owned(),
            ]
        })
        .collect();
    let none = "No folder is kept. `bragnan memory folders add <drive> <folder>` keeps one.";
    out.list(
        &all,
        &["ID", "FOLDER", "DRIVE", "DOCUMENTS", "STATE"],
        table,
        none,
    );
    Ok(())
}

pub async fn keep_folder(client: &mut Client, drive: &str, path: Option<&str>, out: Out) -> Result<()> {
    let all = client.get("/api/v1/drives").await?;
    let drive = text(pick(rows(&all["drives"]), drive, "id", "label")?, "id").to_owned();
    let mut at = String::new();
    for name in path
        .unwrap_or_default()
        .split('/')
        .map(str::trim)
        .filter(|n| !n.is_empty())
    {
        let here = client
            .get(&format!(
                "/api/v1/drives/{}/items?folder={}",
                part(&drive),
                part(&at)
            ))
            .await?;
        at = rows(&here["entries"])
            .iter()
            .find(|e| e["folder"] == true && text(e, "name").eq_ignore_ascii_case(name))
            .map(|e| text(e, "id").to_owned())
            .with_context(|| format!("no folder is called “{name}” there"))?;
    }
    let kept = client
        .post(
            "/api/v1/memory/folders",
            &json!({ "drive_id": drive, "folder": at }),
        )
        .await?;
    out.done(&kept, "Its documents will be in the memory in a few minutes.");
    Ok(())
}

pub async fn check_folder(client: &mut Client, said: &str, out: Out) -> Result<()> {
    let all = client.get("/api/v1/memory/folders").await?;
    let id = text(pick(rows(&all["folders"]), said, "id", "name")?, "id").to_owned();
    let folder = client
        .post(&format!("/api/v1/memory/folders/{}/check", part(&id)), &json!({}))
        .await?;
    out.done(&folder, "Bragnan is looking at it now.");
    Ok(())
}

pub async fn remove_folder(client: &mut Client, said: &str, forget: bool, yes: bool, out: Out) -> Result<()> {
    let all = client.get("/api/v1/memory/folders").await?;
    let one = pick(rows(&all["folders"]), said, "id", "name")?;
    let name = short(text(one, "name"), 100);
    let what = if forget {
        format!("No longer keep “{name}”, and forget its documents for good?")
    } else {
        format!("No longer keep “{name}” up to date? Its documents stay.")
    };
    if !yes && !ask::sure(&what)? {
        return Ok(());
    }
    let gone = client
        .call(
            Method::DELETE,
            &format!("/api/v1/memory/folders/{}?forget={forget}", part(text(one, "id"))),
            None,
        )
        .await?;
    out.done(&gone, "No longer kept.");
    Ok(())
}

// ── Files ───────────────────────────────────────────────────────────────────

/// The folder a path such as `Work/2027` names; none for the top.
async fn folder(client: &mut Client, path: Option<&str>) -> Result<Option<String>> {
    let mut at: Option<String> = None;
    for name in path
        .unwrap_or_default()
        .split('/')
        .map(str::trim)
        .filter(|n| !n.is_empty())
    {
        let query = at
            .as_deref()
            .map(|id| format!("?folder_id={}", part(id)))
            .unwrap_or_default();
        let here = client.get(&format!("/api/v1/files{query}")).await?;
        let next = pick(rows(&here["folders"]), name, "id", "name").context("no such folder")?;
        at = Some(text(next, "id").to_owned());
    }
    Ok(at)
}

pub async fn files(
    client: &mut Client,
    path: Option<&str>,
    search: Option<&str>,
    trash: bool,
    out: Out,
) -> Result<()> {
    let mut query = vec![format!("trash={trash}")];
    if let Some(q) = search {
        query.push(format!("q={}", part(q)));
    }
    if let Some(id) = folder(client, path).await? {
        query.push(format!("folder_id={}", part(&id)));
    }
    let all = client.get(&format!("/api/v1/files?{}", query.join("&"))).await?;
    let mut table: Vec<Vec<String>> = rows(&all["folders"])
        .iter()
        .map(|f| {
            vec![
                tail(text(f, "id")),
                String::new(),
                when(f, "created_at"),
                short(text(f, "name"), 90) + "/",
            ]
        })
        .collect();
    table.extend(rows(&all["files"]).iter().map(|f| {
        vec![
            tail(text(f, "id")),
            size(f["size"].as_i64().unwrap_or(0)),
            when(f, "updated_at"),
            short(text(f, "name"), 90),
        ]
    }));
    out.list(&all, &["ID", "SIZE", "CHANGED", "NAME"], table, "No file here.");
    Ok(())
}

/// A file by its id, the end of its id in the top folder, or its name anywhere.
pub async fn file(client: &mut Client, said: &str) -> Result<Value> {
    if said.len() == 36 && said.bytes().filter(|&b| b == b'-').count() == 4 {
        return client.get(&format!("/api/v1/files/{}", part(said))).await;
    }
    let named = client.get(&format!("/api/v1/files?q={}", part(said))).await?;
    if let Ok(one) = pick(rows(&named["files"]), said, "id", "name") {
        return Ok(one.clone());
    }
    let mut among = rows(&named["files"]).to_vec();
    among.extend_from_slice(rows(&client.get("/api/v1/files").await?["files"]));
    pick(&among, said, "id", "name").cloned()
}

/// Sends a file of this computer.
pub async fn send(client: &mut Client, from: &Path, name: Option<&str>, query: &str) -> Result<Value> {
    let name = match name {
        Some(name) => name,
        None => from
            .file_name()
            .and_then(|n| n.to_str())
            .context("this file has no name")?,
    };
    let bytes = tokio::fs::File::open(from)
        .await
        .with_context(|| from.display().to_string())?;
    ensure!(
        !bytes.metadata().await?.is_dir(),
        "{} is a folder",
        from.display()
    );
    let path = format!("/api/v1/files/upload?name={}{query}", part(name));
    let answer = client
        .request(Method::POST, &path)
        .await?
        .header("content-type", "application/octet-stream")
        .body(bytes)
        .send()
        .await
        .context("the file could not be sent")?;
    Ok(client.checked(answer).await?.json().await?)
}

pub async fn put(client: &mut Client, from: &[PathBuf], to: Option<&str>, out: Out) -> Result<()> {
    let folder = folder(client, to).await?;
    let query = folder
        .map(|id| format!("&folder_id={}", part(&id)))
        .unwrap_or_default();
    for path in from {
        let kept = send(client, path, None, &query).await?;
        out.done(
            &kept,
            &format!("{}  {}", tail(text(&kept, "id")), clean(text(&kept, "name"))),
        );
    }
    Ok(())
}

/// Writes a file of the instance here, piece by piece.
async fn fetch(client: &mut Client, file: &Value, to: &mut dyn std::io::Write) -> Result<()> {
    let path = format!("/api/v1/files/{}/content?download=true", part(text(file, "id")));
    let answer = client.request(Method::GET, &path).await?.send().await?;
    let answer = client.checked(answer).await?;
    let mut body = answer.bytes_stream();
    while let Some(piece) = body.next().await {
        to.write_all(&piece.context("the file stopped coming")?)?;
    }
    Ok(to.flush()?)
}

/// Its name, without what would write it elsewhere than in the folder given.
fn name_here(file: &Value) -> String {
    let name = clean(text(file, "name")).replace(['/', '\\', '\n', '\t'], "_");
    match name.trim() {
        "" | "." | ".." => "file".to_owned(),
        name => name.to_owned(),
    }
}

pub async fn get(client: &mut Client, said: &str, to: Option<&Path>, force: bool, out: Out) -> Result<()> {
    let file = file(client, said).await?;
    if to == Some(Path::new("-")) {
        return fetch(client, &file, &mut std::io::stdout().lock()).await;
    }
    let to = match to {
        Some(folder) if folder.is_dir() => folder.join(name_here(&file)),
        Some(path) => path.to_owned(),
        None => PathBuf::from(name_here(&file)),
    };
    ensure!(
        force || !to.exists(),
        "{} is already here: --force writes over it",
        to.display()
    );
    // Under its name only once it is whole.
    let mut beside = to.clone().into_os_string();
    beside.push(".part");
    let beside = PathBuf::from(beside);
    let mut local = std::fs::File::create(&beside).with_context(|| to.display().to_string())?;
    if let Err(e) = fetch(client, &file, &mut local).await {
        std::fs::remove_file(&beside).ok();
        return Err(e);
    }
    std::fs::rename(&beside, &to)?;
    out.done(&file, &format!("Saved as {}", to.display()));
    Ok(())
}

/// The largest text the editor of the app opens too (`bragnan_files::MAX_EDIT_BYTES`).
const MAX_EDIT_BYTES: i64 = 1024 * 1024;

/// Opens a text file in the person's own editor, and saves what they changed as a new version.
pub async fn edit(client: &mut Client, said: &str, out: Out) -> Result<()> {
    let file = file(client, said).await?;
    ensure!(
        file["size"].as_i64().unwrap_or(0) <= MAX_EDIT_BYTES,
        "this file is too large to edit here: use `files get` and `files put`"
    );
    let folder = std::env::temp_dir().join(format!(
        "bragnan-edit-{}-{}",
        std::process::id(),
        time::OffsetDateTime::now_utc().unix_timestamp_nanos()
    ));
    let mut maker = std::fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut maker, 0o700);
    maker.create(&folder)?;
    let here = folder.join(name_here(&file));
    let saved = edited(client, &file, &here).await;
    match saved {
        Ok(None) => eprintln!("Nothing changed."),
        Ok(Some(new)) => out.done(&new, &format!("Saved: version {}.", new["current_version"])),
        Err(e) => {
            // What was written is never lost.
            if here.exists() {
                eprintln!("Your text is kept in {}", here.display());
            }
            if e.downcast_ref::<Refused>().is_some_and(|r| r.status == 409) {
                bail!("the file changed while you were editing it: nothing was saved over it");
            }
            return Err(e);
        }
    }
    std::fs::remove_dir_all(&folder).ok();
    Ok(())
}

async fn edited(client: &mut Client, file: &Value, here: &Path) -> Result<Option<Value>> {
    let mut before = Vec::new();
    fetch(client, file, &mut before).await?;
    ensure!(
        std::str::from_utf8(&before).is_ok_and(|t| !t.contains('\0')),
        "this is not a text file: `files get` takes it to this computer"
    );
    store::private().open(here)?.write_all(&before)?;
    let name = |v: &str| std::env::var(v).ok().filter(|e| !e.trim().is_empty());
    let editor = name("VISUAL")
        .or_else(|| name("EDITOR"))
        .unwrap_or_else(|| "vi".into());
    let mut words = editor.split_whitespace();
    let program = words.next().unwrap_or("vi");
    let ended = Command::new(program)
        .args(words)
        .arg(here)
        .status()
        .with_context(|| format!("{program} could not be opened: set EDITOR to your editor"))?;
    ensure!(
        ended.success(),
        "the editor ended with an error: nothing was saved"
    );
    if std::fs::read(here)? == before {
        return Ok(None);
    }
    let query = format!(
        "&replace={}&base={}",
        part(text(file, "id")),
        file["current_version"]
    );
    // The name stays the one of the instance, whatever this computer could write.
    let sent = send(client, here, Some(text(file, "name")), &query).await?;
    Ok(Some(sent))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum SameName {
    /// The one that arrives gets a number
    KeepBoth,
    /// The one that was there goes to the trash
    Replace,
    /// The one with the same name stays where it is
    Skip,
}

impl SameName {
    fn word(self) -> &'static str {
        match self {
            Self::KeepBoth => "keep_both",
            Self::Replace => "replace",
            Self::Skip => "skip",
        }
    }
}

/// Moves or copies several files and folders at once (ADR-0276). A folder ends with `/`.
pub async fn arrange(
    client: &mut Client,
    action: &str,
    said: &[String],
    to: Option<&str>,
    same_name: Option<SameName>,
    out: Out,
) -> Result<()> {
    let (mut files, mut folders) = (Vec::new(), Vec::new());
    for one in said {
        if one.ends_with('/') {
            let id = folder(client, Some(one)).await?;
            folders.push(id.context("name a folder, such as Work/2027/")?);
        } else {
            files.push(text(&file(client, one).await?, "id").to_owned());
        }
    }
    let ask = json!({
        "action": action,
        "files": files,
        "folders": folders,
        "folder_id": folder(client, to).await?,
        "when_taken": same_name.map(SameName::word),
    });
    let done = client.post("/api/v1/files/arrange", &ask).await?;
    let taken = rows(&done["taken"]);
    if !taken.is_empty() {
        let names: Vec<String> = taken.iter().map(|n| clean(text(n, "name"))).collect();
        bail!(
            "already there: {}. Nothing was done: say what to do with --same-name keep-both, replace or skip",
            names.join(", ")
        );
    }
    let failed: Vec<String> = rows(&done["failed"])
        .iter()
        .filter_map(Value::as_str)
        .map(clean)
        .collect();
    let what = if action == "copy" { "Copied" } else { "Moved" };
    out.done(&done, &format!("{what}: {}", done["done"].as_u64().unwrap_or(0)));
    if !failed.is_empty() {
        bail!("not copied: {}", failed.join(", "));
    }
    Ok(())
}

pub async fn trash(client: &mut Client, said: &str, out: Out) -> Result<()> {
    let file = file(client, said).await?;
    let gone = client
        .call(
            Method::DELETE,
            &format!("/api/v1/files/{}", part(text(&file, "id"))),
            None,
        )
        .await?;
    out.done(&gone, &format!("In the trash: {}", clean(text(&file, "name"))));
    Ok(())
}

// ── Tasks ───────────────────────────────────────────────────────────────────

pub async fn tasks(client: &mut Client, search: Option<&str>, all: bool, out: Out) -> Result<()> {
    let search = search.map(|q| format!("&q={}", part(q))).unwrap_or_default();
    let mut tasks = client
        .get(&format!("/api/v1/tasks?sort=due&limit=200{search}"))
        .await?;
    if !all && let Some(list) = tasks.as_array_mut() {
        list.retain(|t| !matches!(text(t, "status"), "done" | "cancelled"));
    }
    let table = rows(&tasks)
        .iter()
        .map(|t| {
            let due = when(t, "due_at");
            let due = if t["due_has_time"] == true {
                due
            } else {
                due.chars().take(10).collect()
            };
            let due = match text(t, "repeat") {
                "" => due,
                often => format!("{due} ({often})"),
            };
            vec![
                tail(text(t, "id")),
                match text(t, "work") {
                    "" | "stopped" => clean(text(t, "status")).replace('_', " "),
                    "waiting" => "left to it".into(),
                    "working" => "it works on it".into(),
                    "review" => "to read".into(),
                    other => clean(other),
                },
                due,
                short(text(t, "title"), 90),
            ]
        })
        .collect();
    out.list(&tasks, &["ID", "STATE", "DUE", "TASK"], table, "No task here.");
    Ok(())
}

pub async fn task_add(
    client: &mut Client,
    title: &str,
    more: &[(&str, Option<String>)],
    out: Out,
) -> Result<()> {
    let mut body = json!({ "title": title });
    for (field, value) in more {
        if let Some(value) = value {
            body[*field] = value.as_str().into();
        }
    }
    let task = client.post("/api/v1/tasks", &body).await?;
    out.done(&task, &format!("Added: {}", tail(text(&task, "id"))));
    Ok(())
}

pub async fn task_state(client: &mut Client, said: &str, state: &str, out: Out) -> Result<()> {
    let all = client.get("/api/v1/tasks?limit=200&sort=updated").await?;
    let one = pick(rows(&all), said, "id", "title")?;
    let path = format!("/api/v1/tasks/{}", part(text(one, "id")));
    let task = client
        .call(Method::PATCH, &path, Some(&json!({ "status": state })))
        .await?;
    out.done(
        &task,
        &format!("{}: {}", short(text(&task, "title"), 80), state.replace('_', " ")),
    );
    Ok(())
}

/// The task `said` names, among the latest.
async fn a_task(client: &mut Client, said: &str) -> Result<(String, String)> {
    let all = client.get("/api/v1/tasks?limit=200&sort=updated").await?;
    let one = pick(rows(&all), said, "id", "title")?;
    let path = format!("/api/v1/tasks/{}/work", part(text(one, "id")));
    Ok((path, short(text(one, "title"), 80)))
}

pub async fn task_leave(client: &mut Client, said: &str, on_its_day: bool, out: Out) -> Result<()> {
    let (path, title) = a_task(client, said).await?;
    let start = if on_its_day { "due" } else { "soon" };
    let task = client.post(&path, &json!({ "start": start })).await?;
    let when = if on_its_day {
        "it begins on the day it is due"
    } else {
        "it begins within a few minutes, once the tasks it waits for are done"
    };
    out.done(
        &task,
        &format!("Left to your assistant: {title}\n{when}. You are told when it is finished: read it, then `bragnan tasks done`."),
    );
    Ok(())
}

pub async fn task_stop(client: &mut Client, said: &str, out: Out) -> Result<()> {
    let (path, title) = a_task(client, said).await?;
    let task = client.call(Method::DELETE, &path, None).await?;
    out.done(&task, &format!("Your assistant no longer does it: {title}"));
    Ok(())
}

// ── Chat apps ───────────────────────────────────────────────────────────────

/// What the assistant answers in a group.
#[derive(Clone, Copy, clap::ValueEnum)]
pub enum Heard {
    /// Everything you write there
    All,
    /// Only what mentions it
    Mention,
}

/// The names people know a chat's groups and topics by: a list of its own, since a topic says in which
/// group it is.
fn named_places(chats: &Value) -> Vec<Value> {
    let named = |id: &str, among: &str, name: &str| -> String {
        rows(&chats[among])
            .iter()
            .find(|v| text(v, "id") == id)
            .map(|v| clean(text(v, name)))
            .unwrap_or_default()
    };
    rows(&chats["places"])
        .iter()
        .map(|p| {
            let group = named(text(p, "group_id"), "groups", "title");
            let title = clean(text(p, "title"));
            let topic = match (p["topic"] == true, title.is_empty()) {
                (true, true) => "(a topic without a name)".to_owned(),
                (true, false) => title,
                (false, _) => String::new(),
            };
            let name = [group, topic]
                .into_iter()
                .filter(|part| !part.is_empty())
                .collect::<Vec<_>>()
                .join(" / ");
            json!({
                "id": p["id"],
                "name": name,
                "channel": named(text(p, "link_id"), "links", "channel"),
                "context_id": p["context_id"],
            })
        })
        .collect()
}

pub async fn chats(client: &mut Client, out: Out) -> Result<()> {
    let all = client.get("/api/v1/chats").await?;
    let subjects = client.get("/api/v1/memory/contexts?limit=200").await?;
    let subject = |id: &str| -> String {
        rows(&subjects)
            .iter()
            .find(|c| text(c, "id") == id)
            .map(|c| short(text(c, "title"), 40))
            .unwrap_or_default()
    };
    let mut table: Vec<Vec<String>> = rows(&all["links"])
        .iter()
        .map(|l| {
            let name = short(text(l, "display_name"), 60);
            let what = "you, in private".to_owned();
            vec![
                tail(text(l, "id")),
                clean(text(l, "channel")),
                name,
                what,
                String::new(),
            ]
        })
        .collect();
    let me = client.get("/api/v1/me").await?;
    table.extend(rows(&all["groups"]).iter().map(|g| {
        let space = rows(&me["workspaces"]).iter().find(|w| w["id"] == g["space_id"]);
        let what = match space {
            Some(w) => format!("group of the space {}", short(text(w, "name"), 40)),
            None if !g["space_id"].is_null() => "group of a space you left".into(),
            None if g["every_message"] == true => "group, every message".into(),
            None => "group, when mentioned".into(),
        };
        vec![
            tail(text(g, "id")),
            clean(text(g, "channel")),
            short(text(g, "title"), 60),
            what,
            String::new(),
        ]
    }));
    table.extend(named_places(&all).iter().map(|p| {
        vec![
            tail(text(p, "id")),
            clean(text(p, "channel")),
            short(text(p, "name"), 60),
            "conversation".to_owned(),
            subject(text(p, "context_id")),
        ]
    }));
    out.list(
        &all,
        &["ID", "APP", "NAME", "WHAT", "TOPIC"],
        table,
        "No chat app yet: link one in the app, My Bragnan, Chats.",
    );
    Ok(())
}

pub async fn chat_answer(client: &mut Client, said: &str, what: Heard, out: Out) -> Result<()> {
    let all = client.get("/api/v1/chats").await?;
    let one = pick(rows(&all["groups"]), said, "id", "title")?;
    let path = format!("/api/v1/chats/groups/{}", part(text(one, "id")));
    let every = matches!(what, Heard::All);
    let group = client
        .call(Method::PATCH, &path, Some(&json!({ "every_message": every })))
        .await?;
    let now = if every {
        "everything you write there is answered"
    } else {
        "only what mentions your assistant is answered"
    };
    out.done(&group, &format!("{}: {now}", short(text(&group, "title"), 60)));
    Ok(())
}

pub async fn chat_space(
    client: &mut Client,
    said: &str,
    space: Option<&str>,
    yes: bool,
    out: Out,
) -> Result<()> {
    let all = client.get("/api/v1/chats").await?;
    let one = pick(rows(&all["groups"]), said, "id", "title")?;
    let name = short(text(one, "title"), 60);
    let me = client.get("/api/v1/me").await?;
    let shared: Vec<Value> = rows(&me["workspaces"])
        .iter()
        .filter(|w| text(w, "kind") != "personal" && matches!(text(w, "role"), "owner" | "admin"))
        .cloned()
        .collect();
    let chosen = space.map(|s| pick(&shared, s, "id", "name")).transpose()?;
    if let Some(w) = chosen
        && !yes
        && !ask::sure(&format!(
            "Tie “{name}” to “{}”? Its members are answered there, with its files and tasks, and everybody in the group \
             reads the answers.",
            short(text(w, "name"), 60)
        ))?
    {
        return Ok(());
    }
    let id = chosen.map_or(Value::Null, |w| w["id"].clone());
    let path = format!("/api/v1/chats/groups/{}", part(text(one, "id")));
    let group = client
        .call(Method::PATCH, &path, Some(&json!({ "space_id": id })))
        .await?;
    let now = chosen.map_or_else(
        || "about your own things, for you alone".to_owned(),
        |w| format!("for the members of {}", short(text(w, "name"), 60)),
    );
    out.done(&group, &format!("{name}: {now}"));
    Ok(())
}

pub async fn chat_leave(client: &mut Client, said: &str, yes: bool, out: Out) -> Result<()> {
    let all = client.get("/api/v1/chats").await?;
    let one = pick(rows(&all["groups"]), said, "id", "title")?;
    let name = short(text(one, "title"), 60);
    if !yes
        && !ask::sure(&format!(
            "Disconnect “{name}”? Nothing is answered there any more."
        ))?
    {
        return Ok(());
    }
    let path = format!("/api/v1/chats/groups/{}", part(text(one, "id")));
    client.call(Method::DELETE, &path, None).await?;
    out.done(one, &format!("Disconnected: {name}"));
    Ok(())
}

pub async fn chat_subject(client: &mut Client, said: &str, topic: Option<&str>, out: Out) -> Result<()> {
    let all = client.get("/api/v1/chats").await?;
    let places = named_places(&all);
    let one = pick(&places, said, "id", "name")?;
    let subjects = client.get("/api/v1/memory/contexts?limit=200").await?;
    let chosen = topic
        .map(|t| pick(rows(&subjects), t, "id", "title"))
        .transpose()?;
    let id = chosen.map_or(Value::Null, |c| c["id"].clone());
    let path = format!("/api/v1/chats/places/{}", part(text(one, "id")));
    client
        .call(Method::PATCH, &path, Some(&json!({ "context_id": id })))
        .await?;
    let now = chosen.map_or_else(
        || "your assistant finds the topic for each request".to_owned(),
        |c| short(text(c, "title"), 60),
    );
    out.done(
        &json!({ "id": one["id"], "context_id": id }),
        &format!("{}: {now}", short(text(one, "name"), 60)),
    );
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn one_is_found_by_what_people_say() {
        let all = json!([
            { "id": "01900000-0000-7000-8000-0000aaaa1111", "name": "Report" },
            { "id": "01900000-0000-7000-8000-0000aaaa2222", "name": "Report 2027" },
            { "id": "01900000-0000-7000-8000-0000aaaa3333", "name": "Trip to Rome" },
        ]);
        let found = |said: &str| pick(rows(&all), said, "id", "name").map(|v| text(v, "name").to_owned());
        assert_eq!(found("Report").unwrap(), "Report");
        assert_eq!(found("aaaa2222").unwrap(), "Report 2027");
        assert_eq!(found("rome").unwrap(), "Trip to Rome");
        assert_eq!(
            found("01900000-0000-7000-8000-0000aaaa3333").unwrap(),
            "Trip to Rome"
        );
        let several = found("rep").unwrap_err().to_string();
        assert!(
            several.contains("2 match") && several.contains("aaaa1111"),
            "{several}"
        );
        assert!(found("paris").is_err() && found(" ").is_err());
    }

    #[test]
    fn a_file_is_written_where_it_was_asked() {
        for (name, here) in [
            ("../../.bashrc", ".._.._.bashrc"),
            ("..", "file"),
            ("a\x1b[2J.txt", "a[2J.txt"),
            ("", "file"),
        ] {
            assert_eq!(name_here(&json!({ "name": name })), here);
        }
    }

    #[test]
    fn json_stays_json_and_drives_nothing() {
        let value = json!({ "a": "x\u{9b}2J\u{202e}\x1b[1m\n" });
        let out = json_text(&value);
        assert!(
            !out.contains('\u{9b}') && !out.contains('\u{202e}') && !out.contains('\x1b'),
            "{out}"
        );
        assert_eq!(serde_json::from_str::<Value>(&out).unwrap(), value);
    }

    #[test]
    fn a_topic_says_in_which_group_it_is() {
        let chats = json!({
            "links": [{ "id": "l", "channel": "telegram" }],
            "groups": [{ "id": "g", "title": "Family" }],
            "places": [
                { "id": "a", "link_id": "l", "group_id": "g", "topic": false, "title": "" },
                { "id": "b", "link_id": "l", "group_id": "g", "topic": true, "title": "Trips" },
                { "id": "c", "link_id": "l", "topic": true, "title": "" },
            ],
        });
        let places = named_places(&chats);
        let names: Vec<&str> = places.iter().map(|p| text(p, "name")).collect();
        assert_eq!(names, ["Family", "Family / Trips", "(a topic without a name)"]);
        assert_eq!(text(pick(&places, "family", "id", "name").unwrap(), "id"), "a");
    }
}
