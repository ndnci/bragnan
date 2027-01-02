//! Pages from a terminal (ADR-0260): see them, read what they hold, make one, add to it, take away, choose the one that opens
//! first, share it with people or with anyone on the web (ADR-0270).

use anyhow::{Context as _, Result, bail, ensure};
use bragnan_core::turns;
use reqwest::Method;
use serde_json::{Map, Value, json};

use crate::ask;
use crate::show::{clean, short};
use crate::things::{self, Out, pick, rows, tail, text, when};
use bragnan_paired::http::{Client, part};

const PAGES: &str = "/api/v1/pages";
const VALUES: &str = "/api/v1/values";
const HOME: &str = "/api/v1/home";
const KEPT: &str = "/api/v1/kept-texts";
const PUBLIC: &str = "/api/v1/me/public-pages";
const DOMAINS: &str = "/api/v1/me/page-domains";
const APIS: &str = "/api/v1/apis";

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
                seen_by(p),
                short(text(p, "name"), 60),
            ]
        })
        .collect();
    out.list(
        &all,
        &["ID", "WIDGETS", "CHANGED", "SEEN BY", "NAME"],
        table,
        "No page here. Make one: bragnan pages add <name> --start day",
    );
    Ok(())
}

/// Whose it is when it is not the caller's, or who else sees it.
fn seen_by(page: &Value) -> String {
    let owner = text(page, "owner");
    if !owner.is_empty() {
        return format!("from {}", short(owner, 24));
    }
    match (page["shared"] == true, page["on_the_web"] == true) {
        (_, true) => "anyone".into(),
        (true, false) => "others".into(),
        (false, false) => "you".into(),
    }
}

async fn one(client: &mut Client, said: &str) -> Result<Value> {
    let all = client.get(PAGES).await?;
    let id = text(pick(rows(&all), said, "id", "name")?, "id").to_owned();
    client.get(&at(&id)).await
}

/// What a tile shows, in one line.
fn holds(tile: &Value) -> String {
    let config = &tile["config"];
    let said = ["text", "app", "zone", "place", "day", "url", "table_id"]
        .iter()
        .map(|key| text(config, key))
        .find(|t| !t.is_empty())
        .unwrap_or_default();
    let title = text(tile, "title");
    let data = rows(&config["values"])
        .iter()
        .filter_map(Value::as_str)
        .collect::<Vec<_>>()
        .join(", ");
    let said = if said.is_empty() { data.as_str() } else { said };
    let said = if title.is_empty() { said } else { title };
    let steps = rows(&config["steps"])
        .iter()
        .map(|s| {
            [text(s, "day"), text(s, "time"), text(s, "text")]
                .into_iter()
                .filter(|t| !t.is_empty())
                .collect::<Vec<_>>()
                .join(" ")
        })
        .collect::<Vec<_>>();
    if text(tile, "kind") == "written" {
        return written_says(tile);
    }
    if text(tile, "kind") == "devices" {
        let home = &tile["home"];
        let problem = text(home, "problem");
        let all = if problem.is_empty() {
            rows(&home["devices"])
                .iter()
                .map(|d| format!("{}: {}", text(d, "name"), device_says(d)))
                .collect::<Vec<_>>()
                .join(", ")
        } else {
            home_problem(problem)
        };
        return if title.is_empty() {
            all
        } else {
            format!("{title}: {all}")
        };
    }
    if !steps.is_empty() {
        let steps = steps.join(", ");
        return short(
            &if title.is_empty() {
                steps
            } else {
                format!("{title}: {steps}")
            },
            120,
        );
    }
    let lines = rows(&config["items"]);
    if lines.is_empty() {
        return short(said, 70);
    }
    if text(tile, "kind") == "turns" {
        let now = turns::day(&today()).and_then(|day| turns::told(config, day));
        // Every account is closed or out of reach (ADR-0308).
        let nobody = || "nobody takes turns any more".to_owned();
        let whose = now.map_or_else(nobody, |(who, until, after)| {
            let until = until.map(|d| format!(" until {d}")).unwrap_or_default();
            let after = after.map(|a| format!(", then {a}")).unwrap_or_default();
            format!("{who}{until}{after}")
        });
        return short(&format!("{said}: {whose}"), 120);
    }
    // How far a checklist is, or what a poll says.
    let lines = lines
        .iter()
        .map(|l| {
            let n = rows(&tile["marks"])
                .iter()
                .filter(|m| m["item"] == l["id"])
                .count();
            match (text(tile, "kind"), n) {
                ("poll", n) => format!("{} {n}", text(l, "text")),
                (_, 0) => format!("☐ {}", text(l, "text")),
                _ => format!("☑ {}", text(l, "text")),
            }
        })
        .collect::<Vec<_>>()
        .join(", ");
    short(
        &if said.is_empty() {
            lines
        } else {
            format!("{said}: {lines}")
        },
        120,
    )
}

/// What a text kept up to date says, in one line, and why nothing new comes.
fn written_says(tile: &Value) -> String {
    let kept = &tile["kept"];
    let title = text(tile, "title");
    if kept.is_null() {
        return if title.is_empty() {
            "a text that only its owner reads".into()
        } else {
            title.to_owned()
        };
    }
    let words = text(&kept["last"], "text").split_whitespace();
    let mut says = words.collect::<Vec<_>>().join(" ").replace("**", "");
    if says.is_empty() {
        says = text(kept, "asks").to_owned();
    }
    if kept["writing"] == true {
        says.push_str(" (being written)");
    } else {
        says.push_str(match text(kept, "state") {
            "paused" => " (paused)",
            "gave_up" => " (paused: it kept failing)",
            "spent" => " (its limit of the month is spent)",
            _ => "",
        });
    }
    if title.is_empty() {
        says
    } else {
        format!("{title}: {says}")
    }
}

/// What a device of a home is at: `on, 60 %`, `heat, 19.5 °C, set to 20 °C`.
fn device_says(device: &Value) -> String {
    let unit = text(device, "unit");
    let with = |n: &Value| format!("{n} {unit}").trim_end().to_owned();
    let state = text(device, "state").replace('_', " ");
    let mut says = match text(device, "kind") {
        // When it was last pressed says nothing of it.
        "scene" | "button" if state != "unavailable" => vec!["ready".to_owned()],
        "sensor" => vec![format!("{state} {unit}").trim_end().to_owned()],
        _ => vec![state],
    };
    if device["level"].as_u64().is_some_and(|n| n > 0) {
        says.push(format!("{} %", device["level"]));
    }
    if device["current"].is_number() {
        says.push(with(&device["current"]));
    }
    if device["target"].is_number() {
        says.push(format!("set to {}", with(&device["target"])));
    }
    says.join(", ")
}

