//! An answer without its views: the same things in plain Markdown, for where nothing can be drawn (a
//! chat app, an email, a notification).

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::ops::Range;

use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag, TagEnd};
use serde::Deserialize;
use serde_json::Value;

use crate::chart::{self, Picture};
use crate::formula::{Scope, value_of};
use crate::{contract, live, number, scene};

/// The words a view needs when it is written, in one language (`bragnan_notify::text`).
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Words {
    pub yes: &'static str,
    pub no: &'static str,
    pub total: &'static str,
    pub others: &'static str,
    /// `{n}`: a series of a chart without a name.
    pub series: &'static str,
    pub value: &'static str,
    pub pros: &'static str,
    pub cons: &'static str,
    pub changes: &'static str,
    pub sources: &'static str,
    /// The right answers of a quiz, after its questions.
    pub answers: &'static str,
    pub picture: &'static str,
    /// Sliders and fields: they are changed in the app.
    pub change_in_app: &'static str,
    /// A scene is turned around and played in the app.
    pub play_in_app: &'static str,
    /// A view that reads an API, where nothing read is at hand.
    pub live_in_app: &'static str,
    pub answer_form: &'static str,
    /// A form that sends to an API: only the app can.
    pub send_in_app: &'static str,
    pub answer_choice: &'static str,
    pub answer_choices: &'static str,
    /// Under cards with quantities: they are changed in the app, or said in a message.
    pub answer_quantities: &'static str,
    /// Beside the answer the assistant advises.
    pub recommended: &'static str,
    /// `{n}`: rows left out of a long table.
    pub more_rows: &'static str,
    /// The button that opens a list of answers; at most 20 characters.
    pub choose: &'static str,
    /// Under the stops of a map: the link that opens them all in Google Maps.
    pub whole_way: &'static str,
}

/// One question with answers to press, where a chat app has buttons.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choices {
    pub question: String,
    pub options: Vec<String>,
    /// What each of them needs from the person, by its name: nothing for most.
    pub asks: Vec<Vec<String>>,
}

/// An answer that can be read anywhere.
#[derive(Debug, Default)]
pub struct Plain {
    pub markdown: String,
    /// Charts, in the order of the answer: what they show is not in the text then.
    pub pictures: Vec<Picture>,
    /// The last question of the answer when one press answers it; it is not in the text then.
    pub choices: Option<Choices>,
}

/// What the place an answer goes to can show beside text.
#[derive(Debug, Clone, Copy, Default)]
pub struct Shows {
    pub pictures: bool,
    pub buttons: bool,
}

/// More rows than this are for a screen, not for a chat.
const ROWS: usize = 30;
const DEPTH: usize = 4;

struct Writer<'a> {
    words: &'a Words,
    locale: &'a str,
    shows: Shows,
    scope: Scope,
    out: Plain,
}

/// A view in a text: where it is, its name and what is inside.
pub(crate) struct Found {
    pub range: Range<usize>,
    pub name: String,
    pub body: String,
}

/// The views of a text, and the places where a formula is code like any other.
pub(crate) fn find(markdown: &str) -> (Vec<Found>, Vec<Range<usize>>) {
    let mut views: Vec<Found> = Vec::new();
    let mut code = Vec::new();
    let mut inside = false;
    for (event, range) in Parser::new_ext(markdown, Options::ENABLE_TABLES).into_offset_iter() {
        match event {
            Event::Start(Tag::CodeBlock(kind)) => {
                if let CodeBlockKind::Fenced(info) = &kind
                    && let Some(name) = info
                        .split_whitespace()
                        .next()
                        .and_then(|l| l.strip_prefix("view:"))
                {
                    inside = true;
                    views.push(Found {
                        range: range.clone(),
                        name: name.to_owned(),
                        body: String::new(),
                    });
                }
                code.push(range);
            }
            Event::End(TagEnd::CodeBlock) => inside = false,
            Event::Text(text) if inside => {
                if let Some(v) = views.last_mut() {
                    v.body.push_str(&text);
                }
            }
            Event::Code(_) => code.push(range),
            _ => {}
        }
    }
    (views, code)
}

