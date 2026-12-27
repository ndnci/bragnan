//! Tables from a terminal (ADR-0182): see them, read their rows, add and change some, bring a file, take one out.

use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context as _, Result, bail, ensure};
use reqwest::Method;
use serde_json::{Map, Value, json};

use crate::ask;
use crate::show::{clean, short};
use crate::things::{Out, pick, rows, tail, text, when};
use bragnan_paired::http::{Client, part};

/// Rows the server gives at once.
const PAGE: usize = 500;
/// How wide a cell is on screen.
const CELL: usize = 32;

pub async fn list(client: &mut Client, words: Option<&str>, out: Out) -> Result<()> {
    let mut all = client.get("/api/v1/tables").await?;
    if let (Some(words), Some(list)) = (words, all.as_array_mut()) {
        let low = words.to_lowercase();
        list.retain(|t| {
            text(t, "name").to_lowercase().contains(&low)
                || text(t, "description").to_lowercase().contains(&low)
        });
    }
    let table = rows(&all)
        .iter()
        .map(|t| {
            vec![
                tail(text(t, "id")),
                t["rows"].to_string(),
                when(t, "updated_at"),
                short(text(t, "name"), 60),
            ]
        })
        .collect();
    out.list(
        &all,
        &["ID", "ROWS", "CHANGED", "NAME"],
        table,
        "No table here. In the app: Tables, New table. Here: bragnan tables import <file>",
    );
    Ok(())
}

/// The table a person means, with its columns and its views.
async fn one(client: &mut Client, said: &str) -> Result<Value> {
    let all = client.get("/api/v1/tables").await?;
    let id = text(pick(rows(&all), said, "id", "name")?, "id").to_owned();
    client.get(&at(&id)).await
}

fn at(id: &str) -> String {
    format!("/api/v1/tables/{}", part(id))
}

/// A column by its key or its name.
fn column<'a>(table: &'a Value, said: &str) -> Result<&'a Value> {
    let low = said.trim().to_lowercase();
    rows(&table["fields"])
        .iter()
        .find(|f| text(f, "key") == low || text(f, "name").to_lowercase() == low)
        .with_context(|| {
            let names: Vec<String> = rows(&table["fields"])
                .iter()
                .map(|f| clean(text(f, "name")))
                .collect();
            format!("no column is “{}”: {}", clean(said), names.join(", "))
        })
}

/// What a cell says to people: the name of a choice, of a person, of a file, and not its id.
fn cell(field: &Value, value: &Value, labels: &Value) -> String {
    let named = |id: &str| {
        rows(&field["options"]["choices"])
            .iter()
            .find(|c| text(c, "id") == id)
            .map(|c| text(c, "name"))
            .or_else(|| labels[id].as_str())
            .unwrap_or(id)
            .to_owned()
    };
    match value {
        Value::Null => String::new(),
        Value::Bool(yes) => if *yes { "yes" } else { "no" }.to_owned(),
        Value::String(s) => named(s),
        Value::Array(several) => several
            .iter()
            .filter_map(Value::as_str)
            .map(named)
            .collect::<Vec<_>>()
            .join(", "),
        other => other.to_string(),
    }
}

pub struct Wanted<'a> {
    pub words: Option<&'a str>,
    pub view: Option<&'a str>,
    pub limit: usize,
}

