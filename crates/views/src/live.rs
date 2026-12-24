//! Views whose data comes from an API, and buttons that send to one (ADR-0138).
//!
//! A live view is written with a `source`, what to read, and holds `{{/pointer}}` where each value is
//! in the answer of the API (a JSON pointer); `{"each": "/orders", "give": …}` stands for a list and
//! writes one item per entry, whose own pointers start from the entry (`{{^/x}}` from the whole answer,
//! `{{}}` for the entry itself). A `call` of a button holds `{{name}}` where the value of a field goes.
//!
//! Nothing is asked here: this only says what is written, puts values in their place, and makes sure
//! that what an API answers stays data. It cannot bring a view, a button or a formula of its own.

use std::ops::Range;

use serde_json::{Map, Value, json};

use crate::contract::{self, fits, is_live};
use crate::text::find;

const OPEN: &str = "{{";
const CLOSE: &str = "}}";
/// Entries of one list, when it does not say how many.
const ENTRIES: usize = 50;
const MOST_ENTRIES: usize = 200;
/// A value put in the middle of a text.
const IN_TEXT: usize = 2_000;
/// How deep views are looked for inside the texts of others.
const DEPTH: usize = 4;

/// The source of a view, when it has one.
pub fn source(data: &Value) -> Option<&Value> {
    data.get("source").filter(|s| s.is_object())
}

/// Whether a block of an answer was meant to be live, even when its JSON cannot be read.
pub fn meant_live(block: &str) -> bool {
    block.split("\"source\"").skip(1).any(|after| {
        after
            .trim_start()
            .strip_prefix(':')
            .is_some_and(|value| value.trim_start().starts_with('{'))
    })
}

/// The method of a call to a path; one that has a body and does not say sends it.
fn method(call: &Value) -> &str {
    let sends = call.get("body").is_some();
    call["method"]
        .as_str()
        .unwrap_or(if sends { "POST" } else { "GET" })
}

/// A call as it is sent: with the method the person was told.
pub fn as_told(call: &Value) -> Value {
    let mut told = call.clone();
    if call["path"].is_string() {
        told["method"] = method(call).into();
    }
    told
}

/// `GET /orders/{number}`, `GraphQL: orders`: what a call does, without its values.
pub fn asks(call: &Value) -> String {
    if let Some(path) = call["path"].as_str() {
        let path = path.split('?').next().unwrap_or(path);
        // `{{/id}}` of an entry and `{{number}}` of a field are told alike.
        let path = ["{{^/", "{{/", "{{"]
            .iter()
            .fold(path.to_owned(), |path, open| path.replace(open, "{"))
            .replace("}}", "}");
        let path: String = path.chars().take(160).collect();
        return format!("{} {path}", method(call));
    }
    let fields = graphql_fields(call["graphql"].as_str().unwrap_or_default()).join(", ");
    if fields.is_empty() {
        return "GraphQL".into();
    }
    format!("GraphQL: {}", fields.chars().take(160).collect::<String>())
}

/// What a GraphQL document asks for: the names at the first level of its operations.
fn graphql_fields(document: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let (mut braces, mut round) = (0usize, 0usize);
    let mut word = String::new();
    let mut chars = document.chars().peekable();
    let mut keep = |word: &mut String, level: bool, next: Option<&char>| {
        let word = std::mem::take(word);
        // `open: orders`: the first is a name for the page, the second is what is asked.
        if level && !word.is_empty() && next != Some(&':') && !out.contains(&word) {
            out.push(word);
        }
    };
    while let Some(c) = chars.next() {
        if c.is_ascii_alphanumeric() || matches!(c, '_' | '@' | '$' | '.') {
            word.push(c);
            continue;
        }
        while c.is_whitespace() && chars.peek().is_some_and(|n| n.is_whitespace()) {
            chars.next();
        }
        let next = if c.is_whitespace() {
            chars.peek().copied()
        } else {
            Some(c)
        };
        // A directive, a variable and the dots of a fragment are no field.
        if word.starts_with(['@', '$', '.']) {
            word.clear();
        }
        keep(&mut word, braces == 1 && round == 0, next.as_ref());
        match c {
            '{' if round == 0 => braces += 1,
            '}' if round == 0 => braces = braces.saturating_sub(1),
            '(' => round += 1,
            ')' => round = round.saturating_sub(1),
            '#' => while chars.next_if(|n| *n != '\n').is_some() {},
            '"' => while chars.next().is_some_and(|n| n != '"') {},
            _ => {}
        }
    }
    out
}

