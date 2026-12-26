//! An answer that can live on as an app (ADR-0139): whether it does something once it is written, what
//! its views ask of APIs, and values to show it with when nothing was read.

use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};
use serde_json::{Map, Value, json};

use crate::contract;
use crate::live;
use crate::text::{Problem, find};

/// How deep views are looked for inside the texts of others.
const DEPTH: usize = 4;

/// One thing a page asks of an API.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Asked {
    /// The name its views give the API.
    pub api: String,
    /// `GET /orders`, `POST /orders/{id}/sent`, `GraphQL: orders`.
    pub asks: String,
    /// A button sends it; otherwise a view reads it.
    pub sends: bool,
}

/// Every view of a text, those inside the texts of others too.
fn each_view(markdown: &str, seen: &mut impl FnMut(&str, &Value)) {
    fn inside(text: &str, depth: usize, seen: &mut impl FnMut(&str, &Value)) {
        if depth > DEPTH || !text.contains("view:") {
            return;
        }
        for f in find(text).0 {
            if let Ok(data) = serde_json::from_str::<Value>(&f.body) {
                seen(&f.name, &data);
                within(&data, depth + 1, seen);
            }
        }
    }
    fn within(value: &Value, depth: usize, seen: &mut impl FnMut(&str, &Value)) {
        match value {
            Value::String(text) => inside(text, depth, seen),
            Value::Array(all) => all.iter().for_each(|v| within(v, depth, seen)),
            Value::Object(all) => all.values().for_each(|v| within(v, depth, seen)),
            _ => {}
        }
    }
    inside(markdown, 0, seen);
}

/// The calls of the buttons of a view: under any `actions`, whether the view is live or not.
fn calls<'a>(value: &'a Value, out: &mut Vec<&'a Value>) {
    match value {
        Value::Array(all) => all.iter().for_each(|v| calls(v, out)),
        Value::Object(all) => {
            for (key, v) in all {
                if key == "actions" {
                    let actions = v.as_array().into_iter().flatten();
                    out.extend(actions.filter_map(|a| a.get("call").filter(|c| c.is_object())));
                } else {
                    calls(v, out);
                }
            }
        }
        _ => {}
    }
}

/// What the views of a page ask of APIs, once each, in the order of their names.
pub fn asked(markdown: &str) -> Vec<Asked> {
    let mut out = Vec::new();
    each_view(markdown, &mut |_, data| {
        let mut ask = |call: &Value, sends: bool| {
            out.push(Asked {
                api: call["api"].as_str().unwrap_or_default().to_owned(),
                asks: live::asks(call),
                sends,
            });
        };
        if let Some(source) = live::source(data) {
            ask(source, false);
        }
        let mut all = Vec::new();
        calls(data, &mut all);
        all.into_iter().for_each(|c| ask(c, true));
    });
    out.sort();
    out.dedup();
    out
}

/// The APIs the views of a page name, once each.
pub fn apis(markdown: &str) -> Vec<String> {
    let mut all: Vec<String> = asked(markdown).into_iter().map(|a| a.api).collect();
    all.dedup();
    all
}

/// The views of an answer that read or send to an API nobody connected: `known` are the names there are.
pub fn misnamed(markdown: &str, known: &[&str]) -> Vec<Problem> {
    let found = find(markdown).0.into_iter();
    found
        .filter_map(|f| {
            let unknown = apis(&markdown[f.range.clone()])
                .into_iter()
                .find(|api| !known.contains(&api.as_str()))?;
            Some(Problem {
                range: f.range,
                name: f.name,
                why: format!(
                    "no connected API is named \"{unknown}\"; the names are: {}",
                    known.join(", ")
                ),
            })
        })
        .collect()
}

/// The first title of a page: a heading of its text, or that of its first view with one.
pub fn title(markdown: &str) -> Option<String> {
    let heading = Parser::new_ext(markdown, Options::ENABLE_TABLES)
        .skip_while(|e| !matches!(e, Event::Start(Tag::Heading { .. })))
        .take_while(|e| !matches!(e, Event::End(TagEnd::Heading(_))))
        .filter_map(|e| match e {
            Event::Text(t) | Event::Code(t) => Some(t.into_string()),
            _ => None,
        })
        .collect::<String>();
    let of_view = || {
        let mut found = None;
        each_view(markdown, &mut |_, data| {
            let title = data["title"].as_str().map(str::trim).filter(|t| !t.is_empty());
            if found.is_none() {
                found = title.map(str::to_owned);
            }
        });
        found
    };
    Some(heading.trim().to_owned())
        .filter(|t| !t.is_empty())
        .or_else(of_view)
}

