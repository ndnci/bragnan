//! The arrangements of the home screen (ADR-0156), drawn in characters: `contracts/layouts.txt`, which
//! `scripts/layout-art.mjs` writes from the zones the web app draws.

use anyhow::{Result, bail};
use bragnan_core::layouts::{INSTANCE, SAME};
use bragnan_paired::http::Client;
use serde_json::{Value, json};

use crate::show::{Ink, clean};
use crate::things::{Out, text};

const DRAWINGS: &str = include_str!("../../../contracts/layouts.txt");

#[derive(Debug, PartialEq)]
struct Drawn {
    phone: bool,
    id: &'static str,
    name: &'static str,
    about: &'static str,
    lines: Vec<&'static str>,
}

/// `# wide classic`, its name, its sentence, then the drawing.
fn all() -> Vec<Drawn> {
    DRAWINGS
        .split("# ")
        .filter_map(|one| {
            let mut lines = one.lines();
            let (screen, id) = lines.next()?.split_once(' ')?;
            Some(Drawn {
                phone: screen == "phone",
                id,
                name: lines.next()?,
                about: lines.next()?,
                lines: lines.collect(),
            })
        })
        .collect()
}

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
    let drawn: Vec<Drawn> = all().into_iter().filter(|d| d.phone == phone).collect();
    let asked: Vec<&Drawn> = drawn
        .iter()
        .filter(|d| name.is_none_or(|n| d.id == n || d.name.eq_ignore_ascii_case(n)))
        .collect();
    if asked.is_empty() {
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
    let setting = if phone { "layout-phone" } else { "layout" };
    let mut more = format!("To have one: bragnan settings set {setting} classic.");
    if !phone {
        more.push_str(" Those of a phone: bragnan settings layouts --phone");
    }
    eprintln!("{}", out.ink.quiet(&more));
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use bragnan_core::layouts::{LAYOUTS, PHONES};

    #[test]
    fn every_arrangement_is_drawn() {
        let ids = |phone| -> Vec<&str> { all().iter().filter(|d| d.phone == phone).map(|d| d.id).collect() };
        assert_eq!(ids(false), LAYOUTS);
        assert_eq!(ids(true), PHONES[1..]);
        for d in all() {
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
        for (i, a) in all().iter().enumerate() {
            assert!(all().iter().skip(i + 1).all(|b| a.lines != b.lines), "{}", a.id);
        }
    }

    #[test]
    fn colours_change_nothing_of_a_drawing() {
        for line in all().iter().flat_map(|d| d.lines.clone()) {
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