/// Why a home says nothing.
fn home_problem(code: &str) -> String {
    match code {
        "no_connection" => "the devices of somebody else's home".into(),
        "unreachable" | "timeout" => "Home Assistant does not answer".into(),
        other => format!("not read: {}", other.replace('_', " ")),
    }
}

/// Today, where this computer is.
fn today() -> String {
    jiff::Timestamp::now()
        .to_zoned_datetime(jiff::tz::TimeZone::system())
        .date()
        .to_string()
}

pub async fn show(client: &mut Client, said: &str, out: Out) -> Result<()> {
    let mut page = one(client, said).await?;
    let path = at(text(&page, "id"));
    for tile in page["tiles"].as_array_mut().into_iter().flatten() {
        if text(tile, "kind") == "habits" {
            let days = client
                .get(&format!("{path}/tiles/{}/habits", part(text(tile, "id"))))
                .await?;
            // As a tick of today, which is how a line says that it is done.
            tile["marks"] = rows(&tile["config"]["items"])
                .iter()
                .filter(|i| rows(&days["days"][text(i, "id")]).contains(&json!(today())))
                .map(|i| json!({ "item": i["id"] }))
                .collect();
        }
        if text(tile, "kind") == "written" {
            // That of somebody else is not read: the rest of the page is.
            let id = part(text(&tile["config"], "automation_id"));
            tile["kept"] = match client.get(&format!("{KEPT}/{id}")).await {
                Ok(mut read) => read["text"].take(),
                Err(_) => Value::Null,
            };
        }
        if text(tile, "kind") == "devices" {
            let of = &tile["config"];
            let ids = rows(&of["devices"])
                .iter()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join(",");
            tile["home"] = client
                .get(&format!(
                    "{HOME}/{}?devices={}",
                    part(text(of, "connection_id")),
                    part(&ids)
                ))
                .await?;
        }
    }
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

/// The city whose weather is wanted: the best known of that name.
async fn place(client: &mut Client, name: &str) -> Result<Value> {
    let found = client
        .get(&format!("/api/v1/weather/places?q={}", part(name)))
        .await?;
    rows(&found)
        .first()
        .cloned()
        .with_context(|| format!("no place is called “{}”", clean(name)))
}

/// `with`: `text=…`, `table=…`, `app=…`, `zone=…`, `city=…`, `link=…` (once for each), `day=…`, `minutes=…`, `file=…`,
/// `amount=…`, `from=EUR`, `into=USD,GBP`,
/// `data=…`, `where=column:data`, `title=…`, `colour=…`.
pub async fn put(client: &mut Client, said: &str, kind: &str, with: &[String], out: Out) -> Result<()> {
    let page = one(client, said).await?;
    // Read once, for the names of its devices.
    let mut home: Option<(String, Value)> = None;
    let mut tile = Map::from_iter([("kind".to_owned(), json!(kind))]);
    let mut config = Map::new();
    // A new text that is kept up to date, before the widget that shows it.
    let mut kept = Map::new();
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
            "ask" if kind == "written" => {
                kept.insert("asks".into(), json!(value));
            }
            "every" if kind == "written" => {
                let hours: u8 = value.trim().trim_end_matches('h').parse().ok().context(
                    "every= is a number of hours: 1, 2, 3, 6 or 12. For a time of the day, at=08:00",
                )?;
                kept.insert("hours".into(), json!(hours));
            }
            "at" if kind == "written" => {
                kept.insert("time".into(), json!(value.trim()));
            }
            "on" if kind == "written" => {
                let days: Vec<String> = value.split(',').map(|d| d.trim().to_uppercase()).collect();
                kept.insert("days".into(), json!(days));
            }
            "cap" if kind == "written" => {
                let most: f64 = value
                    .trim()
                    .replace(',', ".")
                    .parse()
                    .ok()
                    .filter(|n: &f64| n.is_finite() && *n > 0.0 && *n < 1e6)
                    .context("cap= is the most it may cost in a month, such as 1.50")?;
                kept.insert("monthly_budget_micros".into(), json!((most * 1e6).round() as i64));
            }
            "automation" if kind == "written" => {
                let all = client.get("/api/v1/automations").await?;
                let id = text(pick(rows(&all), value, "id", "name")?, "id").to_owned();
                config.insert("automation_id".into(), json!(id));
            }
            // Since when it is the turn of the one named by `first`.
            "day" if kind == "turns" => {
                config.entry("turn").or_insert_with(|| json!({}))["from"] = json!(value.trim());
            }
            "text" | "app" | "zone" | "day" | "chart" | "period" | "against" => {
                config.insert(key.trim().to_owned(), json!(value));
            }
            // What the widgets share (ADR-0285): the names of `bragnan pages data`.
            "data" => {
                let names: Vec<&str> = value
                    .split(',')
                    .map(str::trim)
                    .filter(|n| !n.is_empty())
                    .collect();
                let one = names.first().copied().unwrap_or_default();
                match kind {
                    "weather" => config.insert("place_value".into(), json!(one)),
                    "countdown" => config.insert("day_value".into(), json!(one)),
                    "currencies" => config.insert("amount_value".into(), json!(one)),
                    _ => config.insert("values".into(), json!(names)),
                };
            }
            "where" => {
                let (field, name) = value
                    .split_once(':')
                    .context("where is a column and the data it follows, such as where=City:destination")?;
                let all = config.entry("where").or_insert_with(|| json!([]));
                if let Some(all) = all.as_array_mut() {
                    all.push(json!({ "field": field.trim(), "value": name.trim() }));
                }
            }
            "amount" => {
                let amount: f64 = value.trim().parse().context("amount is a number, such as 100")?;
                config.insert("amount".into(), json!(amount));
            }
            "from" => {
                config.insert("currency".into(), json!(value.trim().to_uppercase()));
            }
            "into" => {
                let codes = value.split(',').map(|c| c.trim().to_uppercase());
                config.insert("into".into(), codes.filter(|c| !c.is_empty()).collect());
            }
            "minutes" => {
                let minutes: u32 = value.trim().parse().context("minutes is a number, such as 25")?;
                config.insert("minutes".into(), json!(minutes));
            }
            "file" => {
                config.insert("file_id".into(), json!(value.trim()));
            }
            "city" if kind == "map" => {
                let found = place(client, value).await?;
                let all = config.entry("places").or_insert_with(|| json!([]));
                if let Some(all) = all.as_array_mut() {
                    all.push(json!({ "name": found["name"], "lat": found["lat"], "lon": found["lon"] }));
                }
            }
            "step" => {
                let all = config.entry("steps").or_insert_with(|| json!([]));
                if let Some(all) = all.as_array_mut() {
                    all.push(step(value)?);
                }
            }
            // The days that tasks or the calendar keep to: today, tomorrow, week.
            "when" if matches!(kind, "tasks" | "agenda") => {
                config.insert("when".into(), json!(value.trim()));
            }
            "symbol" => {
                config.insert("symbol".into(), json!(value.trim()));
            }
            // The columns of the table a timeline reads.
            "when" => {
                config.insert("day_field".into(), json!(value.trim()));
            }
            "what" => {
                config.insert("what_field".into(), json!(value.trim()));
            }
            "note" => {
                config.insert("note_field".into(), json!(value.trim()));
            }
            // What a chart counts, and for each what.
            "by" => {
                config.insert("group_by".into(), json!(value.trim()));
            }
            "split" => {
                config.insert("split_by".into(), json!(value.trim()));
            }
            "measure" => {
                let (measure, field) = value.split_once(':').context(
                    "measure is sum, average, least or most, and a column, such as measure=sum:Price",
                )?;
                config.insert(
                    "measure".into(),
                    json!({ "field": field.trim(), "measure": measure.trim() }),
                );
            }
            // The page of a video or a sound, or the site a widget shows: whoever gives it wants to see it.
            "url" => {
                config.insert("url".into(), json!(value.trim()));
                if kind == "site" {
                    config.insert("outside".into(), json!(true));
                }
            }
            // Code, or the file that has it.
            "html" => {
                let code = if value.trim_start().starts_with('<') {
                    value.to_owned()
                } else {
                    std::fs::read_to_string(value.trim())
                        .with_context(|| format!("“{}” could not be read", clean(value.trim())))?
                };
                config.insert("html".into(), json!(code));
            }
            "coming" | "calendar" | "outside" => {
                config.insert(
                    key.trim().to_owned(),
                    json!(matches!(value.trim(), "yes" | "true" | "on")),
                );
            }
            "way" => {
                config.insert("way".into(), json!(value.trim()));
            }
            "many" => {
                config.insert(
                    "many".into(),
                    json!(matches!(value.trim(), "yes" | "true" | "on")),
                );
            }
            // Whoever gives the address wants it to be read.
            "feed" => {
                let feeds = config.entry("feeds").or_insert_with(|| json!([]));
                if let Some(feeds) = feeds.as_array_mut() {
                    feeds.push(json!(value.trim()));
                }
                config.insert("outside".into(), json!(true));
            }
            "space" => {
                let all = crate::spaces::shared(client).await?;
                let space = text(pick(&all, value, "id", "name")?, "id").to_owned();
                config.insert("space_id".into(), json!(space));
            }
            // A light of their home, by its name or as Home Assistant calls it (`light.kitchen`).
            "device" => {
                if home.is_none() {
                    home = Some(home_of(client).await?);
                }
                let Some((connection, all)) = &home else { continue };
                config.insert("connection_id".into(), json!(connection));
                let id = pick(rows(&all["devices"]), value, "id", "name")?["id"].clone();
                let devices = config.entry("devices").or_insert_with(|| json!([]));
                if let Some(devices) = devices.as_array_mut() {
                    devices.push(id);
                }
            }
            "folder" => {
                config.insert("folder_id".into(), json!(value.trim()));
            }
            "item" => {
                let all = config.entry("items").or_insert_with(|| json!([]));
                if let Some(all) = all.as_array_mut() {
                    all.push(match value.rsplit_once(':') {
                        Some((habit, times)) if kind == "habits" => {
                            let times: u32 = times.trim().parse().context(
                                "a habit some days of a week is its name and how many, such as item=Run:3",
                            )?;
                            json!({ "text": habit.trim(), "times": times })
                        }
                        _ => json!({ "text": value.trim() }),
                    });
                }
            }
            // Everyone who can open the page, or everyone in a shared space (ADR-0308).
            "group" => {
                let value = value.trim();
                let id = if value == "page" {
                    value.to_owned()
                } else {
                    let all = crate::spaces::shared(client).await?;
                    text(pick(&all, value, "id", "name")?, "id").to_owned()
                };
                let all = config.entry("with").or_insert_with(|| json!([]));
                if let Some(all) = all.as_array_mut() {
                    all.push(json!(id));
                }
            }
            // How turns go on.
            "every" => {
                config.insert("every".into(), json!(value.trim()));
            }
            "each" => {
                let each: u32 = value.trim().parse().context("each is a number, such as 2")?;
                config.insert("each".into(), json!(each));
            }
            // Whose turn it is, and since which day.
            "first" => {
                config.entry("turn").or_insert_with(|| json!({}))["first"] = json!(value.trim());
            }
            "button" => {
                let made = button(client, value).await?;
                let all = config.entry("buttons").or_insert_with(|| json!([]));
                if let Some(all) = all.as_array_mut() {
                    all.push(made);
                }
            }
            "city" => {
                let found = place(client, value).await?;
                config.insert("place".into(), found["name"].clone());
                config.insert("lat".into(), found["lat"].clone());
                config.insert("lon".into(), found["lon"].clone());
            }
            // The name comes first when there is one: `link=News https://example.com`.
            "link" => {
                let (name, url) = value
                    .trim()
                    .rsplit_once(char::is_whitespace)
                    .unwrap_or(("", value.trim()));
                let links = config.entry("links").or_insert_with(|| json!([]));
                if let Some(links) = links.as_array_mut() {
                    links.push(json!({ "name": name.trim(), "url": url }));
                }
            }
            other => bail!(
                "“{}” is not something a widget has: title, colour, text, table, app, zone, city, link, day, \
                 minutes, symbol, file, url, html, outside, data, where, chart, by, split, against, measure, period, way, step, when, what, note, coming, calendar, item, \
                 every, each, first, many, folder, feed, space, device, button, ask, at, on, cap or automation",
                clean(other)
            ),
        }
    }
    if kind == "written" && !config.contains_key("automation_id") {
        let kept = new_text(kept, tile.get("title"))?;
        let made = client.post(KEPT, &kept).await?;
        config.insert("automation_id".into(), made["text"]["automation_id"].clone());
    }
    tile.insert("config".into(), Value::Object(config));
    let now = client
        .post(&format!("{}/tiles", at(text(&page, "id"))), &Value::Object(tile))
        .await?;
    out.done(&now, &format!("Added to “{}”.", clean(text(&page, "name"))));
    Ok(())
}