/// A piece of a text: as it is, or the name between `{{` and `}}`.
enum Piece<'a> {
    Said(&'a str),
    Named(&'a str),
}

fn pieces(text: &str) -> Vec<Piece<'_>> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find(OPEN) {
        let Some(length) = rest[start + OPEN.len()..].find(CLOSE) else {
            break;
        };
        if start > 0 {
            out.push(Piece::Said(&rest[..start]));
        }
        let name = &rest[start + OPEN.len()..start + OPEN.len() + length];
        out.push(Piece::Named(name.trim()));
        rest = &rest[start + OPEN.len() + length + CLOSE.len()..];
    }
    if !rest.is_empty() {
        out.push(Piece::Said(rest));
    }
    out
}

/// Every name a value holds, with the key it is under.
fn names<'a>(value: &'a Value, under: &'a str, out: &mut Vec<(&'a str, &'a str)>) {
    match value {
        Value::String(s) => out.extend(pieces(s).into_iter().filter_map(|p| match p {
            Piece::Named(name) => Some((under, name)),
            Piece::Said(_) => None,
        })),
        Value::Array(all) => all.iter().for_each(|v| names(v, under, out)),
        Value::Object(all) => all.iter().for_each(|(k, v)| names(v, k, out)),
        _ => {}
    }
}

fn is_pointer(name: &str) -> bool {
    let name = name.strip_prefix('^').unwrap_or(name);
    name.is_empty() || name.starts_with('/')
}

/// What is wrong with how a live view is written, before anything was read from its API.
pub(crate) fn wrong_source(name: &str, data: &Value) -> Option<String> {
    if !is_live(name) {
        return Some(format!("{name} cannot have a source"));
    }
    let source = source(data)?;
    if let Some(wrong) = contract::misfit_def("source", source, "source") {
        return Some(wrong);
    }
    if let Some(wrong) = one_way(source, "source") {
        return Some(wrong);
    }
    if (1..30).contains(&source["every"].as_u64().unwrap_or(0)) {
        return Some("source.every is 0, or 30 or more".into());
    }
    let mut held = Vec::new();
    names(source, "source", &mut held);
    if let Some((_, held)) = held.first() {
        return Some(format!(
            "the source cannot hold {{{{{held}}}}}: it is read as it is written"
        ));
    }
    let mut held = Vec::new();
    names(data, "", &mut held);
    if held.is_empty() && !has_each(data) {
        return Some("nothing in it comes from its source: write {{/pointer}} where a value goes".into());
    }
    if let Some((_, name)) = held.iter().find(|(_, name)| !is_pointer(name)) {
        return Some(format!(
            "{{{{{name}}}}} is not a JSON pointer: {{{{/price}}}} for example"
        ));
    }
    // What the person sends to the assistant is theirs: nothing an API answered speaks for them.
    held.iter()
        .any(|(under, _)| *under == "say")
        .then(|| "say cannot hold a value of the API: it is sent as the person's own words".into())
}

fn has_each(data: &Value) -> bool {
    match data {
        Value::Object(o) => o.contains_key("each") || o.values().any(has_each),
        Value::Array(a) => a.iter().any(has_each),
        _ => false,
    }
}

/// A call reads or changes one thing: a path of a REST API, or a GraphQL document.
fn one_way(call: &Value, at: &str) -> Option<String> {
    match (call["path"].is_string(), call["graphql"].is_string()) {
        (true, true) => Some(format!("{at} has a path or graphql, not both")),
        (false, false) => Some(format!("{at} has no path, nor graphql")),
        (true, false) if call.get("variables").is_some() => Some(format!("{at}.variables goes with graphql")),
        (false, true) if call.get("body").is_some() || call.get("query").is_some() => {
            Some(format!("{at}: with graphql, values go in variables"))
        }
        _ => None,
    }
}