pub async fn show(client: &mut Client, said: &str, wanted: Wanted<'_>, out: Out) -> Result<()> {
    let table = one(client, said).await?;
    let config = match wanted.view {
        Some(view) => pick(rows(&table["views"]), view, "id", "name")?["config"].clone(),
        None => Value::Null,
    };
    let filter = &config["filter"];
    let page = client
        .post(
            &format!("{}/rows/find", at(text(&table, "id"))),
            &json!({
                "conditions": if filter["conditions"].is_array() { filter["conditions"].clone() } else { json!([]) },
                "any": filter["any"].as_bool().unwrap_or(false),
                "search": wanted.words,
                "sort": if config["sort"].is_array() { config["sort"].clone() } else { json!([]) },
                "limit": wanted.limit.min(PAGE),
                "offset": 0,
            }),
        )
        .await?;
    let hidden: Vec<&str> = rows(&config["hidden"]).iter().filter_map(Value::as_str).collect();
    let fields: Vec<&Value> = rows(&table["fields"])
        .iter()
        .filter(|f| !hidden.contains(&text(f, "key")))
        .collect();
    let names: Vec<String> = fields
        .iter()
        .map(|f| short(text(f, "name"), CELL).to_uppercase())
        .collect();
    let titles: Vec<&str> = std::iter::once("ID")
        .chain(names.iter().map(String::as_str))
        .collect();
    let lines: Vec<Vec<String>> = rows(&page["rows"])
        .iter()
        .map(|r| {
            std::iter::once(tail(text(r, "id")))
                .chain(
                    fields
                        .iter()
                        .map(|f| short(&cell(f, &r["cells"][text(f, "key")], &page["labels"]), CELL)),
                )
                .collect()
        })
        .collect();
    let (shown, total) = (lines.len() as u64, page["total"].as_u64().unwrap_or_default());
    out.list(&page, &titles, lines, "No row.");
    if !out.json && shown < total {
        eprintln!("{shown} of {total}. More: --limit, or words to look for.");
    }
    Ok(())
}

/// `column=value`, as the column takes it: a number, yes or no, several tags. The server checks the rest.
fn cells(table: &Value, given: &[String]) -> Result<Map<String, Value>> {
    let mut cells = Map::new();
    for one in given {
        let (name, value) = one
            .split_once('=')
            .with_context(|| format!("“{}” is not column=value", clean(one)))?;
        let field = column(table, name)?;
        let value = value.trim();
        let wrong = |what: &str| format!("{} takes {what}", clean(text(field, "name")));
        let read = match text(field, "kind") {
            _ if value.is_empty() => Value::Null,
            "number" | "money" => json!(
                value
                    .replace(',', ".")
                    .parse::<f64>()
                    .ok()
                    .filter(|n| n.is_finite())
                    .with_context(|| wrong("a number, such as 12.5"))?
            ),
            "checkbox" => match value.to_lowercase().as_str() {
                "yes" | "true" | "1" => json!(true),
                "no" | "false" | "0" => json!(false),
                _ => bail!(wrong("yes or no")),
            },
            "tags" | "person" | "file" | "row" | "task" => {
                json!(
                    value
                        .split(',')
                        .map(str::trim)
                        .filter(|v| !v.is_empty())
                        .collect::<Vec<_>>()
                )
            }
            _ => json!(value),
        };
        cells.insert(text(field, "key").to_owned(), read);
    }
    Ok(cells)
}

pub async fn add(
    client: &mut Client,
    said: &str,
    given: &[String],
    once: Option<&str>,
    out: Out,
) -> Result<()> {
    let table = one(client, said).await?;
    let cells = cells(&table, given)?;
    let once = once
        .map(|c| column(&table, c))
        .transpose()?
        .map(|f| text(f, "key"));
    let saved = client
        .post(
            &format!("{}/rows", at(text(&table, "id"))),
            &json!({ "rows": [{ "cells": cells }], "unique_by": once }),
        )
        .await?;
    let of = |key: &str| rows(&saved[key]).first().and_then(Value::as_str).map(tail);
    let what = match (of("created"), of("updated")) {
        (Some(id), _) => format!("Added: {id}"),
        (None, Some(id)) => format!("It was there: {id} is changed"),
        (None, None) => "It was there already, just like this.".to_owned(),
    };
    out.done(&saved, &what);
    Ok(())
}

