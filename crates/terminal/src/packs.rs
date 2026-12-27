//! Packs from a terminal (ADR-0211): the same as Skills, Packs. A pack is named by its word, its name or a file.

use std::path::Path;

use anyhow::{Context as _, Result, bail};
use reqwest::Method;
use serde_json::{Value, json};

use crate::ask;
use crate::show::{clean, short};
use crate::things::{Out, rows, text};
use bragnan_paired::http::{Client, part};

const PATH: &str = "/api/v1/packs";

fn state(p: &Value) -> &'static str {
    match (p["added_id"].is_string(), text(p, "source")) {
        (true, _) => "added",
        (false, "file") => "a file",
        _ => "",
    }
}

pub async fn list(client: &mut Client, out: Out) -> Result<()> {
    let all = client.get(PATH).await?;
    let table = rows(&all["packs"])
        .iter()
        .map(|p| {
            vec![
                clean(text(p, "name")),
                rows(&p["items"]).len().to_string(),
                state(p).to_owned(),
                short(text(p, "about"), 80),
            ]
        })
        .collect();
    let none = if all["on"] == false {
        "Packs are turned off on this instance."
    } else {
        "No pack."
    };
    out.list(&all, &["NAME", "THINGS", "STATE", "WHAT FOR"], table, none);
    Ok(())
}

/// A pack of the instance, or a file of this computer with what the instance reads in it.
enum Found {
    Here(Value),
    File { file: Value, view: Value },
}

impl Found {
    fn view(&self) -> &Value {
        match self {
            Found::Here(v) | Found::File { view: v, .. } => v,
        }
    }
}

async fn here(client: &mut Client, said: &str) -> Result<Value> {
    let all = client.get(PATH).await?;
    let words = said.trim().to_lowercase();
    let same = |p: &&Value| text(p, "id") == words || text(p, "name").to_lowercase() == words;
    let near = |p: &&Value| text(p, "name").to_lowercase().contains(&words);
    let packs = rows(&all["packs"]);
    if let Some(one) = packs.iter().find(same) {
        return Ok(one.clone());
    }
    let mut some = packs.iter().filter(near);
    match (some.next(), some.next()) {
        (Some(one), None) => Ok(one.clone()),
        (Some(_), Some(_)) => bail!("several packs have these words: say the whole name"),
        _ => bail!("no such pack: `bragnan packs` lists them"),
    }
}

async fn find(client: &mut Client, said: &str) -> Result<Found> {
    let path = Path::new(said);
    if !(said.ends_with(".json") || path.is_file()) {
        return here(client, said).await.map(Found::Here);
    }
    let bytes = tokio::fs::read(path)
        .await
        .with_context(|| path.display().to_string())?;
    let file: Value = serde_json::from_slice(&bytes).context("this file is not a pack")?;
    let view = client.post(&format!("{PATH}/read"), &file).await?;
    Ok(Found::File { file, view })
}

fn line(i: &Value, whole: bool) -> String {
    let what = match text(i, "state") {
        "there" => ", you have it",
        "role" => ", your role does not allow it",
        "by_hand" => ", to add in My Bragnan, MCP servers",
        "unknown" => ", not in this version of Bragnan",
        _ => "",
    };
    let mut out = format!("  {} ({}{what})", text(i, "key"), text(i, "kind"));
    if !text(i, "name").is_empty() {
        out.push_str(&format!(" {}", clean(text(i, "name"))));
    }
    let said = |s: &str| {
        clean(s)
            .lines()
            .map(|l| format!("\n      {l}"))
            .collect::<String>()
    };
    if !text(i, "about").is_empty() {
        out.push_str(&said(text(i, "about")));
    }
    if let Some(at) = i["automation"]["schedule"].as_str() {
        out.push_str(&format!("\n      when: {}", clean(at)));
    }
    if let Some(at) = i["address"].as_str() {
        out.push_str(&format!("\n      at: {}", clean(at)));
    }
    // Everything a stranger wrote, before it is added.
    if whole && let Some(words) = i["text"].as_str() {
        out.push_str(&said(words));
    }
    for file in rows(&i["files"]) {
        out.push_str(&format!(
            "\n      file: {}",
            clean(file.as_str().unwrap_or_default())
        ));
    }
    out
}

fn said(p: &Value) -> String {
    let mut lines = vec![clean(text(p, "name"))];
    if !text(p, "about").is_empty() {
        lines.push(clean(text(p, "about")));
    }
    if text(p, "source") == "file" {
        let by = match text(p, "author") {
            "" => "someone who does not say who they are".to_owned(),
            name => clean(name),
        };
        lines.push(format!("Made by {by}, version {}", clean(text(p, "version"))));
    }
    let whole = text(p, "source") == "file";
    lines.extend(rows(&p["items"]).iter().map(|i| line(i, whole)));
    lines.join("\n")
}

pub async fn show(client: &mut Client, pack: &str, out: Out) -> Result<()> {
    let found = find(client, pack).await?;
    out.done(found.view(), &said(found.view()));
    Ok(())
}

/// What of a pack is added.
pub struct Chosen {
    pub only: Vec<String>,
    pub without: Vec<String>,
    /// Its automations begin at once.
    pub start: bool,
    /// Without asking.
    pub yes: bool,
}