/// A text to keep up to date, once all that it needs is there: every day at 8 when nothing is said of its rhythm.
fn new_text(mut kept: Map<String, Value>, title: Option<&Value>) -> Result<Value> {
    ensure!(
        kept.contains_key("asks"),
        "say what to write: --with ask=\"What is on in town this week\", or automation= for one of yours"
    );
    ensure!(
        kept.contains_key("monthly_budget_micros"),
        "say the most it may cost in a month: --with cap=1"
    );
    if !kept.contains_key("hours") {
        kept.entry("time").or_insert_with(|| json!("08:00"));
        kept.entry("days")
            .or_insert_with(|| json!(["MO", "TU", "WE", "TH", "FR", "SA", "SU"]));
    }
    if let Some(title) = title {
        kept.insert("name".into(), title.clone());
    }
    Ok(Value::Object(kept))
}

/// `2027-07-14 09:30 Train to Porto`: the day and the time may be left out.
fn step(said: &str) -> Result<Value> {
    let is = |word: &str, sign: char, parts: &[usize]| {
        let all: Vec<&str> = word.split(sign).collect();
        all.len() == parts.len()
            && all
                .iter()
                .zip(parts)
                .all(|(p, n)| p.len() == *n && p.chars().all(|c| c.is_ascii_digit()))
    };
    let mut made = Map::new();
    let mut rest = said.trim();
    for (key, sign, parts) in [("day", '-', &[4, 2, 2][..]), ("time", ':', &[2, 2][..])] {
        let word = rest.split_whitespace().next().unwrap_or_default();
        if !is(word, sign, parts) {
            break;
        }
        made.insert(key.into(), json!(word));
        rest = rest[word.len()..].trim_start();
    }
    ensure!(
        !rest.is_empty(),
        "a step says what happens, such as step=\"2027-07-14 09:30 Train to Porto\""
    );
    made.insert("text".into(), json!(rest));
    Ok(Value::Object(made))
}