/// A row by the end of its id, or by words only it has.
async fn row(client: &mut Client, table: &Value, said: &str) -> Result<Value> {
    let path = at(text(table, "id"));
    if said.len() == 36 {
        return client.get(&format!("{path}/rows/{}", part(said))).await;
    }
    let mut ask = json!({ "conditions": [], "search": said, "sort": [], "limit": PAGE, "offset": 0 });
    let named = client.post(&format!("{path}/rows/find"), &ask).await?;
    if let [one] = rows(&named["rows"]) {
        return Ok(one.clone());
    }
    ensure!(
        rows(&named["rows"]).is_empty(),
        "{} rows match “{}”: give the id of one",
        named["total"],
        clean(said)
    );
    // The end of an id: a table is read page by page until it is found.
    let mut from = 0;
    loop {
        ask["search"] = Value::Null;
        ask["offset"] = json!(from);
        let page = client.post(&format!("{path}/rows/find"), &ask).await?;
        let some = rows(&page["rows"]);
        if let Some(one) = some
            .iter()
            .find(|r| said.len() == 8 && text(r, "id").ends_with(said))
        {
            return Ok(one.clone());
        }
        from += some.len();
        if said.len() != 8 || some.is_empty() || from as u64 >= page["total"].as_u64().unwrap_or_default() {
            bail!("no row is “{}”", clean(said));
        }
    }
}

pub async fn change(client: &mut Client, said: &str, which: &str, given: &[String], out: Out) -> Result<()> {
    let table = one(client, said).await?;
    let cells = cells(&table, given)?;
    let row = row(client, &table, which).await?;
    // A row that is read alone comes with its history around it.
    let id = row["row"]["id"].as_str().unwrap_or(text(&row, "id"));
    let saved = client
        .post(
            &format!("{}/rows", at(text(&table, "id"))),
            &json!({ "rows": [{ "id": id, "cells": cells }] }),
        )
        .await?;
    out.done(&saved, &format!("Changed: {}", tail(id)));
    Ok(())
}

pub async fn export(client: &mut Client, said: &str, to: Option<&Path>, force: bool, out: Out) -> Result<()> {
    let table = one(client, said).await?;
    let answer = client
        .send(
            Method::POST,
            &format!("{}/export", at(text(&table, "id"))),
            Some(&json!({ "conditions": [], "sort": [] })),
        )
        .await?;
    let csv = answer.text().await.context("the file stopped coming")?;
    if to == Some(Path::new("-")) {
        print!("{csv}");
        return Ok(());
    }
    let name = clean(text(&table, "name")).replace(['/', '\\', '\n', '\t'], "_");
    let name = format!("{}.csv", name.trim().trim_start_matches('.'));
    let to = match to {
        Some(folder) if folder.is_dir() => folder.join(name),
        Some(path) => path.to_owned(),
        None => PathBuf::from(name),
    };
    ensure!(
        force || !to.exists(),
        "{} is already here: --force writes over it",
        to.display()
    );
    std::fs::write(&to, csv).with_context(|| to.display().to_string())?;
    out.done(&table, &format!("Saved as {}", to.display()));
    Ok(())
}

pub struct Bringing<'a> {
    pub into: Option<&'a str>,
    pub name: Option<&'a str>,
    pub sheet: Option<&'a str>,
    pub compare: Option<&'a str>,
    pub yes: bool,
}

/// The columns of a file, each where it goes: in the column of the table that has its name, or in a new one.
fn plan(sheet: &Value, table: Option<&Value>) -> Vec<(Value, String)> {
    let mut used: Vec<&str> = Vec::new();
    rows(&sheet["columns"])
        .iter()
        .enumerate()
        .filter(|(_, c)| c["filled"].as_u64().unwrap_or_default() > 0)
        .map(|(from, c)| {
            let name = text(c, "name");
            let same = table.and_then(|t| {
                rows(&t["fields"]).iter().find(|f| {
                    text(f, "name").trim().to_lowercase() == name.trim().to_lowercase()
                        && !["person", "file", "row", "task", "formula"].contains(&text(f, "kind"))
                        && !used.contains(&text(f, "key"))
                })
            });
            match same {
                Some(f) => {
                    used.push(text(f, "key"));
                    (
                        json!({ "from": from, "into": text(f, "key"), "day_order": c["day_order"] }),
                        format!("into “{}”", clean(text(f, "name"))),
                    )
                }
                None => (
                    json!({
                        "from": from, "name": name, "kind": c["kind"], "options": c["options"],
                        "day_order": c["day_order"],
                    }),
                    format!("new, {}", clean(text(c, "kind")).replace('_', " ")),
                ),
            }
        })
        .collect()
}

