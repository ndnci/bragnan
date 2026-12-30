//! Pages from a terminal (ADR-0260): see them, read what they hold, make one, add to it, take away.

use anyhow::{Context as _, Result, bail, ensure};
use serde_json::{Map, Value, json};

use crate::ask;
use crate::show::{clean, short};
use crate::things::{Out, pick, rows, tail, text, when};
use bragnan_paired::http::{Client, part};

const PAGES: &str = "/api/v1/pages";

fn at(id: &str) -> String {
    format!("{PAGES}/{}", part(id))
}

pub async fn list(client: &mut Client, out: Out) -> Result<()> {
    let all = client.get(PAGES).await?;
    let table = rows(&all)
        .iter()
        .map(|p| {
            vec![
                tail(text(p, "id")),
                rows(&p["tiles"]).len().to_string(),
                when(p, "updated_at"),
                short(text(p, "name"), 60),
            ]
        })
        .collect();
    out.list(
        &all,
        &["ID", "TILES", "CHANGED", "NAME"],
        table,
        "No page here. Make one: bragnan pages add <name> --start day",
    );
    Ok(())
}

async fn one(client: &mut Client, said: &str) -> Result<Value> {
    let all = client.get(PAGES).await?;
    let id = text(pick(rows(&all), said, "id", "name")?, "id").to_owned();
    client.get(&at(&id)).await
}

/// What a tile shows, in one line.
fn holds(tile: &Value) -> String {
    let config = &tile["config"];
    let said = ["text", "app", "zone", "table_id"]
        .iter()
        .map(|key| text(config, key))
        .find(|t| !t.is_empty())
        .unwrap_or_default();
    let title = text(tile, "title");
    short(if title.is_empty() { said } else { title }, 70)
}

pub async fn show(client: &mut Client, said: &str, out: Out) -> Result<()> {
    let page = one(client, said).await?;
    let table = rows(&page["tiles"])
        .iter()
        .map(|t| vec![tail(text(t, "id")), text(t, "kind").to_owned(), holds(t)])
        .collect();
    out.list(
        &page,
        &["ID", "KIND", "SHOWS"],
        table,
        "This page is empty. Add to it: bragnan pages put <page> note --with text=…",
    );
    Ok(())
}

pub async fn add(client: &mut Client, name: &str, start: Option<&str>, out: Out) -> Result<()> {
    let page = client
        .post(PAGES, &json!({ "name": name, "start": start }))
        .await?;
    out.done(&page, &format!("Made “{}”.", clean(text(&page, "name"))));
    Ok(())
}

/// `with`: `text=…`, `table=…`, `app=…`, `zone=…`, `title=…`, `colour=…`.
pub async fn put(client: &mut Client, said: &str, kind: &str, with: &[String], out: Out) -> Result<()> {
    let page = one(client, said).await?;
    let mut tile = Map::from_iter([("kind".to_owned(), json!(kind))]);
    let mut config = Map::new();
    for pair in with {
        let (key, value) = pair
            .split_once('=')
            .with_context(|| format!("“{}” is not a name and a value, such as text=Milk", clean(pair)))?;
        match key.trim() {
            "title" | "colour" => {
                tile.insert(key.trim().to_owned(), json!(value));
            }
            "table" => {
                let all = client.get("/api/v1/tables").await?;
                config.insert(
                    "table_id".into(),
                    json!(text(pick(rows(&all), value, "id", "name")?, "id")),
                );
            }
            "text" | "app" | "zone" => {
                config.insert(key.trim().to_owned(), json!(value));
            }
            other => bail!(
                "“{}” is not something a tile has: title, colour, text, table, app or zone",
                clean(other)
            ),
        }
    }
    tile.insert("config".into(), Value::Object(config));
    let now = client
        .post(&format!("{}/tiles", at(text(&page, "id"))), &Value::Object(tile))
        .await?;
    out.done(&now, &format!("Added to “{}”.", clean(text(&page, "name"))));
    Ok(())
}

pub async fn take(client: &mut Client, said: &str, tile: &str, out: Out) -> Result<()> {
    let page = one(client, said).await?;
    let id = text(pick(rows(&page["tiles"]), tile, "id", "title")?, "id").to_owned();
    let now = client
        .delete(&format!("{}/tiles/{}", at(text(&page, "id")), part(&id)))
        .await?;
    out.done(
        &now,
        &format!("Taken away from “{}”.", clean(text(&page, "name"))),
    );
    Ok(())
}

pub async fn delete(client: &mut Client, said: &str, yes: bool, out: Out) -> Result<()> {
    let page = one(client, said).await?;
    let name = clean(text(&page, "name"));
    if !yes {
        ensure!(
            ask::sure(&format!(
                "Delete the page “{name}” and what is on it? The tables and apps it shows stay."
            ))?,
            "nothing was deleted"
        );
    }
    client.delete(&at(text(&page, "id"))).await?;
    out.done(&json!({ "deleted": page["id"] }), &format!("Deleted “{name}”."));
    Ok(())
}