/// `Name=page:Trip`, `Name=run:Morning news`, `Name=ask:What is left to do?` or `Name=data:guests+1`.
async fn button(client: &mut Client, said: &str) -> Result<Value> {
    let (name, rest) = said
        .split_once('=')
        .context("a button is its name and what it does, such as button=\"Trip=page:Trip\"")?;
    let (act, what) = rest.split_once(':').unwrap_or((rest, ""));
    let (name, what) = (name.trim(), what.trim());
    Ok(match act.trim() {
        "page" => json!({ "name": name, "act": "page", "page_id": one(client, what).await?["id"] }),
        "run" => {
            let all = client.get("/api/v1/automations").await?;
            let id = text(pick(rows(&all), what, "id", "name")?, "id");
            json!({ "name": name, "act": "automation", "automation_id": id })
        }
        "ask" => json!({ "name": name, "act": "ask", "text": what }),
        "data" => {
            // `guests+1` and `guests-1` add, `guests=30` puts, and `music` alone turns a yes or no.
            if let Some((data, set)) = what.split_once('=') {
                let data = data.trim();
                let kind = data_kind(client, data).await?;
                json!({ "name": name, "act": "value", "value": data, "set": typed(client, &kind, set).await? })
            } else if let Some(at) = what.rfind(['+', '-']) {
                let add: f64 = what[at..]
                    .replace(' ', "")
                    .parse()
                    .context("add a number, such as guests+1")?;
                json!({ "name": name, "act": "value", "value": what[..at].trim(), "add": add })
            } else {
                json!({ "name": name, "act": "value", "value": what })
            }
        }
        other => bail!(
            "“{}” is not what a button does: page, run, ask or data",
            clean(other)
        ),
    })
}

async fn data_kind(client: &mut Client, name: &str) -> Result<String> {
    let all = client.get(VALUES).await?;
    rows(&all)
        .iter()
        .find(|v| text(v, "name") == name)
        .map(|v| text(v, "kind").to_owned())
        .with_context(|| format!("there is no data “{}”", clean(name)))
}

/// What is done with one line.
#[derive(Clone, Copy, PartialEq)]
pub enum Act {
    On,
    Off,
    New,
    Remove,
}

/// What a press on a widget of turns does: done, skip, or swap with somebody.
pub async fn turn(
    client: &mut Client,
    said: &str,
    tile: &str,
    act: &str,
    with: Option<&str>,
    out: Out,
) -> Result<()> {
    let page = one(client, said).await?;
    let tile = pick(rows(&page["tiles"]), tile, "id", "title")?;
    // Whether they are told of their own turns: it changes nothing for the others.
    if let Some(on) = match act {
        "tell" => Some(true),
        "quiet" => Some(false),
        _ => None,
    } {
        ensure!(tile["told"].is_boolean(), "you do not take turns in this widget");
        let path = format!(
            "{}/tiles/{}/turn-notices",
            at(text(&page, "id")),
            part(text(tile, "id"))
        );
        let now = client
            .call(Method::PUT, &path, Some(&json!({ "on": on })))
            .await?;
        out.done(
            &now,
            if on {
                "You are told when it is your turn"
            } else {
                "You are no longer told when it is your turn"
            },
        );
        return Ok(());
    }
    let mut body = json!({ "turn": act, "day": today() });
    if let Some(who) = with {
        body["with"] = pick(rows(&tile["config"]["items"]), who, "id", "text")?["id"].clone();
    }
    let id = text(tile, "id").to_owned();
    let path = format!("{}/tiles/{}/items", at(text(&page, "id")), part(&id));
    let now = client.call(Method::PATCH, &path, Some(&body)).await?;
    let shows = rows(&now["tiles"])
        .iter()
        .find(|t| text(t, "id") == id)
        .map(holds)
        .unwrap_or_default();
    out.done(&now, &shows);
    Ok(())
}

/// The Home Assistant they connected, and its devices.
async fn home_of(client: &mut Client) -> Result<(String, Value)> {
    let apis = client.get(APIS).await?;
    let id = rows(&apis)
        .iter()
        .find(|a| text(&a["setup"], "service") == "homeassistant")
        .map(|a| text(a, "id").to_owned())
        .context("no Home Assistant is connected: connect it on the web, in My Bragnan, APIs")?;
    let home = client.get(&format!("{HOME}/{}", part(&id))).await?;
    let problem = text(&home, "problem");
    ensure!(problem.is_empty(), "{}", home_problem(problem));
    Ok((id, home))
}

/// What is asked of a device, as it is typed: `off`, `40%`, `20.5` degrees.
fn command(said: &str) -> Result<Value> {
    let said = said.trim();
    if let Some(level) = said.strip_suffix('%') {
        let level: u8 = level
            .trim()
            .parse()
            .ok()
            .filter(|n| *n <= 100)
            .context("a level goes from 0% to 100%")?;
        return Ok(json!({ "action": "level", "value": level }));
    }
    if let Ok(degrees) = said.parse::<f64>() {
        ensure!(
            degrees.is_finite(),
            "a temperature is a number of degrees, such as 20.5"
        );
        return Ok(json!({ "action": "temperature", "value": degrees }));
    }
    ensure!(
        [
            "on", "off", "open", "close", "stop", "lock", "unlock", "run", "play", "pause"
        ]
        .contains(&said),
        "“{}” is not something a device does: on, off, open, close, stop, lock, unlock, run, play, pause, a level \
         such as 40% or degrees such as 20.5",
        clean(said)
    );
    Ok(json!({ "action": said }))
}