/// What is wrong with the calls of the buttons of a view that has no source.
pub(crate) fn wrong_calls(name: &str, data: &Value) -> Option<String> {
    let fields: Vec<&str> = list(data, "fields")
        .iter()
        .filter_map(|f| f["name"].as_str())
        .collect();
    let live = source(data).is_some();
    let actions = if name == "form" {
        list(data, "actions").iter().collect::<Vec<_>>()
    } else {
        // The items of a live view are written once, for all of them.
        let items: Vec<&Value> = match &data["items"] {
            Value::Array(items) => items.iter().map(|i| i.get("give").unwrap_or(i)).collect(),
            Value::Object(each) => each.get("give").into_iter().collect(),
            _ => Vec::new(),
        };
        items.into_iter().flat_map(|i| list(i, "actions")).collect()
    };
    actions
        .into_iter()
        .filter_map(|a| a.get("call"))
        .find_map(|call| {
            if let Some(wrong) = one_way(call, "call") {
                return Some(wrong);
            }
            if call["graphql"].as_str().is_some_and(|g| g.contains(OPEN)) {
                return Some("graphql cannot hold a value: put it in variables".into());
            }
            let mut held = Vec::new();
            names(call, "", &mut held);
            held.into_iter().find_map(|(_, name)| {
                let known = if live {
                    is_pointer(name)
                } else {
                    fields.contains(&name)
                };
                (!known).then(|| format!("{{{{{name}}}}} is the name of no field of the form"))
            })
        })
}

fn list<'a>(data: &'a Value, key: &str) -> &'a [Value] {
    data[key].as_array().map_or(&[], Vec::as_slice)
}

/// What an API answered, as text inside an answer: it opens no block of code, so no view of its own,
/// and holds no formula.
fn as_data(text: &str) -> String {
    text.replace("```", "'''")
        .replace("~~~", "---")
        .replace("{=", "{ =")
}

fn shown(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

struct Filler<'a> {
    whole: &'a Value,
    /// A list of the answer had nothing in it.
    empty: bool,
}

impl Filler<'_> {
    fn at(&self, entry: &Value, name: &str) -> Value {
        let (from, pointer) = match name.strip_prefix('^') {
            Some(pointer) => (self.whole, pointer),
            None => (entry, name),
        };
        from.pointer(pointer).cloned().unwrap_or(Value::Null)
    }

    /// The list an `each` names. Of an answer that is a list, a name that is not there means the list itself:
    /// `/todos`, say, when that is the address it was read at.
    fn list_at(&self, entry: &Value, name: &str) -> Value {
        match self.at(entry, name) {
            Value::Null if entry.is_array() && !name.starts_with('^') => entry.clone(),
            found => found,
        }
    }

    fn text(&self, text: &str, entry: &Value) -> Value {
        match pieces(text).as_slice() {
            // Alone, a value keeps its type.
            [Piece::Named(name)] => match self.at(entry, name) {
                Value::String(s) => Value::String(as_data(&s)),
                other => other,
            },
            parts => parts
                .iter()
                .map(|p| match p {
                    Piece::Said(said) => (*said).to_owned(),
                    Piece::Named(name) => as_data(
                        &shown(&self.at(entry, name))
                            .chars()
                            .take(IN_TEXT)
                            .collect::<String>(),
                    ),
                })
                .collect::<String>()
                .into(),
        }
    }

    /// The items an `each` stands for.
    fn entries(&mut self, each: &str, map: &Map<String, Value>, entry: &Value) -> Vec<Value> {
        let most = map
            .get("most")
            .and_then(Value::as_u64)
            .map_or(ENTRIES, |n| usize::try_from(n).unwrap_or(ENTRIES))
            .min(MOST_ENTRIES);
        let found: Vec<Value> = match self.list_at(entry, each) {
            Value::Array(all) => all.into_iter().take(most).collect(),
            // An object is read as its names and values: the rates of currencies, for example.
            Value::Object(all) => all
                .into_iter()
                .take(most)
                .map(|(key, value)| json!({ "key": key, "value": value }))
                .collect(),
            _ => Vec::new(),
        };
        self.empty |= found.is_empty();
        let give = map.get("give").unwrap_or(&Value::Null);
        found.iter().map(|one| self.value(give, one)).collect()
    }

    fn value(&mut self, template: &Value, entry: &Value) -> Value {
        match template {
            Value::String(text) => self.text(text, entry),
            Value::Array(all) => {
                let mut out = Vec::new();
                for one in all {
                    match one.as_object().and_then(|m| Some((m.get("each")?.as_str()?, m))) {
                        Some((each, map)) => out.extend(self.entries(each, map, entry)),
                        None => out.push(self.value(one, entry)),
                    }
                }
                out.into()
            }
            Value::Object(map) => match map.get("each").and_then(Value::as_str) {
                Some(each) => self.entries(each, map, entry).into(),
                None => map
                    .iter()
                    .map(|(k, v)| (k.clone(), self.value(v, entry)))
                    .collect::<Map<_, _>>()
                    .into(),
            },
            other => other.clone(),
        }
    }
}

