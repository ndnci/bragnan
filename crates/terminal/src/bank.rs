//! The person's bank accounts from a terminal (ADR-0216): their balances and lines, and a statement file. A bank is
//! connected on its screen, where the person goes to the site of their bank.

use std::path::Path;

use anyhow::{Context as _, Result, bail, ensure};
use reqwest::Method;
use serde_json::{Value, json};

use crate::ask;
use crate::show::clean;
use crate::things::{Out, pick, rows, tail, text, when};
use bragnan_paired::http::{Client, part};

const PATH: &str = "/api/v1/bank";

fn state(s: &Value) -> String {
    match (text(s, "kind"), text(s, "status")) {
        ("file", _) => format!("a file, given {}", when(s, "synced_at")),
        _ if s["reading"] == true => "being read".to_owned(),
        (_, "ok") => format!("up to date, read {}", when(s, "synced_at")),
        (_, "waiting") => "waits for your yes at the bank".to_owned(),
        (_, "needs_sign_in") => "give the permission again in My Bragnan, Bank".to_owned(),
        (_, why) if s["given_up"] == true => format!("given up ({why}): `bank sync` tries again"),
        (_, why) => format!("tried again later ({why})"),
    }
}

/// An account as it is called: its name and the end of its number.
fn called(a: &Value) -> String {
    match text(a, "ending") {
        "" => clean(text(a, "name")),
        end => format!("{} …{}", clean(text(a, "name")), clean(end)),
    }
}

pub async fn accounts(client: &mut Client, out: Out) -> Result<()> {
    let all = client.get(PATH).await?;
    let table = rows(&all["sources"])
        .iter()
        .flat_map(|s| {
            let of: Vec<&Value> = rows(&all["accounts"])
                .iter()
                .filter(|a| a["source_id"] == s["id"])
                .collect();
            let row = |name: String, balance: String| {
                vec![
                    tail(text(s, "id")),
                    clean(text(s, "label")),
                    name,
                    balance,
                    state(s),
                ]
            };
            if of.is_empty() {
                return vec![row(String::new(), String::new())];
            }
            of.into_iter()
                .map(|a| {
                    let balance = match text(a, "balance") {
                        "" => String::new(),
                        b => format!("{} {}", clean(b), clean(text(a, "currency"))),
                    };
                    row(called(a), balance)
                })
                .collect()
        })
        .collect();
    let none =
        "No bank. `bragnan bank import <file>` reads a statement; a bank is connected in My Bragnan, Bank.";
    out.list(&all, &["ID", "BANK", "ACCOUNT", "BALANCE", "STATE"], table, none);
    Ok(())
}

pub struct Which {
    pub words: String,
    pub from: Option<String>,
    pub to: Option<String>,
    pub account: Option<String>,
    pub way: Option<&'static str>,
}

pub async fn lines(client: &mut Client, which: Which, out: Out) -> Result<()> {
    let all = client.get(PATH).await?;
    let accounts = rows(&all["accounts"]);
    let mut path = format!("{PATH}/lines?q={}", part(&which.words));
    for (name, said) in [("from", &which.from), ("to", &which.to)] {
        if let Some(said) = said {
            path.push_str(&format!("&{name}={}", part(said)));
        }
    }
    if let Some(way) = which.way {
        path.push_str(&format!("&way={way}"));
    }
    if let Some(said) = &which.account {
        let one = pick(accounts, said, "id", "name")?;
        path.push_str(&format!("&account={}", part(text(one, "id"))));
    }
    let found = client.get(&path).await?;
    let table = rows(&found["lines"])
        .iter()
        .map(|l| {
            let of = accounts.iter().find(|a| a["id"] == l["account_id"]);
            vec![
                clean(text(l, "day")),
                format!("{} {}", clean(text(l, "amount")), clean(text(l, "currency"))),
                clean(text(l, "who")),
                clean(text(l, "what")),
                of.map(called).unwrap_or_default(),
            ]
        })
        .collect();
    out.list(
        &found,
        &["DAY", "AMOUNT", "WHO", "WHAT", "ACCOUNT"],
        table,
        "No line.",
    );
    if found["more"] == true {
        eprintln!("There are more: say the days or some words.");
    }
    Ok(())
}

async fn source(client: &mut Client, said: &str) -> Result<Value> {
    let all = client.get(PATH).await?;
    Ok(pick(rows(&all["sources"]), said, "id", "label")?.clone())
}

async fn send(client: &mut Client, path: &str, bytes: Vec<u8>) -> Result<Value> {
    let answer = client
        .request(Method::POST, path)
        .await?
        .header("content-type", "application/octet-stream")
        .body(bytes)
        .send()
        .await
        .context("the file could not be sent")?;
    Ok(client.checked(answer).await?.json().await?)
}

pub async fn import(
    client: &mut Client,
    from: &Path,
    into: Option<&str>,
    currency: Option<&str>,
    yes: bool,
    out: Out,
) -> Result<()> {
    let name = from
        .file_stem()
        .and_then(|n| n.to_str())
        .context("this file has no name")?;
    let bytes = tokio::fs::read(from)
        .await
        .with_context(|| from.display().to_string())?;
    let mut path = format!("{PATH}/file?label={}", part(name));
    if let Some(said) = into {
        let there = source(client, said).await?;
        path.push_str(&format!("&source_id={}", part(text(&there, "id"))));
    }
    let seen = send(client, &format!("{PATH}/file/look"), bytes.clone()).await?;
    let count = seen["count"].as_u64().unwrap_or(0);
    if count == 0 {
        bail!("the columns of this file were not understood: say what each one is in My Bragnan, Bank");
    }
    if text(&seen, "format") == "table" {
        let Some(currency) = currency else {
            bail!("a CSV file does not say its currency: add `--currency EUR`");
        };
        path.push_str(&format!("&currency={}", part(currency)));
        eprintln!("The first of {count} line(s), as they are understood:");
        for l in rows(&seen["lines"]) {
            let said = [text(l, "who"), text(l, "what")].map(clean);
            eprintln!(
                "  {}  {}  {}",
                text(l, "day"),
                text(l, "amount"),
                said.join(" ").trim()
            );
        }
        if !yes && !ask::sure("Is this right? If not, say what each column is in My Bragnan, Bank.")? {
            return Ok(());
        }
    }
    let made = send(client, &path, bytes).await?;
    out.done(
        &made,
        &format!("{count} line(s) in {}.", clean(text(&made, "label"))),
    );
    Ok(())
}

pub async fn sync(client: &mut Client, said: &str, out: Out) -> Result<()> {
    let there = source(client, said).await?;
    ensure!(
        text(&there, "kind") != "file",
        "a file is read once: give the next one with `bank import <file> --into <bank>`"
    );
    let path = format!("{PATH}/sources/{}/sync", part(text(&there, "id")));
    let now = client.post(&path, &json!({})).await?;
    out.done(&now, &format!("{}: {}.", clean(text(&now, "label")), state(&now)));
    Ok(())
}

pub async fn remove(client: &mut Client, said: &str, yes: bool, out: Out) -> Result<()> {
    let there = source(client, said).await?;
    let sure = format!(
        "Take {} and all its lines out of Bragnan? Nothing changes at the bank.",
        clean(text(&there, "label"))
    );
    if !yes && !ask::sure(&sure)? {
        return Ok(());
    }
    let gone = client
        .delete(&format!("{PATH}/sources/{}", part(text(&there, "id"))))
        .await?;
    out.done(&gone, "Taken out.");
    Ok(())
}