/// What lets somebody in, which is asked first as on a page.
fn lets_in(device: &Value, action: &str) -> bool {
    action == "unlock"
        || (text(device, "kind") == "cover"
            && ["garage", "door", "gate"].contains(&text(device, "class"))
            && matches!(action, "open" | "level"))
}

/// Commands a device that a widget shows, as a press on the page does.
pub async fn press(
    client: &mut Client,
    said: &str,
    tile: &str,
    device: &str,
    act: &str,
    yes: bool,
    out: Out,
) -> Result<()> {
    let mut body = command(act)?;
    let page = one(client, said).await?;
    let tile = pick(rows(&page["tiles"]), tile, "id", "title")?;
    ensure!(
        text(tile, "kind") == "devices",
        "this widget shows no device of a home"
    );
    let ids = rows(&tile["config"]["devices"])
        .iter()
        .filter_map(Value::as_str)
        .collect::<Vec<_>>()
        .join(",");
    let at = format!("{HOME}/{}", part(text(&tile["config"], "connection_id")));
    let home = client.get(&format!("{at}?devices={}", part(&ids))).await?;
    let problem = text(&home, "problem");
    ensure!(problem.is_empty(), "{}", home_problem(problem));
    ensure!(
        home["commands"] == true,
        "your connection to Home Assistant only reads: let it change things on the web, in My Bragnan, APIs"
    );
    let device = pick(rows(&home["devices"]), device, "id", "name")?;
    let name = clean(text(device, "name"));
    if !yes && lets_in(device, text(&body, "action")) {
        ensure!(
            ask::sure(&format!("“{name}”: {act}? Whoever is there can come in."))?,
            "nothing was done"
        );
    }
    body["device"] = device["id"].clone();
    let did = client.post(&format!("{at}/command"), &body).await?;
    let problem = text(&did, "problem");
    ensure!(
        problem.is_empty(),
        "“{name}” did not do it: {}",
        match text(&did, "said") {
            "" => home_problem(problem),
            why => clean(why),
        }
    );
    out.done(&did, &format!("“{name}”: {}.", clean(act.trim())));
    Ok(())
}

/// Ticks a line of a checklist or a habit, votes in a poll, or writes or takes away a line.
pub async fn tick(client: &mut Client, said: &str, tile: &str, line: &str, act: Act, out: Out) -> Result<()> {
    let page = one(client, said).await?;
    let tile = pick(rows(&page["tiles"]), tile, "id", "title")?;
    let body = if act == Act::New {
        json!({ "add": line })
    } else {
        let item = pick(rows(&tile["config"]["items"]), line, "id", "text")?;
        match act {
            Act::Remove => json!({ "item": item["id"], "remove": true }),
            _ if text(tile, "kind") == "habits" => {
                json!({ "item": item["id"], "on": act == Act::On, "day": today() })
            }
            _ => json!({ "item": item["id"], "on": act == Act::On }),
        }
    };
    let path = format!("{}/tiles/{}/items", at(text(&page, "id")), part(text(tile, "id")));
    let now = client.call(Method::PATCH, &path, Some(&body)).await?;
    let done = match act {
        Act::On => "Ticked",
        Act::Off => "Taken back",
        Act::New => "Added",
        Act::Remove => "Taken away",
    };
    out.done(&now, &format!("{done}: {}.", clean(line)));
    Ok(())
}

/// What one is worth, in one line.
fn worth(value: &Value) -> String {
    let now = &value["value"];
    let place = |p: &Value| text(p, "name").to_owned();
    match text(value, "kind") {
        _ if value["problem"].is_string() => "cannot be computed".into(),
        _ if now.is_null() && value["reading"]["problem"].is_string() => {
            format!("not read: {}", text(&value["reading"], "problem"))
        }
        _ if now.is_null() => String::new(),
        "place" => place(now),
        "places" => rows(now).iter().map(place).collect::<Vec<_>>().join(", "),
        "switch" => if now == true { "yes" } else { "no" }.into(),
        "number" => format!("{now} {}", text(&value["shape"], "unit"))
            .trim()
            .to_owned(),
        _ => now.as_str().unwrap_or_default().to_owned(),
    }
}

/// What the widgets of pages share, or those of one page only.
pub async fn data(client: &mut Client, said: Option<&str>, out: Out) -> Result<()> {
    let address = match said {
        Some(said) => format!("{VALUES}?page={}", part(text(&one(client, said).await?, "id"))),
        None => VALUES.to_owned(),
    };
    let all = client.get(&address).await?;
    let table = rows(&all)
        .iter()
        .map(|v| {
            vec![
                text(v, "name").to_owned(),
                text(v, "kind").to_owned(),
                short(&worth(v), 50),
                match text(&v["source"], "from") {
                    "" => "typed",
                    "api" => "an API",
                    _ => "computed",
                }
                .to_owned(),
                short(text(v, "label"), 40),
            ]
        })
        .collect();
    out.list(
        &all,
        &["NAME", "KIND", "VALUE", "COMES FROM", "LABEL"],
        table,
        "No data here. Make some: bragnan pages set Guests 4 --kind number",
    );
    Ok(())
}

/// What `bragnan pages set` is told besides the name and the value.
pub struct Datum {
    pub kind: Option<String>,
    pub unit: Option<String>,
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub choices: Vec<String>,
    pub formula: Option<String>,
    pub api: Option<FromApi>,
    pub on: Vec<String>,
}

/// Where in an API it is read.
pub struct FromApi {
    pub name: String,
    pub path: String,
    pub at: String,
    pub every: u32,
}

/// Reads one again in its API, now.
pub async fn read(client: &mut Client, said: &str, out: Out) -> Result<()> {
    let all = client.get(VALUES).await?;
    let v = pick(rows(&all), said, "name", "label")?;
    if text(&v["source"], "from") != "api" {
        bail!("“{}” is not read in an API", clean(said));
    }
    let at = format!("{VALUES}/{}/read", part(text(v, "id")));
    let now = client.post(&at, &json!({ "pressed": true })).await?;
    if let Some(problem) = now["reading"]["problem"].as_str() {
        bail!("it could not be read: {}", clean(problem));
    }
    out.done(
        &now,
        &format!("{}: {}.", clean(text(&now, "label")), clean(&worth(&now))),
    );
    Ok(())
}

/// What was typed, as this kind wants it; nothing typed empties it.
async fn typed(client: &mut Client, kind: &str, said: &str) -> Result<Value> {
    let said = said.trim();
    Ok(match kind {
        _ if said.is_empty() => Value::Null,
        "number" => {
            let n: f64 = said.parse().context("this data is a number, such as 4 or 12.5")?;
            json!(n)
        }
        "switch" => match said.to_lowercase().as_str() {
            "yes" | "on" | "true" => json!(true),
            "no" | "off" | "false" => json!(false),
            _ => bail!("this data is yes or no"),
        },
        "place" => {
            let found = place(client, said).await?;
            json!({ "name": found["name"], "lat": found["lat"], "lon": found["lon"] })
        }
        "places" => {
            let mut all = Vec::new();
            for name in said.split(';').map(str::trim).filter(|n| !n.is_empty()) {
                let found = place(client, name).await?;
                all.push(json!({ "name": found["name"], "lat": found["lat"], "lon": found["lon"] }));
            }
            json!(all)
        }
        _ => json!(said),
    })
}