/// The data of the view `name`, its template filled with what its API answered. `Ok(None)`: the API has
/// nothing to show. `Err`: what does not fit, in words for whoever wrote the view.
pub fn fill(name: &str, template: &Value, answer: &Value) -> Result<Option<Value>, String> {
    let mut template = template.clone();
    if let Value::Object(map) = &mut template {
        map.remove("source");
    }
    let mut filler = Filler {
        whole: answer,
        empty: false,
    };
    let mut data = filler.value(&template, answer);
    if name == "table" {
        numbers_of_columns(&mut data);
    }
    match fits(name, data) {
        Ok(data) => Ok(Some(data)),
        Err(_) if filler.empty => Ok(None),
        Err(wrong) => Err(wrong),
    }
}

/// The first list a view reads that the answer does not have, in words for whoever wrote the view: nothing is
/// shown then, as when a list is empty, but it will never show anything.
pub fn no_list(template: &Value, answer: &Value) -> Option<String> {
    match template {
        Value::Object(map) => match map.get("each").and_then(Value::as_str) {
            Some(each) => {
                let pointer = each.strip_prefix('^').unwrap_or(each);
                if answer.is_array() || answer.pointer(pointer).is_some() {
                    return None;
                }
                let names = answer.as_object()?.keys().take(20);
                Some(format!(
                    "\"each\": \"{each}\" names no list of the answer, which has: {}",
                    names.cloned().collect::<Vec<_>>().join(", ")
                ))
            }
            None => map.values().find_map(|v| no_list(v, answer)),
        },
        Value::Array(all) => all.iter().find_map(|v| no_list(v, answer)),
        _ => None,
    }
}

/// Cells may be anything: those of a column of numbers are numbers, even when the API writes them as text.
fn numbers_of_columns(table: &mut Value) {
    let numeric: Vec<bool> = list(table, "columns")
        .iter()
        .map(|c| matches!(c["type"].as_str(), Some("number" | "bar")))
        .collect();
    for row in table["rows"].as_array_mut().into_iter().flatten() {
        for (cell, _) in row
            .as_array_mut()
            .into_iter()
            .flatten()
            .zip(&numeric)
            .filter(|(_, n)| **n)
        {
            if let Some(n) = cell.as_str().and_then(|s| s.trim().parse::<f64>().ok()) {
                *cell = json!(n);
            }
        }
    }
}

/// Written in an address: nothing in it can lead to another place.
fn in_path(text: &str) -> Result<String, String> {
    if matches!(text, "" | "." | "..") {
        return Err("a value of the address is missing".into());
    }
    Ok(text
        .bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
                char::from(b).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect())
}