pub async fn import(client: &mut Client, from: &Path, wanted: Bringing<'_>, out: Out) -> Result<()> {
    let table = match wanted.into {
        Some(said) => Some(one(client, said).await?),
        None => None,
    };
    let name = from
        .file_name()
        .and_then(|n| n.to_str())
        .context("this file has no name")?;
    let bytes = tokio::fs::read(from)
        .await
        .with_context(|| from.display().to_string())?;
    let answer = client
        .request(
            Method::POST,
            &format!("/api/v1/tables/imports?file_name={}", part(name)),
        )
        .await?
        .header("content-type", "application/octet-stream")
        .body(bytes)
        .send()
        .await
        .context("the file could not be sent")?;
    let file: Value = client.checked(answer).await?.json().await?;
    let sheets = rows(&file["sheets"]);
    let (place, sheet) = match (wanted.sheet, sheets) {
        (_, []) => bail!("this file holds no table"),
        (None, [one]) => (0, one),
        (None, several) => {
            let names: Vec<String> = several.iter().map(|s| clean(text(s, "name"))).collect();
            bail!(
                "this file has several sheets: choose one with --sheet: {}",
                names.join(", ")
            )
        }
        (Some(said), several) => {
            let one = pick(several, said, "name", "name")?;
            (several.iter().position(|s| s == one).unwrap_or(0), one)
        }
    };
    let plan = plan(sheet, table.as_ref());
    ensure!(!plan.is_empty(), "no column of this file holds anything");
    let compare = match wanted.compare {
        Some(said) => {
            let low = said.trim().to_lowercase();
            let at = rows(&sheet["columns"])
                .iter()
                .position(|c| text(c, "name").trim().to_lowercase() == low)
                .with_context(|| format!("no column of the file is “{}”", clean(said)))?;
            Some(at)
        }
        None => None,
    };
    let named = wanted.name.unwrap_or_else(|| text(sheet, "name"));
    if !wanted.yes {
        for (column, goes) in &plan {
            let c = &sheet["columns"][column["from"].as_u64().unwrap_or_default() as usize];
            let sample = rows(&c["samples"])
                .first()
                .and_then(Value::as_str)
                .unwrap_or_default();
            eprintln!(
                "  {}: {goes}, such as “{}”",
                clean(text(c, "name")),
                short(sample, 40)
            );
        }
        let to = match &table {
            Some(t) => format!("into “{}”", clean(text(t, "name"))),
            None => format!("as a new table, “{}”", clean(named)),
        };
        if !ask::sure(&format!("Import {} rows {to}?", sheet["rows"]))? {
            client.delete(&import_at(&file)).await?;
            return Ok(());
        }
    }
    let mut import = client
        .post(
            &format!("{}/start", import_at(&file)),
            &json!({
                "sheet": place,
                "table_id": table.as_ref().map(|t| text(t, "id")),
                "name": if table.is_some() { None } else { Some(named) },
                "columns": plan.into_iter().map(|(c, _)| c).collect::<Vec<_>>(),
                "unique_by": compare,
            }),
        )
        .await?;
    // It ends by itself: the server gives an import that is silent up.
    while text(&import, "status") == "running" {
        tokio::time::sleep(Duration::from_secs(1)).await;
        import = client.get(&import_at(&import)).await?;
        if !out.json {
            eprint!("\r{} of {} rows", import["done"], import["total"]);
        }
    }
    if !out.json {
        eprintln!();
    }
    out.done(&import, &over(&import));
    ensure!(
        text(&import, "status") == "done",
        "the import did not go to its end: {}",
        clean(text(&import, "error_code")).replace('_', " ")
    );
    Ok(())
}