/// Changes what one is worth, or makes it when `--kind` says what it is.
pub async fn set(client: &mut Client, said: &str, value: Option<&str>, how: Datum, out: Out) -> Result<()> {
    let all = client.get(VALUES).await?;
    let known = rows(&all)
        .iter()
        .find(|v| text(v, "name") == said || text(v, "label").to_lowercase() == said.to_lowercase());
    let kind = match (known, how.kind.as_deref()) {
        (Some(v), _) => text(v, "kind").to_owned(),
        (None, Some(kind)) => kind.to_owned(),
        (None, None) => bail!(
            "there is no data “{}”. To make it, say what it is: --kind number, text, date, choice, switch, place or places",
            clean(said)
        ),
    };
    let mut body = Map::new();
    if let Some(value) = value {
        body.insert("value".into(), typed(client, &kind, value).await?);
    }
    if let Some(formula) = &how.formula {
        let source = Some(formula.trim()).filter(|f| !f.is_empty());
        body.insert(
            "source".into(),
            source.map_or(Value::Null, |f| json!({ "from": "formula", "formula": f })),
        );
    }
    if let Some(from) = &how.api {
        let apis = client.get("/api/v1/apis").await?;
        let api = pick(rows(&apis), &from.name, "slug", "name")?;
        let source = json!({ "from": "api", "connection_id": api["id"], "path": from.path, "pointer": from.at,
                             "every": from.every });
        body.insert("source".into(), source);
    }
    if how.unit.is_some() || how.min.is_some() || how.max.is_some() || !how.choices.is_empty() {
        let mut shape = known
            .and_then(|v| v["shape"].as_object().cloned())
            .unwrap_or_default();
        let told = [
            ("unit", how.unit.map(|u| json!(u))),
            ("min", how.min.map(|n| json!(n))),
            ("max", how.max.map(|n| json!(n))),
            ("choices", (!how.choices.is_empty()).then(|| json!(how.choices))),
        ];
        for (key, value) in told {
            if let Some(value) = value {
                shape.insert(key.into(), value);
            }
        }
        body.insert("shape".into(), Value::Object(shape));
    }
    if !how.on.is_empty() {
        let mut ids = Vec::new();
        for name in &how.on {
            ids.push(text(&one(client, name).await?, "id").to_owned());
        }
        body.insert("everywhere".into(), json!(false));
        body.insert("pages".into(), json!(ids));
    }
    ensure!(
        !body.is_empty() || known.is_none(),
        "say what it is worth, or what to change"
    );
    let now = match known {
        Some(v) => {
            let at = format!("{VALUES}/{}", part(text(v, "id")));
            client
                .call(Method::PATCH, &at, Some(&Value::Object(body)))
                .await?
        }
        None => {
            body.insert("label".into(), json!(said));
            body.insert("kind".into(), json!(kind));
            client.post(VALUES, &Value::Object(body)).await?
        }
    };
    let worth = worth(&now);
    out.done(
        &now,
        &format!(
            "“{}” ({}): {}",
            clean(text(&now, "label")),
            clean(text(&now, "name")),
            if worth.is_empty() {
                "empty".into()
            } else {
                clean(&worth)
            }
        ),
    );
    Ok(())
}