/// Whether an answer does something once it is written, so that it is worth keeping as an app: it has
/// settings (sliders, fields, quantities), or it reads or sends to an API. The apps decide it the same
/// way before they show the button (`contracts/answer-apps.json`).
pub fn can_be_app(markdown: &str) -> bool {
    let mut does = false;
    each_view(markdown, &mut |name, data| {
        let quantity = || {
            let items = data["items"].as_array().into_iter().flatten();
            name == "cards" && items.into_iter().any(|i| i["quantity"].is_object())
        };
        does |= name == "controls" || live::source(data).is_some() || quantity();
        if !does {
            let mut all = Vec::new();
            calls(data, &mut all);
            does = !all.is_empty();
        }
    });
    does
}

/// The page with other names for its APIs, wherever a view reads or sends.
pub fn with_apis(markdown: &str, name: &impl Fn(&str) -> String) -> String {
    changed(markdown, &|key, value| {
        let api = value.get("api")?.as_str()?;
        (key == "source" || key == "call").then(|| {
            let mut value = value.clone();
            value["api"] = name(api).into();
            value
        })
    })
}

/// The page where `change` gives something else for what a view holds under a key, however deep the view is.
pub(crate) fn changed(markdown: &str, change: &impl Fn(&str, &Value) -> Option<Value>) -> String {
    fn within(value: &mut Value, depth: usize, change: &impl Fn(&str, &Value) -> Option<Value>) {
        match value {
            Value::String(text) if depth <= DEPTH && text.contains("view:") => {
                *text = page(text, depth + 1, change);
            }
            Value::Array(all) => all.iter_mut().for_each(|v| within(v, depth, change)),
            Value::Object(all) => {
                for (key, v) in all {
                    if let Some(other) = change(key, v) {
                        *v = other;
                    }
                    within(v, depth, change);
                }
            }
            _ => {}
        }
    }
    fn page(text: &str, depth: usize, change: &impl Fn(&str, &Value) -> Option<Value>) -> String {
        let mut out = text.to_owned();
        for f in find(text).0.into_iter().rev() {
            let Ok(mut data) = serde_json::from_str::<Value>(&f.body) else {
                continue;
            };
            let before = data.clone();
            within(&mut data, depth, change);
            if data != before {
                let end = if text[f.range.clone()].ends_with('\n') {
                    "\n"
                } else {
                    ""
                };
                out.replace_range(f.range.clone(), &format!("```view:{}\n{data}\n```{end}", f.name));
            }
        }
        out
    }
    page(markdown, 0, change)
}

/// Entries shown of a list in a sample.
const SHOWN: usize = 3;

/// A page with made-up values where its views would show those of an API: for its picture, never with
/// what somebody read.
pub fn sample(markdown: &str) -> String {
    live::with_data(markdown, |l| {
        let mut template = l.body.clone();
        if let Value::Object(map) = &mut template {
            map.remove("source");
        }
        let numeric: Vec<bool> = template["columns"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|c| matches!(c["type"].as_str(), Some("number" | "bar")))
            .collect();
        // Words where a view takes them, numbers where it wants numbers.
        [false, true]
            .into_iter()
            .find_map(|numbers| contract::fits(&l.name, made_up(&template, "", 0, numbers, &numeric)).ok())
    })
}

/// The keys under which a view wants a number.
const NUMBERS: [&str; 12] = [
    "value", "values", "data", "total", "max", "min", "lat", "lon", "percent", "change", "trend", "y",
];
const DATES: [&str; 5] = ["date", "start", "end", "at", "when"];