fn import_at(import: &Value) -> String {
    format!("/api/v1/tables/imports/{}", part(text(import, "id")))
}

/// What an import did, then what it could not keep.
fn over(import: &Value) -> String {
    let mut said: Vec<String> = [
        ("created", "added"),
        ("updated", "updated"),
        ("skipped", "left out"),
        ("emptied", "cells left empty"),
    ]
    .iter()
    .filter(|(key, _)| import[key].as_u64().unwrap_or_default() > 0)
    .map(|(key, word)| format!("{} {word}", import[key]))
    .collect();
    if said.is_empty() {
        said.push("Nothing new".into());
    }
    let mut text_ = said.join(", ");
    for note in rows(&import["notes"]) {
        let column = note["column"]
            .as_str()
            .map(|c| format!(", {}", clean(c)))
            .unwrap_or_default();
        let value = note["value"]
            .as_str()
            .map(|v| format!(" “{}”", short(v, 40)))
            .unwrap_or_default();
        text_.push_str(&format!(
            "\n  line {}{column}:{value} {}",
            note["row"],
            clean(text(note, "code")).replace('_', " ")
        ));
    }
    text_
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn table() -> Value {
        json!({ "id": "t", "fields": [
            { "key": "company", "name": "Company", "kind": "text", "options": {} },
            { "key": "pay", "name": "Pay", "kind": "money", "options": {} },
            { "key": "sent", "name": "Sent", "kind": "checkbox", "options": {} },
            { "key": "state", "name": "State", "kind": "choice",
              "options": { "choices": [{ "id": "a1", "name": "Waiting" }] } },
            { "key": "tags", "name": "Tags", "kind": "tags", "options": { "choices": [] } },
        ] })
    }

    #[test]
    fn a_value_is_read_as_its_column_takes_it() {
        let given = [
            "Company=Acme = Co",
            "pay=1200,5",
            "SENT=yes",
            "tags=a, b",
            "state=",
        ]
        .map(str::to_owned);
        assert_eq!(
            Value::Object(cells(&table(), &given).unwrap()),
            json!({ "company": "Acme = Co", "pay": 1200.5, "sent": true, "tags": ["a", "b"], "state": null })
        );
        for wrong in ["Company", "nowhere=1", "pay=much", "sent=perhaps"] {
            assert!(cells(&table(), &[wrong.to_owned()]).is_err(), "{wrong}");
        }
    }

    #[test]
    fn a_cell_says_names_and_not_ids() {
        let t = table();
        let said = |i: usize, v: Value| cell(&t["fields"][i], &v, &json!({ "p1": "Ana" }));
        assert_eq!(said(3, json!("a1")), "Waiting");
        assert_eq!(said(4, json!(["p1", "x"])), "Ana, x");
        assert_eq!(said(2, json!(false)), "no");
        assert_eq!(said(0, Value::Null), "");
    }

    #[test]
    fn a_column_of_a_file_goes_where_its_name_is() {
        let sheet = json!({ "columns": [
            { "name": "company ", "kind": "text", "filled": 2 },
            { "name": "Nothing", "kind": "text", "filled": 0 },
            { "name": "City", "kind": "choice", "filled": 2, "options": {} },
        ] });
        let into = plan(&sheet, Some(&table()));
        assert_eq!(into.len(), 2);
        assert_eq!(into[0].0["into"], "company");
        assert_eq!(
            (into[1].0["from"].as_u64(), &into[1].0["kind"]),
            (Some(2), &json!("choice"))
        );
        assert!(plan(&sheet, None).iter().all(|(c, _)| c["into"].is_null()));
    }
}