pub async fn forget(client: &mut Client, said: &str, yes: bool, out: Out) -> Result<()> {
    let all = client.get(VALUES).await?;
    let v = rows(&all)
        .iter()
        .find(|v| text(v, "name") == said || text(v, "label").to_lowercase() == said.to_lowercase())
        .with_context(|| format!("there is no data “{}”", clean(said)))?;
    let label = clean(text(v, "label"));
    let pages = rows(&v["used_on"]).len();
    if !yes
        && !ask::sure(&format!(
            "Delete “{label}”, which {pages} page(s) use? This cannot be undone."
        ))?
    {
        bail!("nothing was deleted");
    }
    client
        .delete(&format!("{VALUES}/{}", part(text(v, "id"))))
        .await?;
    out.done(&json!({ "deleted": v["id"] }), &format!("Deleted “{label}”."));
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

/// What opens when the person comes to Bragnan: this page, or the home screen without one.
pub async fn first(client: &mut Client, said: Option<&str>, out: Out) -> Result<()> {
    let page = match said {
        Some(said) => Some(one(client, said).await?),
        None => None,
    };
    let id = page.as_ref().map(|p| text(p, "id")).unwrap_or_default();
    let me = client
        .call(
            Method::PATCH,
            "/api/v1/me",
            Some(&json!({ "preferences": { "first_page": id } })),
        )
        .await?;
    let done = page.as_ref().map_or_else(
        || "The home screen opens first.".to_owned(),
        |p| format!("“{}” opens first.", clean(text(p, "name"))),
    );
    out.done(&me["user"], &done);
    Ok(())
}

/// A picture behind a page (ADR-0266), of Files or ready to use, how it is shown, or none any more.
pub async fn picture(
    client: &mut Client,
    said: &str,
    file: Option<&str>,
    mut looks: Value,
    out: Out,
) -> Result<()> {
    let page = one(client, said).await?;
    let name = clean(text(&page, "name"));
    let path = format!("{}/picture", at(text(&page, "id")));
    if file == Some("none") {
        let now = client.delete(&path).await?;
        out.done(&now, &format!("“{name}” has its colour again."));
        return Ok(());
    }
    if let Some(file) = file {
        looks["file_id"] = things::file(client, file).await?["id"].clone();
    } else {
        ensure!(
            looks
                .as_object()
                .is_some_and(|l| l.values().any(|v| !v.is_null())),
            "name a picture of Files, none, a photo that is ready with --ready, or how it is shown: --fit, --blur, --veil"
        );
        ensure!(
            !page["picture"].is_null() || !looks["ready"].is_null(),
            "“{name}” has no picture: name one of Files, or one that is ready with --ready"
        );
    }
    let now = client.put(&path, &looks).await?;
    out.done(&now, &format!("Changed the picture behind “{name}”."));
    Ok(())
}

pub async fn history(client: &mut Client, said: &str, out: Out) -> Result<()> {
    let page = one(client, said).await?;
    let all = client.get(&format!("{}/versions", at(text(&page, "id")))).await?;
    let changes = rows(&all)
        .iter()
        .enumerate()
        .map(|(n, v)| vec![(n + 1).to_string(), when(v, "changed_at"), clean(&did(v))])
        .collect::<Vec<_>>();
    let some = !changes.is_empty();
    out.list(
        &all,
        &["#", "WHEN", "CHANGE"],
        changes,
        "Nothing changed on this page lately.",
    );
    if some && !out.json {
        eprintln!(
            "\nPut it back as it was before one: bragnan pages back {} <number>",
            clean(said)
        );
    }
    Ok(())
}

/// Who made a change, and what it did.
fn did(version: &Value) -> String {
    let who = match (version["by"].as_str(), version["by_agent"] == true) {
        (None, true) => "Bragnan".to_owned(),
        (None, false) => "you".to_owned(),
        (Some(""), _) => "somebody who left".to_owned(),
        (Some(name), true) => format!("Bragnan, for {name}"),
        (Some(name), false) => name.to_owned(),
    };
    if version["going_back"] == true {
        return format!("{who}: went back to an earlier version");
    }
    let change = &version["change"];
    let mut said: Vec<String> = ["added", "removed", "changed", "moved"]
        .iter()
        .filter_map(|what| {
            let n = change[*what].as_u64().filter(|n| *n > 0)?;
            Some(format!(
                "{n} {} {what}",
                if n == 1 { "widget" } else { "widgets" }
            ))
        })
        .collect();
    if change["looks"] == true {
        said.push("name or looks changed".into());
    }
    format!("{who}: {}", said.join(", "))
}

pub async fn back(client: &mut Client, said: &str, change: usize, out: Out) -> Result<()> {
    let page = one(client, said).await?;
    let versions = format!("{}/versions", at(text(&page, "id")));
    let all = client.get(&versions).await?;
    let version = change
        .checked_sub(1)
        .and_then(|n| rows(&all).get(n))
        .with_context(|| {
            format!(
                "there is no change {change}: see bragnan pages history {}",
                clean(said)
            )
        })?;
    let now = client
        .post(
            &format!("{versions}/{}/restore", part(text(version, "id"))),
            &json!({}),
        )
        .await?;
    out.done(
        &now,
        &format!(
            "“{}” is back as it was. bragnan pages back {} 1 takes this back.",
            clean(text(&now, "name")),
            clean(said)
        ),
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

/// People and spaces under one name for their id, whichever it is.
fn who(all: &Value) -> Vec<Value> {
    rows(all)
        .iter()
        .map(|one| {
            let mut one = one.clone();
            let id = [text(&one, "workspace_id"), text(&one, "user_id")]
                .into_iter()
                .find(|id| !id.is_empty())
                .unwrap_or_default()
                .to_owned();
            one["who"] = json!(id);
            one
        })
        .collect()
}

/// Who sees a page, and who it can be shared with.
pub async fn shares(client: &mut Client, said: &str, out: Out) -> Result<()> {
    let page = one(client, said).await?;
    let all = client.get(&format!("{}/shares", at(text(&page, "id")))).await?;
    let line = |one: &Value, may: &str| {
        let kind = if text(one, "workspace_id").is_empty() {
            "person"
        } else {
            "space"
        };
        vec![
            tail(text(one, "who")),
            kind.to_owned(),
            may.to_owned(),
            short(text(one, "name"), 60),
        ]
    };
    let shared = who(&all["shares"]);
    let table = shared
        .iter()
        .map(|s| {
            let may = if s["can_change"] == true { "change" } else { "see" };
            line(s, may)
        })
        .chain(who(&all["candidates"]).iter().map(|c| line(c, "-")))
        .collect();
    out.list(
        &all,
        &["ID", "KIND", "MAY", "NAME"],
        table,
        "Nobody to share it with yet: a page is shared with the people of your shared spaces.",
    );
    Ok(())
}

pub async fn share(client: &mut Client, said: &str, with: &str, change: bool, out: Out) -> Result<()> {
    let page = one(client, said).await?;
    let path = format!("{}/shares", at(text(&page, "id")));
    let all = client.get(&path).await?;
    let mut known = who(&all["shares"]);
    known.extend(who(&all["candidates"]));
    let them = pick(&known, with, "who", "name")?;
    let asked = json!({
        "user_id": them["user_id"],
        "workspace_id": them["workspace_id"],
        "can_change": change,
    });
    let now = client.put(&path, &asked).await?;
    let may = if change { "see and change" } else { "see" };
    out.done(
        &now,
        &format!(
            "{} can {may} “{}”.",
            short(text(them, "name"), 60),
            clean(text(&page, "name"))
        ),
    );
    Ok(())
}

pub async fn stop_sharing(client: &mut Client, said: &str, with: &str, out: Out) -> Result<()> {
    let page = one(client, said).await?;
    let path = format!("{}/shares", at(text(&page, "id")));
    let all = client.get(&path).await?;
    let shared = who(&all["shares"]);
    let them = pick(&shared, with, "who", "name")?;
    client
        .delete(&format!("{path}/{}", part(text(them, "id"))))
        .await?;
    out.done(
        them,
        &format!(
            "{} no longer sees “{}”.",
            short(text(them, "name"), 60),
            clean(text(&page, "name"))
        ),
    );
    Ok(())
}

pub async fn leave(client: &mut Client, said: &str, out: Out) -> Result<()> {
    let page = one(client, said).await?;
    client
        .post(&format!("{}/leave", at(text(&page, "id"))), &json!({}))
        .await?;
    out.done(
        &json!({ "left": page["id"] }),
        &format!("“{}” is off your list.", clean(text(&page, "name"))),
    );
    Ok(())
}

/// The pages on the web.
pub async fn on_the_web(client: &mut Client, out: Out) -> Result<()> {
    let all = client.get(PUBLIC).await?;
    let table = rows(&all)
        .iter()
        .map(|p| {
            let until = match text(p, "expires_at") {
                "" => "taken off".into(),
                _ => when(p, "expires_at"),
            };
            vec![
                short(text(p, "name"), 40),
                when(p, "created_at"),
                until,
                p["opened"].to_string(),
                if p["locked"] == true { "yes" } else { "no" }.into(),
                clean(text(p, "url")),
            ]
        })
        .collect();
    out.list(
        &all,
        &["PAGE", "SINCE", "UNTIL", "OPENED", "PASSWORD", "ADDRESS"],
        table,
        "None of your pages is on the web.",
    );
    Ok(())
}

/// How a page is on the web; what is not said stays as it was.
pub struct Web {
    pub follow: Option<bool>,
    pub password: bool,
    pub no_password: bool,
    pub listed: Option<bool>,
    pub until: Option<String>,
    pub domain: Option<String>,
    pub stop: bool,
}

/// Puts a page on the web as it is now, or takes it off.
pub async fn web(client: &mut Client, said: &str, how: Web, out: Out) -> Result<()> {
    let page = one(client, said).await?;
    let path = format!("{}/public", at(text(&page, "id")));
    let name = short(text(&page, "name"), 60);
    if how.stop {
        client.delete(&path).await?;
        out.done(&page, &format!("Taken off the web: {name}"));
        return Ok(());
    }
    let all = client.get(PUBLIC).await?;
    let before = rows(&all).iter().find(|p| p["page_id"] == page["id"]);
    let was = |field: &str| before.is_some_and(|p| p[field] == true);
    let until = match how.until.as_deref().map(str::trim) {
        Some("never") => Value::Null,
        Some(day) => {
            time::Date::parse(day, time::macros::format_description!("[year]-[month]-[day]"))
                .context("--until takes a day such as 2027-07-14, or never")?;
            json!(format!("{day}T23:59:00Z"))
        }
        None => before.map_or(Value::Null, |p| p["expires_at"].clone()),
    };
    let password = if how.password {
        Some(ask::password("Password for the visitors: ")?)
    } else {
        None
    };
    let domain = match how.domain.as_deref().map(str::trim) {
        Some("none") => Value::Null,
        Some(name) => {
            let kept = client.get(DOMAINS).await?;
            let kept = rows(&kept);
            if kept.is_empty() {
                bail!(
                    "No domain is kept for pages here: an administrator does it in Administration, Domains."
                );
            }
            pick(kept, name, "domain", "domain")?["id"].clone()
        }
        None => before.map_or(Value::Null, |p| p["domain_id"].clone()),
    };
    let locked = !how.no_password && (how.password || was("locked"));
    let asked = json!({
        "follows": how.follow.unwrap_or_else(|| was("follows")),
        "locked": locked,
        "password": password,
        "listed": how.listed.unwrap_or_else(|| was("listed") && !locked),
        "expires_at": until,
        "domain_id": domain,
    });
    let there = client.put(&path, &asked).await?;
    let as_it_is = if there["follows"] == true {
        "and sees each change you make"
    } else {
        "as it is now"
    };
    let mut lines = vec![
        clean(text(&there, "url")),
        format!("Anyone who has this address opens {name} without an account, {as_it_is}."),
        "Your tasks, your emails and what else is yours alone stay out of it.".into(),
    ];
    if there["locked"] == true {
        lines.push("It asks for the password.".into());
    }
    if there["domain"].is_string() && there["domain_reached"] != true {
        lines.push(format!(
            "{} does not lead to Bragnan now: give people the address above until it does.",
            clean(text(&there, "domain"))
        ));
    }
    out.done(&there, &lines.join("\n"));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_step_is_read_as_it_is_typed() {
        for (typed, read) in [
            (
                "2027-07-14 09:30 Train to Porto",
                json!({ "day": "2027-07-14", "time": "09:30", "text": "Train to Porto" }),
            ),
            (
                " 2027-07-14  Tower ",
                json!({ "day": "2027-07-14", "text": "Tower" }),
            ),
            ("Buy a map", json!({ "text": "Buy a map" })),
            ("09:30 is early", json!({ "text": "09:30 is early" })),
        ] {
            assert_eq!(step(typed).ok(), Some(read), "{typed}");
        }
        assert!(step("2027-07-14 09:30").is_err());
        assert!(step("  ").is_err());
    }

    #[test]
    fn what_is_asked_of_a_device_is_read_as_it_is_typed() {
        for (typed, read) in [
            ("off", json!({ "action": "off" })),
            (" 40% ", json!({ "action": "level", "value": 40 })),
            ("20.5", json!({ "action": "temperature", "value": 20.5 })),
        ] {
            assert_eq!(command(typed).ok(), Some(read), "{typed}");
        }
        for wrong in ["140%", "-1%", "explode", "", "inf"] {
            assert!(command(wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn a_text_kept_up_to_date_needs_a_request_and_a_cap() {
        let of = |v: Value| v.as_object().cloned().unwrap_or_default();
        assert!(new_text(of(json!({ "monthly_budget_micros": 1 })), None).is_err());
        assert!(new_text(of(json!({ "asks": "News" })), None).is_err());
        let daily = new_text(
            of(json!({ "asks": "News", "monthly_budget_micros": 1 })),
            Some(&json!("Town")),
        )
        .unwrap_or_default();
        assert_eq!(
            (&daily["time"], &daily["name"]),
            (&json!("08:00"), &json!("Town"))
        );
        assert_eq!(rows(&daily["days"]).len(), 7);
        let hourly = new_text(
            of(json!({ "asks": "News", "hours": 2, "monthly_budget_micros": 1 })),
            None,
        )
        .unwrap_or_default();
        assert!(hourly["time"].is_null() && hourly["hours"] == 2);
    }

    #[test]
    fn a_text_kept_up_to_date_is_told_in_a_line() {
        let tile = |kept: Value| json!({ "kind": "written", "title": null, "config": {}, "kept": kept });
        let text = |state: &str| json!({ "asks": "News", "state": state, "last": { "text": "**Town**\n\n- A market" } });
        assert_eq!(holds(&tile(text("on"))), "Town - A market");
        assert_eq!(holds(&tile(text("paused"))), "Town - A market (paused)");
        assert_eq!(
            holds(&tile(json!({ "asks": "News", "state": "on", "writing": true }))),
            "News (being written)"
        );
        assert_eq!(holds(&tile(Value::Null)), "a text that only its owner reads");
    }

    #[test]
    fn what_lets_somebody_in_is_asked_first() {
        let cover = |class: &str| json!({ "kind": "cover", "class": class });
        assert!(lets_in(&json!({ "kind": "lock" }), "unlock"));
        assert!(lets_in(&cover("garage"), "open") && lets_in(&cover("gate"), "level"));
        assert!(!lets_in(&json!({ "kind": "lock" }), "lock"));
        assert!(!lets_in(&cover("shutter"), "open") && !lets_in(&cover("garage"), "close"));
    }

    #[test]
    fn a_home_is_told_in_a_line() {
        let tile = json!({
            "kind": "devices",
            "title": null,
            "config": {},
            "home": { "devices": [
                { "name": "Lamp", "kind": "light", "state": "on", "level": 60 },
                { "name": "Heating", "kind": "climate", "state": "heat", "current": 19.5, "target": 20.0, "unit": "°C" },
                { "name": "Garden", "kind": "sensor", "state": "12.4", "unit": "°C" },
                { "name": "Night", "kind": "scene", "state": "unknown" },
            ] },
        });
        assert_eq!(
            holds(&tile),
            "Lamp: on, 60 %, Heating: heat, 19.5 °C, set to 20.0 °C, Garden: 12.4 °C, Night: ready"
        );
        let other = json!({ "kind": "devices", "title": "Home", "config": {}, "home": { "problem": "no_connection" } });
        assert_eq!(holds(&other), "Home: the devices of somebody else's home");
    }
}
