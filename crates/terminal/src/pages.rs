//! Pages from a terminal (ADR-0260): see them, read what they hold, make one, add to it, take away, choose the one that opens
//! first, share it with people or with anyone on the web (ADR-0270).

use anyhow::{Context as _, Result, bail, ensure};
use reqwest::Method;
use serde_json::{Map, Value, json};

use crate::ask;
use crate::show::{clean, short};
use crate::things::{self, Out, pick, rows, tail, text, when};
use bragnan_paired::http::{Client, part};

const PAGES: &str = "/api/v1/pages";
const PUBLIC: &str = "/api/v1/me/public-pages";
const DOMAINS: &str = "/api/v1/me/page-domains";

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
    let said = ["text", "app", "zone", "place", "day", "table_id"]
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
/// `title=…`, `colour=…`.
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
            "text" | "app" | "zone" | "day" => {
                config.insert(key.trim().to_owned(), json!(value));
            }
            "minutes" => {
                let minutes: u32 = value.trim().parse().context("minutes is a number, such as 25")?;
                config.insert("minutes".into(), json!(minutes));
            }
            "file" => {
                config.insert("file_id".into(), json!(value.trim()));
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
                 minutes or file",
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