fn made_up(template: &Value, key: &str, entry: usize, numbers: bool, numeric: &[bool]) -> Value {
    let list = |each: &Map<String, Value>| -> Vec<Value> {
        let give = each.get("give").unwrap_or(&Value::Null);
        (0..SHOWN)
            .map(|n| made_up(give, key, n, numbers, numeric))
            .collect()
    };
    let is_list = |v: &Value| v.get("each").is_some();
    match template {
        Value::String(text) if text.contains("{{") => {
            let alone = text.starts_with("{{") && text.ends_with("}}") && text.matches("{{").count() == 1;
            if alone && DATES.contains(&key) {
                return json!(format!("2027-05-{:02}", 10 + entry));
            }
            if alone && (numbers || NUMBERS.contains(&key)) {
                return json!([24, 18, 31][entry % SHOWN]);
            }
            json!(in_words(text, entry))
        }
        // The cells of a table: those of a column of numbers are numbers.
        Value::Array(all)
            if key == "rows" && !all.iter().any(is_list) && !all.iter().any(Value::is_array) =>
        {
            all.iter()
                .enumerate()
                .map(|(n, cell)| {
                    let under = if numeric.get(n) == Some(&true) {
                        "value"
                    } else {
                        ""
                    };
                    made_up(cell, under, entry, false, &[])
                })
                .collect()
        }
        Value::Array(all) => {
            let mut out = Vec::new();
            for one in all {
                match one.as_object().filter(|_| is_list(one)) {
                    Some(each) => out.extend(list(each)),
                    None => out.push(made_up(one, key, entry, numbers, numeric)),
                }
            }
            out.into()
        }
        Value::Object(map) if is_list(template) => list(map).into(),
        Value::Object(map) => map
            .iter()
            .map(|(k, v)| (k.clone(), made_up(v, k, entry, numbers, numeric)))
            .collect::<Map<_, _>>()
            .into(),
        other => other.clone(),
    }
}

/// `No. {{/number}}` as `No. 24`, `{{/customer_name}}` as `Customer name 1`.
fn in_words(text: &str, entry: usize) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some((before, after)) = rest.split_once("{{") {
        let Some((name, after)) = after.split_once("}}") else {
            break;
        };
        out.push_str(before);
        let last = name.trim().rsplit(['/', '^']).next().unwrap_or_default();
        let words = last.replace(['_', '-'], " ");
        let mut letters = words.trim().chars();
        match letters.next() {
            Some(first) if !words.trim().chars().all(|c| c.is_ascii_digit()) => {
                out.extend(first.to_uppercase());
                out.push_str(letters.as_str());
                out.push_str(&format!(" {}", entry + 1));
            }
            _ => out.push_str(&(entry + 1).to_string()),
        }
        rest = after;
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn block(name: &str, body: &Value) -> String {
        format!("```view:{name}\n{body}\n```\n")
    }

    fn orders() -> Value {
        json!({
            "source": { "api": "shop", "path": "/orders?state=open" },
            "title": "Open orders",
            "columns": [{ "label": "Order" }, { "label": "Total", "type": "number" }],
            "rows": { "each": "/orders", "give": ["No. {{/number}}", "{{/total}}"] }
        })
    }

    fn cards() -> Value {
        json!({
            "source": { "api": "shop", "graphql": "query { open: orders(first: 5) { id } shop { name } }" },
            "items": { "each": "/data/orders", "give": { "title": "{{/customer_name}}", "actions": [
                { "label": "Sent", "call": { "api": "shop", "path": "/orders/{{/id}}/sent", "body": {} } }] } }
        })
    }

    #[test]
    fn a_page_says_what_it_asks_once_each() {
        let inside = json!({ "items": [{ "title": "More", "text": block("cards", &cards()) }] });
        let page = format!(
            "{}{}{}",
            block("table", &orders()),
            block("table", &orders()),
            block("accordion", &inside)
        );
        let asked: Vec<_> = asked(&page)
            .into_iter()
            .map(|a| (a.api, a.asks, a.sends))
            .collect();
        let shop = |asks: &str, sends| ("shop".to_owned(), asks.to_owned(), sends);
        assert_eq!(
            asked,
            [
                shop("GET /orders", false),
                shop("GraphQL: orders, shop", false),
                shop("POST /orders/{id}/sent", true),
            ]
        );
        let renamed = with_apis(&page, &|api| format!("my_{api}"));
        assert!(super::asked(&renamed).iter().all(|a| a.api == "my_shop"));
        assert!(!renamed.contains("\"shop\""));
    }

    #[test]
    fn an_answer_is_worth_an_app_when_it_does_something() {
        let cases: Value = serde_json::from_str(include_str!("../../../contracts/answer-apps.json")).unwrap();
        for case in cases["cases"].as_array().unwrap() {
            let answer = case["answer"].as_str().unwrap();
            assert_eq!(json!(can_be_app(answer)), case["app"], "{answer}");
        }
    }

    #[test]
    fn a_sample_shows_made_up_values_only() {
        let page = sample(&format!(
            "Hello.\n\n{}{}",
            block("table", &orders()),
            block("cards", &cards())
        ));
        assert!(crate::problems(&page).is_empty(), "{page}");
        assert!(!page.contains("{{") && !page.contains("source"), "{page}");
        assert!(page.contains("[\"No. Number 1\",24]"), "{page}");
        assert!(page.contains("Customer name 2"), "{page}");
    }
}