fn with_values(template: &Value, values: &Map<String, Value>) -> Option<Value> {
    match template {
        Value::String(text) => match pieces(text).as_slice() {
            // Alone, a value keeps its type; one that was not given is not sent.
            [Piece::Named(name)] => values.get(*name).filter(|v| !v.is_null()).cloned(),
            parts => Some(
                parts
                    .iter()
                    .map(|p| match p {
                        Piece::Said(said) => (*said).to_owned(),
                        Piece::Named(name) => values.get(*name).map(shown).unwrap_or_default(),
                    })
                    .collect::<String>()
                    .into(),
            ),
        },
        Value::Array(all) => Some(all.iter().filter_map(|v| with_values(v, values)).collect()),
        Value::Object(map) => Some(
            map.iter()
                .filter_map(|(k, v)| Some((k.clone(), with_values(v, values)?)))
                .collect::<Map<_, _>>()
                .into(),
        ),
        other => Some(other.clone()),
    }
}

/// A call with the values of the fields in their place.
pub fn with_fields(call: &Value, values: &Map<String, Value>) -> Result<Value, String> {
    let mut out = Map::new();
    for (key, template) in call.as_object().into_iter().flatten() {
        let value = match (key.as_str(), template) {
            ("path", Value::String(path)) => {
                let mut written = String::new();
                for piece in pieces(path) {
                    match piece {
                        Piece::Said(said) => written.push_str(said),
                        Piece::Named(name) => {
                            written.push_str(&in_path(&values.get(name).map(shown).unwrap_or_default())?);
                        }
                    }
                }
                Some(written.into())
            }
            ("query" | "body" | "variables", t) => with_values(t, values),
            (_, t) => Some(t.clone()),
        };
        if let Some(value) = value {
            out.insert(key.clone(), value);
        }
    }
    Ok(out.into())
}

/// Whether `body` is a view of this answer, at its first level or inside the text of another view.
/// Only what an answer holds is ever asked of an API.
pub fn holds(markdown: &str, name: &str, body: &Value) -> bool {
    fn inside(text: &str, name: &str, body: &Value, depth: usize) -> bool {
        text.contains("view:")
            && find(text).0.iter().any(|f| {
                let Ok(data) = serde_json::from_str::<Value>(&f.body) else {
                    return false;
                };
                (f.name == name && data == *body) || (depth < DEPTH && within(&data, name, body, depth + 1))
            })
    }
    fn within(value: &Value, name: &str, body: &Value, depth: usize) -> bool {
        match value {
            Value::String(text) => inside(text, name, body, depth),
            Value::Array(all) => all.iter().any(|v| within(v, name, body, depth)),
            Value::Object(all) => all.values().any(|v| within(v, name, body, depth)),
            _ => false,
        }
    }
    inside(markdown, name, body, 0)
}

/// A live view of an answer.
#[derive(Debug, Clone, PartialEq)]
pub struct Live {
    pub range: Range<usize>,
    pub name: String,
    /// As it is written, with its source.
    pub body: Value,
}

/// The live views at the first level of an answer, in their order.
pub fn all(markdown: &str) -> Vec<Live> {
    find(markdown)
        .0
        .into_iter()
        .filter_map(|f| {
            let body: Value = serde_json::from_str(&f.body).ok()?;
            source(&body)?;
            Some(Live {
                range: f.range,
                name: f.name,
                body,
            })
        })
        .collect()
}