/// The values the sliders and fields of an answer start with.
fn starting(markdown: &str, depth: usize, scope: &mut Scope) {
    for found in find(markdown).0 {
        let Ok(data) = contract::read(&found.name, &found.body) else {
            continue;
        };
        for input in rows(&data, "inputs") {
            let value = match &input["value"] {
                Value::Bool(on) => f64::from(u8::from(*on)),
                other => other.as_f64().unwrap_or_default(),
            };
            scope.entry(str(input, "name").to_owned()).or_insert(value);
        }
        for item in rows(&data, "items") {
            if let Some(value) = item["quantity"]["value"].as_f64() {
                scope
                    .entry(str(&item["quantity"], "name").to_owned())
                    .or_insert(value);
            }
        }
        if depth < DEPTH {
            for item in rows(&data, "items") {
                starting(str(item, "text"), depth + 1, scope);
            }
        }
    }
}

fn rows<'a>(data: &'a Value, key: &str) -> &'a [Value] {
    data[key].as_array().map_or(&[], Vec::as_slice)
}

fn str<'a>(data: &'a Value, key: &str) -> &'a str {
    data[key].as_str().unwrap_or_default().trim()
}

fn some<'a>(data: &'a Value, key: &str) -> Option<&'a str> {
    Some(str(data, key)).filter(|s| !s.is_empty())
}

/// In one cell or one line: no line break, no bar.
fn cell(text: &str) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .replace('|', "\\|")
}

/// `“title” · note — text` as one line of a list.
fn line(title: &str, note: Option<&str>, text: Option<&str>) -> String {
    let mut out = title.to_owned();
    if let Some(n) = note {
        let _ = write!(out, " · {n}");
    }
    if let Some(t) = text {
        let _ = write!(out, ": {t}");
    }
    out
}

/// The stops of a map in Google Maps, which works out the streets between them; `None` where it does not take them all
/// (`wayLinks` in `packages/client/src/map.ts` says the same).
fn way_link(stops: &[Value], by: &str) -> Option<String> {
    let (first, rest) = stops.split_first()?;
    let (last, between) = rest.split_last()?;
    if between.len() > 9 || (by == "transit" && !between.is_empty()) {
        return None;
    }
    let mode = match by {
        "bike" => "bicycling",
        "car" => "driving",
        "transit" => "transit",
        _ => "walking",
    };
    let at = |p: &Value| format!("{}%2C{}", p["lat"], p["lng"]);
    let mut link = format!(
        "https://www.google.com/maps/dir/?api=1&origin={}&destination={}",
        at(first),
        at(last)
    );
    if !between.is_empty() {
        let between: Vec<_> = between.iter().map(at).collect();
        let _ = write!(link, "&waypoints={}", between.join("%7C"));
    }
    let _ = write!(link, "&travelmode={mode}");
    Some(link)
}

fn mark(tone: &str) -> &'static str {
    match tone {
        "good" => "✅",
        "warning" => "⚠️",
        "danger" => "⛔",
        "neutral" => "💡",
        _ => "ℹ️",
    }
}

/// `a`, `b`… for the answers of a quiz.
fn letter(i: usize) -> char {
    u8::try_from(i).map_or('?', |i| char::from(b'a' + i.min(25)))
}

