//! What goes with a file, from a terminal (ADR-0218): the notes linked to it and its comments.

use anyhow::Result;
use bragnan_paired::http::{Client, part};
use reqwest::Method;
use serde_json::{Value, json};

use crate::show::clean;
use crate::things::{Out, file, rows, text, when};

fn at(file: &Value, what: &str) -> String {
    format!("/api/v1/files/{}/{what}", part(text(file, "id")))
}

/// The notes a file names, and those that name it.
pub async fn linked(client: &mut Client, said: &str, out: Out) -> Result<()> {
    let file = file(client, said).await?;
    let found = client.get(&at(&file, "notes")).await?;
    let mut table: Vec<Vec<String>> = rows(&found["from"])
        .iter()
        .map(|n| vec!["names it".into(), clean(text(n, "name"))])
        .collect();
    table.extend(rows(&found["names"]).iter().map(|n| {
        let to = &n["file"];
        if to.is_null() {
            vec!["it names (no file yet)".into(), clean(text(n, "name"))]
        } else {
            vec!["it names".into(), clean(text(to, "name"))]
        }
    }));
    out.list(&found, &["", "NOTE"], table, "No note is linked to this file.");
    Ok(())
}

fn row(c: &Value, answer: bool) -> Vec<String> {
    let who = match c["author"].as_str() {
        Some(name) => clean(name),
        None => "someone".into(),
    };
    let mut words = clean(text(c, "body"));
    if let Some(quote) = c["quote"].as_str() {
        words = format!("“{}”: {words}", clean(quote));
    }
    vec![
        if answer {
            "  answer".into()
        } else {
            text(c, "id").to_owned()
        },
        when(c, "created_at"),
        who,
        if c["resolved_at"].is_null() { "" } else { "settled" }.into(),
        words,
    ]
}

pub async fn comments(client: &mut Client, said: &str, out: Out) -> Result<()> {
    let file = file(client, said).await?;
    let all = client.get(&at(&file, "comments")).await?;
    let mut table = Vec::new();
    for c in rows(&all).iter().filter(|c| c["parent_id"].is_null()) {
        table.push(row(c, false));
        table.extend(
            rows(&all)
                .iter()
                .filter(|a| a["parent_id"] == c["id"])
                .map(|a| row(a, true)),
        );
    }
    out.list(
        &all,
        &["ID", "WHEN", "WHO", "", "COMMENT"],
        table,
        "No comment on this file.",
    );
    Ok(())
}

/// Writes a comment, or an answer to one.
pub async fn comment(
    client: &mut Client,
    said: &str,
    body: &str,
    about: Option<&str>,
    answers: Option<&str>,
    out: Out,
) -> Result<()> {
    let file = file(client, said).await?;
    let new = json!({ "body": body, "quote": about, "parent_id": answers });
    let made = client
        .call(Method::POST, &at(&file, "comments"), Some(&new))
        .await?;
    out.done(&made, &format!("Written, comment {}", text(&made, "id")));
    Ok(())
}

pub async fn settle(client: &mut Client, id: &str, open: bool, out: Out) -> Result<()> {
    let now = client
        .call(
            Method::PATCH,
            &format!("/api/v1/files/comments/{}", part(id)),
            Some(&json!({ "resolved": !open })),
        )
        .await?;
    out.done(&now, if open { "Open again." } else { "Settled." });
    Ok(())
}