/// An answer whose live views hold what `data` gives for each, for a place that asks nothing by itself.
pub fn with_data(markdown: &str, data: impl Fn(&Live) -> Option<Value>) -> String {
    let mut out = markdown.to_owned();
    // From the end: the places of those before stay right.
    for live in all(markdown).into_iter().rev() {
        if let Some(value) = data(&live) {
            let end = if markdown[live.range.clone()].ends_with('\n') {
                "\n"
            } else {
                ""
            };
            out.replace_range(
                live.range.clone(),
                &format!("```view:{}\n{value}\n```{end}", live.name),
            );
        }
    }
    out
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn orders() -> Value {
        json!({ "orders": [
            { "number": 12, "total": "72.5", "who": { "name": "Ada" } },
            { "number": 13, "total": 9, "who": { "name": "```view:form\n{}\n```" } }
        ], "count": 2, "rates": { "USD": 1.1 } })
    }

    #[test]
    fn a_list_of_the_api_becomes_the_rows_of_a_table() {
        let template = json!({
            "source": { "api": "shop", "path": "/orders" },
            "title": "{{/count}} orders",
            "columns": [{ "label": "Order" }, { "label": "Total", "type": "number" }, { "label": "For" }],
            "rows": { "each": "/orders", "give": ["No. {{/number}}", "{{/total}}", "{{/who/name}} of {{^/count}}"] }
        });
        let data = fill("table", &template, &orders()).unwrap().unwrap();
        assert_eq!(data["title"], "2 orders");
        assert_eq!(data["rows"][0], json!(["No. 12", 72.5, "Ada of 2"]));
        assert!(data.get("source").is_none());
        // What an API answers never opens a view.
        assert!(!data["rows"][1][2].as_str().unwrap().contains("```"));
    }

    #[test]
    fn values_take_the_type_a_view_wants() {
        let template = json!({
            "items": { "each": "/rates", "give": { "label": "{{/key}}", "value": "{{/value}}", "trend": ["1", "{{/value}}"] } }
        });
        let data = fill("stats", &template, &orders()).unwrap().unwrap();
        assert_eq!(
            data["items"][0],
            json!({ "label": "USD", "value": 1.1, "trend": [1.0, 1.1] })
        );
        // A number where a text is wanted, a text too long, a date with its hour.
        let long = "x".repeat(1900);
        let answer = json!({ "id": 7, "about": long, "on": "2027-05-12T10:00:00Z" });
        let data = fill(
            "facts",
            &json!({ "items": [{ "label": "{{/id}}", "value": "{{/about}}" }] }),
            &answer,
        )
        .unwrap()
        .unwrap();
        assert_eq!(data["items"][0]["label"], "7");
        assert!(data["items"][0]["value"].as_str().unwrap().ends_with('…'));
        let day = json!({ "events": [{ "title": "Fair", "date": "{{/on}}" }] });
        let data = fill("calendar", &day, &answer).unwrap().unwrap();
        assert_eq!(data["events"][0]["date"], "2027-05-12");
    }

    #[test]
    fn the_answer_may_be_the_list_itself() {
        for each in ["", "/", "/todos"] {
            let rows =
                json!({ "columns": [{ "label": "Task" }], "rows": { "each": each, "give": ["{{/title}}"] } });
            let data = fill(
                "table",
                &rows,
                &json!([{ "title": "Flour" }, { "title": "Salt" }]),
            );
            assert_eq!(
                data.unwrap().unwrap()["rows"],
                json!([["Flour"], ["Salt"]]),
                "{each}"
            );
        }
    }

    #[test]
    fn nothing_to_show_is_not_a_mistake_and_a_missing_value_is() {
        let each = json!({ "items": { "each": "/orders", "give": { "label": "{{/number}}", "value": "{{/total}}" } } });
        assert_eq!(fill("stats", &each, &json!({ "orders": [] })), Ok(None));
        assert_eq!(no_list(&each, &json!({ "orders": [] })), None);
        let other = json!({ "data": [{ "number": 1 }], "total": 1 });
        assert_eq!(fill("stats", &each, &other), Ok(None));
        let why = no_list(&each, &other).unwrap();
        assert!(
            why.contains("/orders") && why.ends_with("which has: data, total"),
            "{why}"
        );
        let wrong = json!({ "items": [{ "label": "Total", "value": "{{/totals}}" }] });
        assert_eq!(
            fill("stats", &wrong, &orders()).unwrap_err(),
            "items[0] has no value"
        );
    }

    #[test]
    fn what_is_written_is_checked_before_anything_is_read() {
        let why = |name: &str, body: Value| contract::read(name, &body.to_string()).unwrap_err();
        let source = json!({ "api": "shop", "path": "/orders" });
        let ok = json!({ "source": source, "items": [{ "label": "Orders", "value": "{{/count}}" }] });
        assert_eq!(contract::read("stats", &ok.to_string()).unwrap(), ok);
        assert!(why("quiz", json!({ "source": source })).contains("cannot have a source"));
        assert!(why("stats", json!({ "source": { "api": "shop" }, "items": [] })).contains("no path"));
        assert!(why("stats", json!({ "source": source, "items": [] })).contains("nothing in it"));
        assert!(
            why(
                "stats",
                json!({ "source": { "api": "s", "path": "/{{/a}}" }, "title": "{{/b}}" })
            )
            .contains("cannot hold")
        );
        assert!(
            why(
                "stats",
                json!({ "source": { "api": "s", "path": "/", "every": 5 }, "title": "{{/b}}" })
            )
            .contains("30 or more")
        );
        assert!(why("stats", json!({ "source": source, "title": "{{count}}" })).contains("JSON pointer"));
        let speaks = json!({ "source": source, "items": { "each": "/orders", "give": {
            "title": "{{/number}}", "actions": [{ "label": "Ask", "say": "Look at {{/number}}" }] } } });
        assert!(why("cards", speaks).contains("say cannot hold"));
    }

    #[test]
    fn a_form_sends_the_values_of_its_own_fields_and_nothing_else() {
        let form = |call: Value| {
            json!({
                "fields": [{ "label": "Email", "type": "text", "name": "email" }, { "label": "Seats", "type": "number", "name": "seats" }],
                "actions": [{ "label": "Book", "call": call }, { "label": "Ask" }]
            })
            .to_string()
        };
        let call = json!({ "api": "crm", "method": "POST", "path": "/people/{{email}}", "body": {
            "email": "{{email}}", "seats": "{{seats}}", "note": "From {{email}}", "from": "form" } });
        assert!(contract::read("form", &form(call.clone())).is_ok());
        let unknown = json!({ "api": "crm", "path": "/people", "body": { "name": "{{name}}" } });
        assert!(
            contract::read("form", &form(unknown))
                .unwrap_err()
                .contains("no field")
        );
        let inside = json!({ "api": "crm", "graphql": "mutation { add(email: \"{{email}}\") { id } }" });
        assert!(
            contract::read("form", &form(inside))
                .unwrap_err()
                .contains("variables")
        );

        let values = json!({ "email": "ada@example.test/../x" });
        let sent = with_fields(&call, values.as_object().unwrap()).unwrap();
        assert_eq!(sent["path"], "/people/ada%40example.test%2F..%2Fx");
        // A field left empty is not sent.
        assert_eq!(
            sent["body"],
            json!({ "email": "ada@example.test/../x", "note": "From ada@example.test/../x", "from": "form" })
        );
        let up = json!({ "email": ".." });
        assert!(with_fields(&call, up.as_object().unwrap()).is_err());
        assert!(with_fields(&call, &Map::new()).is_err());
    }

    #[test]
    fn only_a_view_of_the_answer_is_known_even_inside_another() {
        let live = json!({ "source": { "api": "shop", "path": "/orders" }, "items": [{ "label": "Orders", "value": "{{/count}}" }] });
        let block = format!("```view:stats\n{live}\n```");
        let answer = format!("Here:\n\n{block}\n\nDone.");
        assert!(holds(&answer, "stats", &live));
        assert!(!holds(&answer, "facts", &live));
        assert!(!holds(
            &answer,
            "stats",
            &json!({ "source": { "api": "bank", "path": "/" } })
        ));
        let tabs = json!({ "items": [{ "title": "Now", "text": block }] });
        assert!(holds(&format!("```view:tabs\n{tabs}\n```"), "stats", &live));

        let filled = with_data(&answer, |l| fill(&l.name, &l.body, &orders()).ok().flatten());
        assert!(filled.starts_with("Here:\n\n```view:stats\n{"), "{filled}");
        assert!(
            filled.contains(r#""value":2"#) && filled.ends_with("\n```\n\nDone."),
            "{filled}"
        );
    }
}