impl Writer<'_> {
    fn amount(&self, value: &Value, of: &Value, unit: Option<&str>) -> String {
        match value_of(value, &self.scope) {
            Some(n) => number::write(
                n,
                unit.or(of["unit"].as_str()),
                of["decimals"].as_u64(),
                self.locale,
            ),
            // Words given as a value stay words; a formula without a result says nothing wrong.
            None => match value.as_str() {
                Some(s) if !s.trim_start().starts_with('=') => s.to_owned(),
                _ => "–".to_owned(),
            },
        }
    }

    /// Text with its formulas computed, outside of code.
    fn filled(&self, text: &str, code: &[Range<usize>]) -> String {
        let mut out = String::new();
        let mut from = 0;
        while let Some(start) = text[from..].find("{=").map(|i| i + from) {
            let Some(end) = text[start..].find('}').map(|i| i + start) else {
                break;
            };
            let (formula, unit) = match text[start + 2..end].split_once('|') {
                Some((f, u)) => (f, Some(u.trim())),
                None => (&text[start + 2..end], None),
            };
            out.push_str(&text[from..start]);
            let value = (!code.iter().any(|r| r.contains(&start)))
                .then(|| crate::formula::compute(formula, &self.scope))
                .flatten();
            match value {
                Some(n) => out.push_str(&number::write(n, unit, None, self.locale)),
                None => out.push_str(&text[start..=end]),
            }
            from = end + 1;
        }
        out.push_str(&text[from..]);
        out
    }

    /// Markdown that may hold views, as Markdown that holds none.
    fn markdown(&mut self, source: &str, depth: usize) -> String {
        let (views, code) = find(source);
        let last = views.len().saturating_sub(1);
        let mut out = String::new();
        let mut from = 0;
        for (i, found) in views.iter().enumerate() {
            out.push_str(&self.filled_part(source, from..found.range.start, &code));
            from = found.range.end;
            match contract::read(&found.name, &found.body) {
                Ok(data) => {
                    // Asked last, a question can be answered with a press.
                    let asked_last = depth == 0 && i == last && source[from..].trim().is_empty();
                    let text = if live::source(&data).is_some() {
                        let title = some(&data, "title").filter(|t| !t.contains("{{"));
                        let title = title.map(|t| format!("**{t}**\n\n")).unwrap_or_default();
                        format!("{title}{}\n", self.words.live_in_app)
                    } else {
                        self.view(&found.name, &data, asked_last, depth)
                    };
                    if !out.is_empty() && !out.ends_with("\n\n") {
                        out.push('\n');
                    }
                    out.push_str(text.trim_end());
                    out.push_str("\n\n");
                }
                // Not a view: shown as it was written, like the apps do.
                Err(_) => out.push_str(&source[found.range.clone()]),
            }
        }
        out.push_str(&self.filled_part(source, from..source.len(), &code));
        out.trim().to_owned()
    }

    fn filled_part(&self, source: &str, part: Range<usize>, code: &[Range<usize>]) -> String {
        let code: Vec<_> = code
            .iter()
            .filter(|r| r.start >= part.start && r.end <= part.end)
            .map(|r| r.start - part.start..r.end - part.start)
            .collect();
        self.filled(&source[part], &code)
    }

    /// A card: its name with how many, then what is known of it and where it leads.
    fn card(&self, card: &Value) -> String {
        let quantity = &card["quantity"];
        // Its value of now: `starting` put every quantity of the answer there.
        let many = match self.scope.get(str(quantity, "name")).copied() {
            Some(n) if quantity.is_object() => {
                let written = number::write(n, quantity["unit"].as_str(), None, self.locale);
                if some(quantity, "unit").is_some() {
                    format!("{written} · ")
                } else {
                    format!("{written} × ")
                }
            }
            _ => String::new(),
        };
        let mut out = format!("{many}**{}**", str(card, "title"));
        if let Some(b) = some(card, "badge") {
            let _ = write!(out, " · {b}");
        }
        if let Some(t) = some(card, "text") {
            let _ = write!(out, "\n\n{t}");
        }
        out.push_str("\n\n");
        for f in rows(card, "facts") {
            let _ = writeln!(out, "- {}: {}", str(f, "label"), str(f, "value"));
        }
        if let Some(l) = some(card, "link") {
            let _ = write!(out, "\n<{l}>\n");
        }
        // What a button would send is typed here; a file is opened in the app.
        for a in rows(card, "actions") {
            if let Some(url) = some(a, "url") {
                let _ = write!(out, "\n{}: <{url}>\n", str(a, "label"));
            }
        }
        format!("{}\n\n", self.filled(out.trim_end(), &[]))
    }

    /// The lines of a list.
    fn items(&self, data: &Value, write: impl Fn(&Value) -> String) -> String {
        rows(data, "items")
            .iter()
            .map(|i| format!("- {}\n", self.filled(&write(i), &[])))
            .collect()
    }

    fn table(&self, head: &[String], body: &[Vec<String>]) -> String {
        let row = |cells: &[String]| {
            let cells: Vec<_> = cells.iter().map(|c| cell(c)).collect();
            format!("| {} |\n", cells.join(" | "))
        };
        let mut out = row(head);
        out.push_str(&"|---".repeat(head.len()));
        out.push_str("|\n");
        body.iter().take(ROWS).for_each(|r| out.push_str(&row(r)));
        if body.len() > ROWS {
            let more = self
                .words
                .more_rows
                .replace("{n}", &(body.len() - ROWS).to_string());
            let _ = write!(out, "\n{more}\n");
        }
        out
    }

    fn view(&mut self, name: &str, data: &Value, asked_last: bool, depth: usize) -> String {
        let title = match some(data, "title") {
            Some(t) => format!("**{}**\n\n", self.filled(t, &[])),
            None => String::new(),
        };
        let words = self.words;
        let body = match name {
            "table" => self.rows_of(data),
            "chart" => self.chart(data),
            "stats" => self.items(data, |i| {
                let change = i.get("change").map(|c| {
                    let down = value_of(c, &self.scope).is_some_and(|n| n < 0.0);
                    let size = value_of(c, &self.scope).map_or(Value::Null, |n| n.abs().into());
                    let unit = i["change_unit"].as_str();
                    format!("{} {}", if down { "▼" } else { "▲" }, self.amount(&size, i, unit))
                });
                let value = format!("**{}**", self.amount(&i["value"], i, None));
                let said = format!("{}: {value}", str(i, "label"));
                match (change, some(i, "note")) {
                    (None, None) => said,
                    (change, note) => {
                        let parts: Vec<_> = change.into_iter().chain(note.map(str::to_owned)).collect();
                        format!("{said} ({})", parts.join(", "))
                    }
                }
            }),
            "progress" => self.items(data, |i| {
                let value = value_of(&i["value"], &self.scope).unwrap_or_default();
                let max = i.get("max").and_then(|m| value_of(m, &self.scope));
                let part = (value / max.filter(|m| *m != 0.0).unwrap_or(100.0)).clamp(0.0, 1.0);
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // 0 to 10
                let full = (part * 10.0).round() as usize;
                let bar = format!("{}{}", "▰".repeat(full), "▱".repeat(10 - full));
                let mut said = self.amount(&i["value"], i, None);
                if let Some(max) = i.get("max").filter(|_| i["unit"].as_str() != Some("%")) {
                    let _ = write!(said, " / {}", self.amount(max, i, None));
                }
                format!("{}: {bar} {said}", str(i, "label"))
            }),
            "steps" => rows(data, "items")
                .iter()
                .enumerate()
                .map(|(n, i)| {
                    let state = match str(i, "status") {
                        "done" => "✅ ",
                        "now" => "▶️ ",
                        _ => "",
                    };
                    let said = line(&format!("{state}{}", str(i, "title")), None, some(i, "text"));
                    format!("{}. {}\n", n + 1, self.filled(&said, &[]))
                })
                .collect(),
            "timeline" => self.items(data, |i| {
                let when = some(i, "when").map(|w| format!("**{w}** ")).unwrap_or_default();
                format!("{when}{}", line(str(i, "title"), None, some(i, "text")))
            }),
            "tabs" | "accordion" => {
                let mut out = String::new();
                for item in rows(data, "items") {
                    let text = if depth < DEPTH {
                        self.markdown(str(item, "text"), depth + 1)
                    } else {
                        str(item, "text").to_owned()
                    };
                    let _ = write!(out, "**{}**\n\n{text}\n\n", str(item, "title"));
                }
                out
            }
            "callout" => {
                let text = if depth < DEPTH {
                    self.markdown(str(data, "text"), depth + 1)
                } else {
                    str(data, "text").to_owned()
                };
                let head = some(data, "title")
                    .map(|t| format!("**{t}**\n\n"))
                    .unwrap_or_default();
                let said = format!("{} {head}{text}", mark(str(data, "tone")));
                return said.lines().fold(String::new(), |mut out, l| {
                    let _ = writeln!(out, "> {l}");
                    out
                });
            }
            "cards" => {
                let mut out: String = rows(data, "items").iter().map(|i| self.card(i)).collect();
                if data["total"].is_object() {
                    let total = &data["total"];
                    let label = some(total, "label").unwrap_or(words.total);
                    let _ = write!(
                        out,
                        "{label}: **{}**\n\n",
                        self.amount(&total["value"], total, None)
                    );
                }
                if rows(data, "items").iter().any(|i| i["quantity"].is_object()) {
                    let _ = writeln!(out, "{}", words.answer_quantities);
                }
                out
            }
            "document" => {
                let text = str(data, "text");
                if depth < DEPTH {
                    self.markdown(text, depth + 1)
                } else {
                    text.to_owned()
                }
            }
            "facts" => self.items(data, |i| format!("{}: **{}**", str(i, "label"), str(i, "value"))),
            "checklist" => self.items(data, |i| {
                let done = if i["done"] == true { "x" } else { " " };
                format!("[{done}] {}", str(i, "text"))
            }),
            "proscons" => {
                let side = |name: &str, key: &str, mark: &str| {
                    let lines: String = rows(data, key)
                        .iter()
                        .filter_map(Value::as_str)
                        .map(|l| format!("- {mark} {l}\n"))
                        .collect();
                    if lines.is_empty() {
                        String::new()
                    } else {
                        format!("**{name}**\n\n{}\n", self.filled(&lines, &[]))
                    }
                };
                side(words.pros, "pros", "➕") + &side(words.cons, "cons", "➖")
            }
            "tree" => {
                let mut out = String::new();
                branches(rows(data, "items"), 0, &mut out);
                out
            }
            "calendar" => {
                let mut events: Vec<&Value> = rows(data, "events").iter().collect();
                events.sort_by_key(|e| (str(e, "date"), str(e, "time")));
                events
                    .iter()
                    .map(|e| {
                        let until = some(e, "until").filter(|u| *u != str(e, "date"));
                        let day = until.map_or_else(
                            || str(e, "date").to_owned(),
                            |u| format!("{} → {u}", str(e, "date")),
                        );
                        let time = some(e, "time").map(|t| format!(" {t}")).unwrap_or_default();
                        format!("- **{day}{time}** {}\n", str(e, "title"))
                    })
                    .collect()
            }
            "board" => rows(data, "columns")
                .iter()
                .map(|c| {
                    let cards = self.items(c, |i| line(str(i, "title"), some(i, "badge"), some(i, "text")));
                    let cards = if cards.is_empty() {
                        "–\n".to_owned()
                    } else {
                        cards
                    };
                    format!("**{}**\n\n{cards}\n", str(c, "title"))
                })
                .collect(),
            "diagram" => {
                let names: BTreeMap<&str, &str> = rows(data, "nodes")
                    .iter()
                    .map(|n| (str(n, "id"), str(n, "label")))
                    .collect();
                let name = |id| names.get(id).copied().unwrap_or(id);
                let links = rows(data, "links");
                if links.is_empty() {
                    names.values().map(|n| format!("- {n}\n")).collect()
                } else {
                    links
                        .iter()
                        .map(|l| {
                            let why = some(l, "label").map(|w| format!(" ({w})")).unwrap_or_default();
                            format!("- {} → {}{why}\n", name(str(l, "from")), name(str(l, "to")))
                        })
                        .collect()
                }
            }
            "map" => {
                let points = rows(data, "points");
                let way = some(data, "way").filter(|_| points.len() > 1);
                let mut out = String::new();
                for (n, p) in points.iter().enumerate() {
                    let (lat, lng) = (&p["lat"], &p["lng"]);
                    // An address is shown from its street, a town from above.
                    let zoom = if some(p, "address").is_some() { 17 } else { 13 };
                    let map = format!(
                        "https://www.openstreetmap.org/?mlat={lat}&mlon={lng}#map={zoom}/{lat}/{lng}"
                    );
                    let mut said = format!("[{}]({map})", str(p, "label"));
                    if p["rating"].is_number() {
                        let _ = write!(said, " ★ {}", self.amount(&p["rating"], &Value::Null, None));
                    }
                    let said = line(&said, some(p, "address"), some(p, "text"));
                    let site = some(p, "link").map(|l| format!(" <{l}>")).unwrap_or_default();
                    match way {
                        Some(_) => writeln!(out, "{}. {said}{site}", n + 1),
                        None => writeln!(out, "- {said}{site}"),
                    }
                    .ok();
                }
                if let Some(link) = way.and_then(|by| way_link(points, by)) {
                    let _ = write!(out, "\n[{}]({link})\n", words.whole_way);
                }
                let countries = rows(data, "countries").iter().map(|c| {
                    let name = some(c, "label").unwrap_or(str(c, "code"));
                    match c.get("value") {
                        Some(v) => format!("- {name}: {}\n", self.amount(v, data, None)),
                        None => format!("- {name}\n"),
                    }
                });
                out.extend(countries);
                out
            }
            "diff" => {
                let head = if title.is_empty() {
                    format!("**{}**\n\n", words.changes)
                } else {
                    String::new()
                };
                format!(
                    "{head}```diff\n{}```\n",
                    changes(str(data, "before"), str(data, "after"))
                )
            }
            // A picture of a page says where it comes from; one of Files has no address to give.
            "gallery" => self.items(data, |i| {
                let name = match some(i, "caption") {
                    Some(c) => format!("{}: {c}", words.picture),
                    None => words.picture.to_owned(),
                };
                match some(i, "link").or_else(|| some(i, "image")) {
                    Some(link) => format!("[{name}]({link})"),
                    None => name,
                }
            }),
            "media" => {
                let text = some(data, "text").map(|t| format!("{}\n\n", self.filled(t, &[])));
                format!("{}<{}>\n", text.unwrap_or_default(), str(data, "url"))
            }
            "scene" => self.scene(data),
            "sources" => {
                let list: String = rows(data, "items")
                    .iter()
                    .enumerate()
                    .map(|(n, i)| {
                        let place = format!("[{}]({})", str(i, "title"), str(i, "url"));
                        format!("{}. {}\n", n + 1, line(&place, None, some(i, "about")))
                    })
                    .collect();
                format!("**{}**\n\n{list}", words.sources)
            }
            "colors" => self.items(data, |i| match some(i, "label") {
                Some(l) => format!("{l}: `{}`", str(i, "color")),
                None => format!("`{}`", str(i, "color")),
            }),
            "controls" => {
                let list: String = rows(data, "inputs")
                    .iter()
                    .map(|i| {
                        let value = match &i["value"] {
                            Value::Bool(on) => (if *on { words.yes } else { words.no }).to_owned(),
                            v => rows(i, "options")
                                .iter()
                                .find(|o| o["value"].as_f64() == v.as_f64())
                                .map_or_else(|| self.amount(v, i, None), |o| str(o, "label").to_owned()),
                        };
                        format!("- {}: **{value}**\n", str(i, "label"))
                    })
                    .collect();
                format!("{list}\n{}\n", words.change_in_app)
            }
            "form" => {
                let mut out = some(data, "text").map(|t| format!("{t}\n\n")).unwrap_or_default();
                for (n, f) in rows(data, "fields").iter().enumerate() {
                    let advised = str(f, "recommended");
                    let mut options: Vec<String> = rows(f, "options")
                        .iter()
                        .filter_map(Value::as_str)
                        .map(|o| self.advise(o, o == advised))
                        .collect();
                    match str(f, "type") {
                        "switch" => options = vec![words.yes.into(), words.no.into()],
                        "rating" => options = vec!["1–5".into()],
                        _ => {}
                    }
                    let given = (!options.is_empty()).then(|| options.join(" / "));
                    let note = [some(f, "hint"), given.as_deref()].into_iter().flatten();
                    let note = note.collect::<Vec<_>>().join(" · ");
                    let note = if note.is_empty() {
                        note
                    } else {
                        format!(" ({note})")
                    };
                    let _ = writeln!(out, "{}. {}{note}", n + 1, str(f, "label"));
                }
                let actions = rows(data, "actions");
                let sent = !actions.is_empty() && actions.iter().all(|a| a["call"].is_object());
                let how = if sent {
                    words.send_in_app
                } else {
                    words.answer_form
                };
                format!("{out}\n{how}\n")
            }
            "choices" => return self.choices(data, asked_last),
            // Its button is only on the screens of Bragnan: elsewhere, what it would bring is said.
            "advice" => format!("{}\n", str(data, "why")),
            "quiz" => {
                let (mut out, mut right) = (String::new(), Vec::new());
                for (n, q) in rows(data, "questions").iter().enumerate() {
                    let _ = write!(out, "**{}. {}**\n\n", n + 1, str(q, "question"));
                    for (i, o) in rows(q, "options").iter().filter_map(Value::as_str).enumerate() {
                        let _ = writeln!(out, "- {}) {o}", letter(i));
                    }
                    out.push('\n');
                    let answer = q["answer"]
                        .as_u64()
                        .and_then(|a| usize::try_from(a).ok())
                        .unwrap_or(0);
                    let why = some(q, "why").map(|w| format!(" ({w})")).unwrap_or_default();
                    right.push(format!("{}{}{why}", n + 1, letter(answer)));
                }
                format!("{out}{}: {}\n", words.answers, right.join(", "))
            }
            _ => String::new(),
        };
        // The picture of a chart or of a scene has the title as its caption.
        if name == "chart" && body.is_empty()
            || name == "scene" && self.shows.pictures && data["bodies"].is_array()
        {
            return body;
        }
        title + &body
    }

    /// An answer, with the word that says the assistant advises it.
    fn advise(&self, answer: &str, advised: bool) -> String {
        if advised {
            format!("{answer} ({})", self.words.recommended)
        } else {
            answer.to_owned()
        }
    }

    fn choices(&mut self, data: &Value, asked_last: bool) -> String {
        let question = str(data, "question").to_owned();
        let mut options: Vec<&Value> = rows(data, "options").iter().collect();
        // The advised one first, the rest in its order (the sort is stable).
        options.sort_by_key(|o| o["recommended"] != true);
        let many = data["many"] == true;
        let label = |o: &Value| str(o, "label").to_owned();
        let asks = |o: &Value| -> Vec<String> {
            let named = rows(o, "asks").iter().map(|f| str(f, "label").to_owned());
            named.filter(|l| !l.is_empty()).collect()
        };
        // What it is about, then what it needs: nothing here opens a field for it.
        let about = |o: &Value| match (some(o, "about"), asks(o).join(", ")) {
            (about, needs) if needs.is_empty() => about.map(str::to_owned),
            (None, needs) => Some(needs),
            (Some(about), needs) => Some(format!("{about} ({needs})")),
        };
        if self.shows.buttons && asked_last && !many && options.len() <= 10 {
            self.out.choices = Some(Choices {
                question: question.clone(),
                options: options.iter().map(|o| label(o)).collect(),
                asks: options.iter().map(|o| asks(o)).collect(),
            });
            // What a button has no room for stays in the text.
            return options
                .iter()
                .filter_map(|o| match (about(o), o["recommended"] == true) {
                    (None, false) => None,
                    (about, advised) => {
                        let name = self.advise(&format!("**{}**", label(o)), advised);
                        Some(about.map_or(format!("- {name}\n"), |a| format!("- {name}: {a}\n")))
                    }
                })
                .collect();
        }
        let list: String = options
            .iter()
            .enumerate()
            .map(|(n, o)| {
                let name = self.advise(&label(o), o["recommended"] == true);
                format!("{}. {}\n", n + 1, line(&name, None, about(o).as_deref()))
            })
            .collect();
        let how = if many {
            self.words.answer_choices
        } else {
            self.words.answer_choice
        };
        format!("**{question}**\n\n{list}\n{how}\n")
    }

    fn rows_of(&self, data: &Value) -> String {
        let columns = rows(data, "columns");
        let head: Vec<String> = columns.iter().map(|c| str(c, "label").to_owned()).collect();
        let counts = |c: &Value| matches!(str(c, "type"), "number" | "bar");
        let mut sums = vec![0.0; columns.len()];
        let mut body: Vec<Vec<String>> = rows(data, "rows")
            .iter()
            .map(|row| {
                columns
                    .iter()
                    .enumerate()
                    .map(|(i, column)| {
                        let value = row.get(i).unwrap_or(&Value::Null);
                        let formula = value.as_str().is_some_and(|s| s.trim_start().starts_with('='));
                        match value {
                            Value::Null => "–".to_owned(),
                            Value::Bool(true) => "✓".to_owned(),
                            Value::Bool(false) => "✗".to_owned(),
                            _ if value.is_number() || formula || counts(column) => {
                                if let Some(n) = value_of(value, &self.scope) {
                                    sums[i] += n;
                                }
                                self.amount(value, column, None)
                            }
                            _ => self.filled(value.as_str().unwrap_or_default(), &[]),
                        }
                    })
                    .collect()
            })
            .collect();
        let total: Option<Vec<String>> = (data["total"] == true).then(|| {
            columns
                .iter()
                .enumerate()
                .map(|(i, c)| match (counts(c), i) {
                    (true, _) => self.amount(&sums[i].into(), c, None),
                    (false, 0) => self.words.total.to_owned(),
                    _ => String::new(),
                })
                .collect()
        });
        // The total is of all the rows, those left out too: it is never one of them.
        if let Some(total) = total {
            body.insert(body.len().min(ROWS - 1), total);
        }
        self.table(&head, &body)
    }

    /// What moves in it, and a picture where one can be shown.
    fn scene(&mut self, data: &Value) -> String {
        if self.shows.pictures
            && let Some(picture) = scene::draw(data)
        {
            self.out.pictures.push(picture);
        }
        let mut names: Vec<&str> = rows(data, "bodies")
            .iter()
            .filter_map(|b| some(b, "label"))
            .collect();
        names.dedup();
        let names: String = names.iter().map(|n| format!("- {n}\n")).collect();
        format!("{names}\n{}\n", self.words.play_in_app)
    }

    /// A picture where one can be shown, else the numbers.
    fn chart(&mut self, data: &Value) -> String {
        let read = chart::Chart::read(data, &self.scope, self.words);
        if self.shows.pictures
            && let Some(picture) = read.draw(self.locale)
        {
            self.out.pictures.push(picture);
            return String::new();
        }
        let mut head = vec![read.across.clone()];
        head.extend(read.series.iter().map(|s| s.name.clone()));
        let apart = read.kind == "scatter" && !read.labelled;
        let body: Vec<Vec<String>> = if apart {
            head = vec![read.across.clone(), read.up.clone(), String::new()];
            read.series
                .iter()
                .flat_map(|s| {
                    s.points.iter().map(|(x, y)| {
                        let y = y.map_or_else(|| "–".to_owned(), |y| read.write(y, self.locale));
                        vec![number::write(*x, None, None, self.locale), y, s.name.clone()]
                    })
                })
                .collect()
        } else {
            (0..read.len())
                .map(|i| {
                    let mut row = vec![read.label(i, self.locale)];
                    row.extend(read.series.iter().map(|s| {
                        s.points
                            .get(i)
                            .and_then(|p| p.1)
                            .map_or_else(|| "–".to_owned(), |y| read.write(y, self.locale))
                    }));
                    row
                })
                .collect()
        };
        self.table(&head, &body)
    }
}