pub async fn add(client: &mut Client, pack: &str, chosen: Chosen, out: Out) -> Result<()> {
    let found = find(client, pack).await?;
    let view = found.view();
    let known: Vec<&str> = rows(&view["items"]).iter().map(|i| text(i, "key")).collect();
    if let Some(wrong) = chosen
        .only
        .iter()
        .chain(&chosen.without)
        .find(|k| !known.contains(&k.as_str()))
    {
        bail!("this pack has no {wrong}: `bragnan packs show` lists what it has");
    }
    let items: Vec<&str> = rows(&view["items"])
        .iter()
        .filter(|i| {
            let key = text(i, "key").to_owned();
            if chosen.only.is_empty() {
                i["usual"] == true && !chosen.without.contains(&key)
            } else {
                chosen.only.contains(&key)
            }
        })
        .map(|i| text(i, "key"))
        .collect();
    if items.is_empty() {
        bail!("there is nothing left to add: you have all of it, or left it out");
    }
    if !chosen.yes {
        eprintln!("{}\n", said(view));
        if !ask::sure(&format!("Add {}?", items.join(", ")))? {
            return Ok(());
        }
    }
    let mut body = json!({ "items": items, "start": chosen.start });
    match &found {
        Found::Here(p) => body["pack"] = p["id"].clone(),
        Found::File { file, .. } => body["file"] = file.clone(),
    }
    let done = client.post(PATH, &body).await?;
    let brought = |kind: &str| {
        rows(&done["items"])
            .iter()
            .any(|i| i["brought"] == true && text(i, "kind") == kind && items.contains(&text(i, "key")))
    };
    let mut lines = vec![format!("Added: {}.", clean(text(&done, "name")))];
    if brought("automation") && !(chosen.start && text(&done, "source") == "bragnan") {
        lines
            .push("Its automations are paused: `bragnan automations resume <automation>` starts one.".into());
    }
    if brought("connection") {
        lines.push("Its connections wait for your key in My Bragnan, APIs.".into());
    }
    if brought("skill") && text(&done, "source") == "file" {
        lines.push("Its skills wait for you to read them, in Skills.".into());
    }
    out.done(&done, &lines.join("\n"));
    Ok(())
}

pub async fn remove(client: &mut Client, pack: &str, yes: bool, out: Out) -> Result<()> {
    let p = here(client, pack).await?;
    let id = p["added_id"].as_str().context("you have not added this pack")?;
    let question = format!(
        "Take away what “{}” brought? What you changed since stays.",
        clean(text(&p, "name"))
    );
    if !yes && !ask::sure(&question)? {
        return Ok(());
    }
    let done = client
        .call(Method::DELETE, &format!("{PATH}/{}", part(id)), None)
        .await?;
    let kept: Vec<String> = rows(&done["kept"])
        .iter()
        .filter_map(Value::as_str)
        .map(|k| short(k, 60))
        .collect();
    let mut words = format!("Taken away: {} thing(s).", done["removed"].as_u64().unwrap_or(0));
    if !kept.is_empty() {
        words.push_str(&format!(" Yours now, and still there: {}.", kept.join(", ")));
    }
    out.done(&done, &words);
    Ok(())
}

/// What a pack is made of.
pub struct New {
    pub name: String,
    pub about: Option<String>,
    pub author: Option<String>,
    pub with: Vec<String>,
}

/// What could go in one.
pub async fn parts(client: &mut Client, out: Out) -> Result<()> {
    let all = client.get(&format!("{PATH}/parts")).await?;
    let table = rows(&all)
        .iter()
        .map(|c| {
            let why = match text(c, "refused") {
                "" => "",
                "secret" => "no: it holds what looks like a password or a key",
                "program" => "no: it runs a program approved for you",
                "once" => "no: it happens once",
                "webhook" => "no: a secret address starts it",
                "tied" => "no: it is tied to a list or a service of yours",
                "address" => "no: its address is your own",
                _ => "no: it is too long",
            };
            let name = match text(c, "name") {
                "" => text(c, "about"),
                name => name,
            };
            vec![text(c, "key").to_owned(), short(name, 60), why.to_owned()]
        })
        .collect();
    out.list(
        &all,
        &["KEY", "WHAT", "IN A PACK"],
        table,
        "You have nothing to put in a pack yet.",
    );
    Ok(())
}

pub async fn make(client: &mut Client, new: New, to: Option<&Path>, force: bool, out: Out) -> Result<()> {
    let body = json!({ "name": new.name, "about": new.about.unwrap_or_default(),
                       "author": new.author.unwrap_or_default(), "items": new.with });
    let pack = client.post(&format!("{PATH}/make"), &body).await?;
    let to = to.map_or_else(
        || Path::new(&format!("{}.json", text(&pack, "id"))).to_owned(),
        Path::to_owned,
    );
    if to.exists() && !force {
        bail!("{} is already there: --force writes over it", to.display());
    }
    let mut words = serde_json::to_string_pretty(&pack)?;
    words.push('\n');
    tokio::fs::write(&to, words)
        .await
        .with_context(|| to.display().to_string())?;
    out.done(
        &pack,
        &format!(
            "Written: {}. It says what you wrote: read it before you give it to someone.",
            to.display()
        ),
    );
    Ok(())
}
