//! The arrangements of the home screen (ADR-0156), drawn in characters: `contracts/layouts.txt`, which
//! `scripts/layout-art.mjs` writes from the zones the web app draws.

use anyhow::{Context, Result, bail};
use bragnan_core::layouts::{Drawn, INSTANCE, MADE, SAME, drawn, made};
use bragnan_paired::http::Client;
use reqwest::Method;
use serde_json::{Value, json};

use crate::show::{Ink, clean};
use crate::things::{Out, rows, text};

/// Each kind of zone is drawn with characters of its own: its colour comes from them.
fn painted(line: &str, ink: Ink) -> String {
    let paint = |c: char, part: &str| match c {
        '█' | '▀' | '▄' | '▓' => ink.accent(part),
        '╔' | '╗' | '╚' | '╝' | '═' | '║' => ink.bold(part),
        _ => ink.quiet(part),
    };
    let kind = |c: char| match c {
        '█' | '▀' | '▄' | '▓' => 0,
        '╔' | '╗' | '╚' | '╝' | '═' | '║' => 1,
        _ => 2,
    };
    let mut said = String::new();
    let mut part = String::new();
    for c in line.chars() {
        if let Some(first) = part.chars().next()
            && kind(first) != kind(c)
        {
            said.push_str(&paint(first, &part));
            part.clear();
        }
        part.push(c);
    }
    if let Some(first) = part.chars().next() {
        said.push_str(&paint(first, &part));
    }
    said
}

/// What the person has on that screen: what they chose, or what they follow.
fn current(me: &Value, phone: bool) -> String {
    let mine = |name| text(&me["user"]["preferences"], name);
    let wide = match mine("layout") {
        "" | INSTANCE => text(me, "home_layout"),
        chosen => chosen,
    };
    match mine("layout_phone") {
        chosen if phone && !chosen.is_empty() && chosen != SAME => chosen.to_owned(),
        _ => wide.to_owned(),
    }
}

/// Those there are, or the one asked for, with the one in use marked.
pub async fn show(client: &mut Client, name: Option<&str>, phone: bool, out: Out) -> Result<()> {
    let me = client.get("/api/v1/me").await?;
    let now = current(&me, phone);
    let of_theirs = name.is_some_and(|n| {
        rows(&me["layouts"])
            .iter()
            .any(|l| text(l, "name").eq_ignore_ascii_case(n))
    });
    let drawn: Vec<Drawn> = drawn().into_iter().filter(|d| d.phone == phone).collect();
    let asked: Vec<&Drawn> = drawn
        .iter()
        .filter(|d| name.is_none_or(|n| d.id == n || d.name.eq_ignore_ascii_case(n)))
        .collect();
    if asked.is_empty() && !of_theirs {
        let ids: Vec<&str> = drawn.iter().map(|d| d.id).collect();
        bail!(
            "no arrangement “{}”: {}",
            clean(name.unwrap_or_default()),
            ids.join(", ")
        );
    }
    if out.json {
        let said: Vec<Value> = asked
            .iter()
            .map(|d| json!({ "id": d.id, "name": d.name, "about": d.about, "current": d.id == now }))
            .chain(rows(&me["layouts"]).iter().map(|l| {
                let id = format!("own:{}", text(l, "id"));
                json!({ "current": id == now, "id": id, "name": l["name"], "settings": l["settings"] })
            }))
            .collect();
        out.done(&said.into(), "");
        return Ok(());
    }
    for d in asked {
        let mark = if d.id == now {
            out.ink.accent("  ✓ current")
        } else {
            String::new()
        };
        println!(
            "{} {}{mark}",
            out.ink.bold(d.name),
            out.ink.quiet(&format!("({})", d.id))
        );
        println!("{}", d.about);
        for line in &d.lines {
            println!("{}", painted(line, out.ink));
        }
        println!();
    }
    for l in rows(&me["layouts"]) {
        if name.is_some_and(|n| !text(l, "name").eq_ignore_ascii_case(n)) {
            continue;
        }
        let mark = if now == format!("own:{}", text(l, "id")) {
            out.ink.accent("  ✓ current")
        } else {
            String::new()
        };
        println!(
            "{} {}{mark}",
            out.ink.bold(&clean(text(l, "name"))),
            out.ink.quiet("(yours)")
        );
        println!("{}\n", unusual(text(l, "settings")));
    }
    let setting = if phone { "layout-phone" } else { "layout" };
    let mut more = format!("To have one: bragnan settings set {setting} classic.");
    if !phone {
        more.push_str(" Those of a phone: bragnan settings layouts --phone");
    }
    eprintln!("{}", out.ink.quiet(&more));
    Ok(())
}

/// What differs from the usual in one that somebody made.
fn unusual(settings: &str) -> String {
    let usual = made("").unwrap_or_default();
    let usual: Vec<&str> = usual.split(',').collect();
    let own: Vec<&str> = settings.split(',').filter(|s| !usual.contains(s)).collect();
    if own.is_empty() {
        "as usual".into()
    } else {
        clean(&own.join(", "))
    }
}

/// The choice of one of their own, from its name.
pub fn own(me: &Value, name: &str) -> Option<String> {
    let all = rows(&me["layouts"]);
    let one = all
        .iter()
        .find(|l| text(l, "name").to_lowercase() == name.trim().to_lowercase())?;
    Some(format!("own:{}", text(one, "id")))
}