fn branches(items: &[Value], depth: usize, out: &mut String) {
    for item in items {
        let note = some(item, "note").map(|n| format!(" ({n})")).unwrap_or_default();
        let _ = writeln!(out, "{}- {}{note}", "  ".repeat(depth), str(item, "label"));
        branches(rows(item, "items"), depth + 1, out);
    }
}

/// Lines taken away and added, with those that stay (the longest common part).
fn changes(before: &str, after: &str) -> String {
    let (a, b): (Vec<&str>, Vec<&str>) = (before.lines().collect(), after.lines().collect());
    let mut out = String::new();
    // Two long texts: all of one, then all of the other, rather than a table of millions of cells.
    if a.len() * b.len() > 1_000_000 {
        a.iter().for_each(|l| out.push_str(&format!("-{l}\n")));
        b.iter().for_each(|l| out.push_str(&format!("+{l}\n")));
        return out;
    }
    let mut common = vec![vec![0u32; b.len() + 1]; a.len() + 1];
    for i in (0..a.len()).rev() {
        for j in (0..b.len()).rev() {
            common[i][j] = if a[i] == b[j] {
                common[i + 1][j + 1] + 1
            } else {
                common[i + 1][j].max(common[i][j + 1])
            };
        }
    }
    let (mut i, mut j) = (0, 0);
    while i < a.len() || j < b.len() {
        let (mark, text) = if i < a.len() && j < b.len() && a[i] == b[j] {
            (i, j) = (i + 1, j + 1);
            (' ', a[i - 1])
        } else if j == b.len() || (i < a.len() && common[i + 1][j] >= common[i][j + 1]) {
            i += 1;
            ('-', a[i - 1])
        } else {
            j += 1;
            ('+', b[j - 1])
        };
        out.push(mark);
        out.push_str(text);
        out.push('\n');
    }
    out
}

