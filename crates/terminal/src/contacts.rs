//! The person's address books from a terminal (ADR-0192): finding somebody, and what My Bragnan, Contacts does. An
//! account with a password or a sign-in is connected on its screen.

use std::path::Path;

use anyhow::{Context as _, Result, ensure};
use reqwest::Method;
use serde_json::{Value, json};

use crate::ask;
use crate::show::clean;
use crate::things::{Out, pick, rows, tail, text, when};
use bragnan_paired::http::{Client, part};

const PATH: &str = "/api/v1/contacts";

fn ways(c: &Value, name: &str) -> String {
    let all: Vec<&str> = rows(&c[name]).iter().map(|w| text(w, "value")).collect();
    all.join(", ")
}

pub async fn find(client: &mut Client, words: &str, out: Out) -> Result<()> {
    let found = client.get(&format!("{PATH}?q={}", part(words))).await?;
    let table = rows(&found["contacts"])
        .iter()
        .map(|c| {
            vec![
                clean(text(c, "name")),
                clean(&ways(c, "emails")),
                clean(&ways(c, "phones")),
                clean(text(c, "account")),
            ]
        })
        .collect();
    let none = "Nobody. `bragnan contacts books` says which address books are read.";
    out.list(&found, &["NAME", "EMAIL", "PHONE", "FROM"], table, none);
    Ok(())
}

fn state(a: &Value) -> String {
    match (text(a, "kind"), text(a, "status")) {
        ("file", _) => format!("a file, given {}", when(a, "synced_at")),
        (_, "ok") => format!("up to date, read {}", when(a, "synced_at")),
        (_, "needs_sign_in") => "sign in again in My Bragnan, Contacts".to_owned(),
        (_, "auth_failed") => "its password was refused".to_owned(),
        (_, why) if a["given_up"] == true => format!("given up ({why}): `contacts sync` tries again"),
        (_, why) => format!("tried again later ({why})"),
    }
}

pub async fn books(client: &mut Client, out: Out) -> Result<()> {
    let all = client.get(&format!("{PATH}/accounts")).await?;
    let table = rows(&all["accounts"])
        .iter()
        .map(|a| {
            vec![
                tail(text(a, "id")),
                clean(text(a, "label")),
                a["contacts"].as_i64().unwrap_or(0).to_string(),
                state(a),
            ]
        })
        .collect();
    let none = "No address book. `bragnan contacts import <file.vcf>` reads one; Google, Outlook, iCloud and others are \
                connected in My Bragnan, Contacts.";
    out.list(&all, &["ID", "NAME", "CONTACTS", "STATE"], table, none);
    Ok(())
}

async fn book(client: &mut Client, said: &str) -> Result<Value> {
    let all = client.get(&format!("{PATH}/accounts")).await?;
    Ok(pick(rows(&all["accounts"]), said, "id", "label")?.clone())
}

pub async fn import(client: &mut Client, from: &Path, into: Option<&str>, out: Out) -> Result<()> {
    let name = from
        .file_stem()
        .and_then(|n| n.to_str())
        .context("this file has no name")?;
    let mut path = format!("{PATH}/file?label={}", part(name));
    if let Some(said) = into {
        let there = book(client, said).await?;
        path.push_str(&format!("&account_id={}", part(text(&there, "id"))));
    }
    let bytes = tokio::fs::read(from)
        .await
        .with_context(|| from.display().to_string())?;
    let answer = client
        .request(Method::POST, &path)
        .await?
        .header("content-type", "text/vcard")
        .body(bytes)
        .send()
        .await
        .context("the file could not be sent")?;
    let made: Value = client.checked(answer).await?.json().await?;
    let count = made["contacts"].as_i64().unwrap_or(0);
    out.done(
        &made,
        &format!("{count} contact(s) in {}.", clean(text(&made, "label"))),
    );
    Ok(())
}

pub async fn sync(client: &mut Client, said: &str, out: Out) -> Result<()> {
    let there = book(client, said).await?;
    ensure!(
        text(&there, "kind") != "file",
        "a file is read once: give the new one with `contacts import <file> --into <address book>`"
    );
    let path = format!("{PATH}/accounts/{}/sync", part(text(&there, "id")));
    let now = client.post(&path, &json!({})).await?;
    out.done(&now, &format!("{}: {}.", clean(text(&now, "label")), state(&now)));
    Ok(())
}

pub async fn remove(client: &mut Client, said: &str, yes: bool, out: Out) -> Result<()> {
    let there = book(client, said).await?;
    let sure = format!(
        "Take {} and its contacts out of Bragnan? Nothing changes at the service.",
        clean(text(&there, "label"))
    );
    if !yes && !ask::sure(&sure)? {
        return Ok(());
    }
    let gone = client
        .delete(&format!("{PATH}/accounts/{}", part(text(&there, "id"))))
        .await?;
    out.done(&gone, "Taken out.");
    Ok(())
}