/// The settings one is made of, and their values.
pub fn made_of(out: Out) {
    let all: serde_json::Map<String, Value> =
        MADE.iter().map(|(id, v)| ((*id).to_owned(), json!(v))).collect();
    let lines: Vec<String> = MADE
        .iter()
        .map(|(id, v)| format!("{id}: {}", v.join(", ")))
        .collect();
    out.done(&all.into(), &lines.join("\n"));
}

/// Keeps one under this name: a new one, or the one that has it with these settings changed.
pub async fn keep(client: &mut Client, name: &str, with: &[String], out: Out) -> Result<()> {
    let me = client.get("/api/v1/me").await?;
    let there = own(&me, name);
    let id = there.as_deref().and_then(|c| c.strip_prefix("own:"));
    let before = rows(&me["layouts"])
        .iter()
        .find(|l| Some(text(l, "id")) == id)
        .map(|l| text(l, "settings"));
    let changed = |part: &str| {
        let setting = part.split('=').next().unwrap_or_default().trim();
        with.iter()
            .any(|w| w.split('=').next().unwrap_or_default().trim() == setting)
    };
    let kept = before
        .unwrap_or_default()
        .split(',')
        .filter(|p| !p.is_empty() && !changed(p));
    let all: Vec<&str> = kept.chain(with.iter().map(String::as_str)).collect();
    let settings = made(&all.join(",")).context(
        "one of these settings or values does not exist, or the sphere and the answer are both beside the \
         conversation: bragnan settings layouts --made lists them",
    )?;
    let body = json!({ "name": name, "settings": settings });
    let (method, path) = match id {
        Some(id) => (Method::PUT, format!("/api/v1/me/layouts/{id}")),
        None => (Method::POST, "/api/v1/me/layouts".to_owned()),
    };
    let one = client.call(method, &path, Some(&body)).await?;
    out.done(
        &one,
        &format!(
            "Kept. To have it: bragnan settings set layout \"{}\"",
            clean(text(&one, "name"))
        ),
    );
    Ok(())
}

pub async fn delete(client: &mut Client, name: &str, out: Out) -> Result<()> {
    let me = client.get("/api/v1/me").await?;
    let choice =
        own(&me, name).with_context(|| format!("none of your arrangements is called “{}”", clean(name)))?;
    let id = choice.trim_start_matches("own:");
    client
        .call(Method::DELETE, &format!("/api/v1/me/layouts/{id}"), None)
        .await?;
    out.done(
        &json!({ "deleted": id }),
        "Deleted. Where it was chosen, the one of the instance is back.",
    );
    Ok(())
}

/// Asks the assistant which ones suit what is described; its own answer is the list.
pub async fn suggest(client: &mut Client, words: &str, phone: bool) -> Result<String> {
    let screen = if phone { "phone" } else { "wide" };
    let made = client
        .call(
            Method::POST,
            "/api/v1/me/layouts/suggest",
            Some(&json!({ "question": words, "screen": screen })),
        )
        .await?;
    Ok(text(&made["run"], "id").to_owned())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use bragnan_core::layouts::{LAYOUTS, PHONES};

    #[test]
    fn one_of_theirs_goes_by_its_name() {
        let me = json!({ "layouts": [{ "id": "1", "name": "Été", "settings": made("list=left").unwrap() }] });
        assert_eq!(own(&me, " été "), Some("own:1".into()));
        assert_eq!(own(&me, "classic"), None);
        assert_eq!(unusual(text(&me["layouts"][0], "settings")), "list=left");
        assert_eq!(unusual(&made("").unwrap()), "as usual");
    }

    #[test]
    fn every_arrangement_is_drawn() {
        let ids = |phone| -> Vec<&str> {
            drawn()
                .iter()
                .filter(|d| d.phone == phone)
                .map(|d| d.id)
                .collect()
        };
        assert_eq!(ids(false), LAYOUTS);
        assert_eq!(ids(true), PHONES[1..]);
        for d in drawn() {
            assert!(!d.name.is_empty() && d.about.ends_with('.'), "{d:?}");
            let width = d.lines[0].chars().count();
            assert_eq!(
                (d.lines.len(), width),
                (22, if d.phone { 26 } else { 66 }),
                "{}",
                d.id
            );
            assert!(d.lines.iter().all(|l| l.chars().count() == width), "{}", d.id);
        }
        // Drawings that look the same would not help to choose.
        for (i, a) in drawn().iter().enumerate() {
            assert!(drawn().iter().skip(i + 1).all(|b| a.lines != b.lines), "{}", a.id);
        }
    }

    #[test]
    fn colours_change_nothing_of_a_drawing() {
        for line in drawn().iter().flat_map(|d| d.lines.clone()) {
            assert_eq!(painted(line, Ink(false)), line);
            let bare = painted(line, Ink(true))
                .replace("\x1b[35m", "")
                .replace("\x1b[1m", "")
                .replace("\x1b[2m", "")
                .replace("\x1b[0m", "");
            assert_eq!(bare, line);
        }
    }

    #[test]
    fn the_one_in_use_is_known() {
        let me = |layout: &str, phone: &str| {
            json!({
                "home_layout": "classic",
                "user": { "preferences": { "layout": layout, "layout_phone": phone } },
            })
        };
        assert_eq!(current(&me(INSTANCE, SAME), false), "classic");
        assert_eq!(current(&me("focus", SAME), false), "focus");
        assert_eq!(current(&me("focus", "presence"), true), "presence");
        assert_eq!(current(&me("focus", SAME), true), "focus");
        // An older instance has none.
        assert_eq!(current(&json!({}), true), "");
    }
}