/// An answer for a place that draws no view, in the person's language.
pub fn plain(markdown: &str, words: &Words, locale: &str, shows: Shows) -> Plain {
    let mut scope = Scope::new();
    starting(markdown, 0, &mut scope);
    let mut writer = Writer {
        words,
        locale,
        shows,
        scope,
        out: Plain::default(),
    };
    let text = writer.markdown(markdown, 0);
    writer.out.markdown = text;
    writer.out
}

/// A view of an answer that cannot be drawn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    /// Its place in the text.
    pub range: Range<usize>,
    pub name: String,
    /// What is wrong, in words for the assistant that wrote it.
    pub why: String,
}

/// The views of an answer that cannot be drawn, in their order.
pub fn problems(markdown: &str) -> Vec<Problem> {
    find(markdown)
        .0
        .into_iter()
        .filter_map(|f| {
            let why = contract::read(&f.name, &f.body).err()?;
            Some(Problem {
                range: f.range,
                name: f.name,
                why,
            })
        })
        .collect()
}

/// An answer with its views that are `wrong` replaced by those of `again`, one for one. A new one that
/// cannot be drawn either changes nothing, nor does one that no longer reads what it was made to read: it
/// would show a table of nothing in place of a live one.
pub fn mend(markdown: &str, wrong: &[Problem], again: &str) -> String {
    let (new, _) = find(again);
    if new.len() != wrong.len() {
        return markdown.to_owned();
    }
    let mut out = markdown.to_owned();
    // From the end: the places of those before stay right.
    for (old, new) in wrong.iter().zip(&new).rev() {
        let same_source = !live::meant_live(&markdown[old.range.clone()]) || live::meant_live(&new.body);
        if same_source && contract::read(&new.name, &new.body).is_ok() {
            let mut block = again[new.range.clone()].to_owned();
            if markdown[old.range.clone()].ends_with('\n') && !block.ends_with('\n') {
                block.push('\n');
            }
            out.replace_range(old.range.clone(), &block);
        }
    }
    out
}
