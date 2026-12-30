//! What each view can hold (`contracts/answer-views.json`), and whether what was written fits. The
//! apps read the same file the same way (`packages/client/src/views.ts`).

use std::sync::LazyLock;

use serde::Deserialize;
use serde_json::{Map, Value};

use crate::live;

#[derive(Deserialize)]
struct Contract {
    #[serde(rename = "$defs")]
    defs: Map<String, Value>,
    views: Map<String, Value>,
    live: Live,
}

/// The views that can be filled from an API, and how it is written (`crate::live`).
#[derive(Deserialize)]
struct Live {
    about: String,
    views: Vec<String>,
    example: Value,
}

/// What is explained beside the views themselves.
pub const LIVE: &str = "live";

/// The contract is part of the program and read by a test: it cannot be invalid here.
#[allow(clippy::expect_used)]
static CONTRACT: LazyLock<Contract> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../contracts/answer-views.json")).expect("the contract of views")
});

/// The views there are, with a few words on what each is for.
pub fn names() -> impl Iterator<Item = (&'static str, &'static str)> {
    CONTRACT
        .views
        .iter()
        .map(|(name, v)| (name.as_str(), v["about"].as_str().unwrap_or_default()))
}

/// Whether the data of this view can come from an API.
pub(crate) fn is_live(name: &str) -> bool {
    CONTRACT.live.views.iter().any(|v| v == name)
}

/// Where `value` does not fit a definition of the contract.
pub(crate) fn misfit_def(def: &str, value: &Value, path: &str) -> Option<String> {
    misfit(CONTRACT.defs.get(def)?, value, path, 1)
}

/// What a view holds in a short notation: `{title?, items: [{label, value: number|formula}]}`. What is
/// not said is text.
fn shape(schema: &'static Value, depth: usize) -> String {
    if schema["$ref"] == "#/$defs/amount" {
        return "number|formula".into();
    }
    if schema["$ref"] == "#/$defs/call" {
        return "call".into();
    }
    if depth > 8 {
        return "…".into();
    }
    let schema = resolved(schema);
    if let Some(known) = schema["enum"].as_array() {
        let known: Vec<_> = known.iter().filter_map(Value::as_str).collect();
        return known.join("|");
    }
    if let Some(properties) = schema["properties"].as_object() {
        let required = list(&schema["required"]);
        // What it must have comes first, and in the same order however JSON objects are kept.
        let mut properties: Vec<_> = properties.iter().collect();
        properties.sort_by_key(|(key, _)| (!required.contains(&key.as_str()), key.as_str()));
        let parts: Vec<String> = properties
            .into_iter()
            .map(|(key, inner)| {
                // A branch of a tree holds branches.
                let of = if key == "items" && inner["items"]["$ref"] == "#/$defs/branch" && depth > 1 {
                    "[…]".to_owned()
                } else if key == "asks" {
                    // Told once, where the fields are all there is.
                    "[a field of form]".to_owned()
                } else {
                    shape(inner, depth + 1)
                };
                let key = format!("{key}{}", if required.contains(&key.as_str()) { "" } else { "?" });
                if of == "string" {
                    key
                } else {
                    format!("{key}: {of}")
                }
            })
            .collect();
        return format!("{{{}}}", parts.join(", "));
    }
    let types = list(&schema["type"]);
    match schema.get("items") {
        Some(of) if types == ["array"] => format!("[{}]", shape(of, depth + 1)),
        _ => types.join("|"),
    }
}

/// Every view on a line, with what it holds and what it is for: the part of the assistant's
/// instructions that teaches them.
pub fn index() -> &'static str {
    static INDEX: LazyLock<String> = LazyLock::new(|| {
        let lines: Vec<String> = CONTRACT
            .views
            .iter()
            .map(|(name, v)| {
                format!(
                    "{name} {}: {}",
                    shape(&v["schema"], 0),
                    v["about"].as_str().unwrap_or("")
                )
            })
            .collect();
        lines.join("\n")
    });
    &INDEX
}

/// How data and buttons are tied to an API.
fn live_help() -> String {
    let def = |name: &str| CONTRACT.defs.get(name).cloned().unwrap_or_default();
    let live = &CONTRACT.live;
    format!(
        "{about}. Views that can have a source: {views}. Read the API once with api_read first, to know \
         where each value is. The server reads the source each time and gives the page these values alone; \
         the key never leaves it. A source only reads: GET, a GraphQL query, a POST that only searches.\n\
         Values: \"{{{{/a/b}}}}\" is a JSON pointer in the answer of the API; alone it keeps its type, in a \
         text it is written in it. A list: {{\"each\": \"/orders\", \"most\": 20, \"give\": …}} writes give for \
         each entry (\"each\": \"\" when the answer itself is the list), where pointers start from the entry, {{{{^/x}}}} from the whole answer and {{{{}}}} is the \
         entry itself; the entries of an object are {{key, value}}. A card's say holds no value of the API.\n\
         source: {source}\n\nExample:\n```view:table\n{example}\n```\n\n\
         Buttons: an action of a form or of a card may have a call, which sends to an API the person \
         connected and lets change things. The person presses it, never you; they are asked once where it \
         goes. In a form, name the fields and write \"{{{{name}}}}\" in path, query, body or variables where \
         the value goes: nothing else is sent. An action of a form without a call sends the answers to you.\n\
         call: {call}\n\nExample:\n```view:form\n{form}\n```",
        about = live.about,
        views = live.views.join(", "),
        source = def("source"),
        example = live.example,
        call = def("call"),
        form = serde_json::json!({
            "title": "Book a seat",
            "fields": [{ "name": "email", "label": "Email", "type": "text", "required": true }],
            "actions": [{ "label": "Book", "call": {
                "api": "shop", "method": "POST", "path": "/bookings", "body": { "email": "{{email}}" },
                "done": "Your seat is booked."
            } }]
        }),
    )
}

/// How one view is written: what it can hold, and an example. `None` when there is no such view.
pub fn help(name: &str) -> Option<String> {
    if name == LIVE {
        return Some(live_help());
    }
    let view = CONTRACT.views.get(name)?;
    let schema = view["schema"].to_string();
    let used: Map<String, Value> = CONTRACT
        .defs
        .iter()
        .filter(|(def, _)| {
            // One definition may use another: those of the whole text are looked at.
            schema.contains(&format!("#/$defs/{def}"))
                || CONTRACT
                    .defs
                    .values()
                    .any(|d| d.to_string().contains(&format!("#/$defs/{def}")))
        })
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    let mut text = format!(
        "{}\n\nJSON Schema: {schema}",
        view["about"].as_str().unwrap_or_default()
    );
    if !used.is_empty() {
        text.push_str(&format!("\n$defs: {}", Value::Object(used)));
    }
    text.push_str(&format!("\n\nExample:\n```view:{name}\n{}\n```", view["example"]));
    Some(text)
}

fn resolved(schema: &'static Value) -> &'static Value {
    schema["$ref"]
        .as_str()
        .and_then(|r| CONTRACT.defs.get(r.trim_start_matches("#/$defs/")))
        .unwrap_or(schema)
}

fn type_of(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}

fn list(value: &Value) -> Vec<&str> {
    match value {
        Value::String(s) => vec![s],
        Value::Array(all) => all.iter().filter_map(Value::as_str).collect(),
        _ => Vec::new(),
    }
}

/// The few patterns of the contract, each read by hand: no expression is run on what is written.
fn written_as(pattern: &str, text: &str) -> bool {
    let shaped = |shape: &str| {
        text.len() == shape.len()
            && text.bytes().zip(shape.bytes()).all(|(t, s)| match s {
                b'0' => t.is_ascii_digit(),
                b'A' => t.is_ascii_uppercase(),
                _ => t == s,
            })
    };
    let hex = |s: &str| s.bytes().all(|b| b.is_ascii_hexdigit());
    match pattern {
        r"^\d{4}-\d{2}-\d{2}$" => shaped("0000-00-00"),
        r"^\d{4}-\d{2}$" => shaped("0000-00"),
        "^[A-Z]{2}$" => shaped("AA"),
        "^[A-Za-z_][A-Za-z0-9_]{0,39}$" => {
            !text.starts_with(|c: char| c.is_ascii_digit())
                && (1..=40).contains(&text.len())
                && text.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        }
        "^https?://" => text.starts_with("https://") || text.starts_with("http://"),
        "^#[0-9a-fA-F]{6}$" => text.strip_prefix('#').is_some_and(|h| h.len() == 6 && hex(h)),
        "^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$" => {
            let parts: Vec<&str> = text.split('-').collect();
            parts.iter().map(|p| p.len()).eq([8, 4, 4, 4, 12])
                && parts
                    .iter()
                    .all(|p| hex(p) && !p.bytes().any(|b| b.is_ascii_uppercase()))
        }
        // A pattern nobody taught us lets nothing through; a test reads them all.
        _ => false,
    }
}

/// Where `value` does not fit, in a few words for whoever wrote it.
fn misfit(schema: &'static Value, value: &Value, path: &str, depth: usize) -> Option<String> {
    let at = if path.is_empty() { "the view" } else { path };
    if depth > 60 {
        return Some(format!("{at} is too deep"));
    }
    let schema = resolved(schema);
    let allowed = list(&schema["type"]);
    let whole = allowed.contains(&"integer") && value.as_f64().is_some_and(|n| n.fract() == 0.0);
    if !allowed.is_empty() && !whole && !allowed.contains(&type_of(value)) {
        return Some(format!("{at} must be {}", allowed.join(" or ")));
    }
    if let Some(known) = schema["enum"].as_array()
        && !known.contains(value)
    {
        let known = list(&schema["enum"]).join(", ");
        return Some(format!("{at} must be one of {known}"));
    }
    let limit = |key: &str| schema[key].as_f64();
    #[allow(clippy::cast_precision_loss)] // lengths of texts and lists
    match value {
        Value::Number(n) => {
            let n = n.as_f64()?;
            if let Some(least) = limit("minimum").filter(|l| n < *l) {
                return Some(format!("{at} is under {least}"));
            }
            limit("maximum")
                .filter(|m| n > *m)
                .map(|most| format!("{at} is over {most}"))
        }
        Value::String(s) => {
            if limit("maxLength").is_some_and(|m| s.encode_utf16().count() as f64 > m) {
                return Some(format!("{at} is too long"));
            }
            schema["pattern"]
                .as_str()
                .filter(|p| !written_as(p, s))
                .map(|_| format!("{at} is not written as expected"))
        }
        Value::Array(items) => {
            let count = items.len() as f64;
            if let Some(least) = limit("minItems").filter(|l| count < *l) {
                return Some(format!("{at} needs {least} or more"));
            }
            if let Some(most) = limit("maxItems").filter(|m| count > *m) {
                return Some(format!("{at} has more than {most}"));
            }
            let of = schema.get("items")?;
            items
                .iter()
                .enumerate()
                .find_map(|(i, item)| misfit(of, item, &format!("{path}[{i}]"), depth + 1))
        }
        Value::Object(given) => {
            if let Some(key) = list(&schema["required"])
                .into_iter()
                .find(|k| given.get(*k).is_none_or(Value::is_null))
            {
                return Some(format!("{at} has no {key}"));
            }
            // One of these is enough: `anyOf` holds nothing but lists of what must be there.
            if let Some(ways) = schema["anyOf"].as_array() {
                let there = |k: &str| given.get(k).is_some_and(|v| !v.is_null());
                if !ways.iter().any(|w| list(&w["required"]).into_iter().all(there)) {
                    let ways: Vec<_> = ways.iter().map(|w| list(&w["required"]).join(" and ")).collect();
                    return Some(format!("{at} needs {}", ways.join(" or ")));
                }
            }
            schema["properties"].as_object()?.iter().find_map(|(key, inner)| {
                let path = if path.is_empty() {
                    key.clone()
                } else {
                    format!("{path}.{key}")
                };
                misfit(inner, given.get(key)?, &path, depth + 1)
            })
        }
        _ => None,
    }
}

/// Without what says nothing: nulls (the rows of a table keep theirs), and a word that is not in its
/// list where nothing had to be said.
fn settled(schema: Option<&'static Value>, value: Value) -> Value {
    let schema = schema.map(resolved);
    match value {
        Value::Array(items) => {
            let of = schema.and_then(|s| s.get("items"));
            items.into_iter().map(|i| settled(of, i)).collect()
        }
        Value::Object(given) => given
            .into_iter()
            .filter_map(|(key, v)| {
                let inner = schema.and_then(|s| s["properties"].get(&key));
                let unknown = inner
                    .and_then(|i| i["enum"].as_array())
                    .is_some_and(|known| !known.contains(&v));
                let needed = schema.is_some_and(|s| list(&s["required"]).contains(&key.as_str()));
                (!v.is_null() && (!unknown || needed)).then(|| (key, settled(inner, v)))
            })
            .collect::<Map<_, _>>()
            .into(),
        other => other,
    }
}

/// `value` as `schema` wants it, when it says the same in another way: an API gives a number as text, a
/// text longer than what is shown, a date with its hour. What still does not fit is left for [`misfit`],
/// and out when nothing had to be said.
fn fitted(schema: &'static Value, value: Value, depth: usize) -> Value {
    if depth > 60 {
        return value;
    }
    let schema = resolved(schema);
    let allowed = list(&schema["type"]);
    let takes = |t: &str| allowed.is_empty() || allowed.contains(&t);
    match value {
        Value::String(s) => {
            let number = takes("number") || takes("integer");
            if !takes("string")
                && number
                && let Ok(n) = s.trim().parse::<f64>()
                && let Some(n) = serde_json::Number::from_f64(n)
            {
                return Value::Number(n);
            }
            if schema["pattern"] == r"^\d{4}-\d{2}-\d{2}$"
                && let Some(day) = s.get(..10)
            {
                return day.into();
            }
            match schema["maxLength"].as_u64().and_then(|m| usize::try_from(m).ok()) {
                Some(most) if s.encode_utf16().count() > most => {
                    let mut cut = String::new();
                    let mut room = most.saturating_sub(1);
                    for c in s.chars() {
                        let Some(left) = room.checked_sub(c.len_utf16()) else {
                            break;
                        };
                        room = left;
                        cut.push(c);
                    }
                    cut.push('…');
                    cut.into()
                }
                _ => s.into(),
            }
        }
        Value::Number(_) | Value::Bool(_) if !takes(type_of(&value)) && !takes("integer") => {
            if takes("string") {
                value.to_string().into()
            } else {
                value
            }
        }
        Value::Array(items) => {
            let most = schema["maxItems"].as_u64().and_then(|m| usize::try_from(m).ok());
            let Some(of) = schema.get("items") else {
                return items.into();
            };
            items
                .into_iter()
                .take(most.unwrap_or(usize::MAX))
                .map(|i| fitted(of, i, depth + 1))
                .collect()
        }
        Value::Object(given) => {
            let needed = list(&schema["required"]);
            given
                .into_iter()
                .filter_map(|(key, v)| {
                    let Some(inner) = schema["properties"].get(&key) else {
                        return Some((key, v));
                    };
                    let v = fitted(inner, v, depth + 1);
                    let kept = needed.contains(&key.as_str()) || misfit(inner, &v, "", depth + 1).is_none();
                    kept.then_some((key, v))
                })
                .collect::<Map<_, _>>()
                .into()
        }
        other => other,
    }
}

/// The data of a view made from what an API answered, or what does not fit.
pub(crate) fn fits(name: &str, data: Value) -> Result<Value, String> {
    let schema = CONTRACT
        .views
        .get(name)
        .map(|v| &v["schema"])
        .ok_or_else(|| format!("there is no view “{name}”"))?;
    let data = settled(Some(schema), fitted(schema, data, 0));
    misfit(schema, &data, "", 0).map_or(Ok(data), Err)
}

/// What a view holds, or what is wrong with it, in words for the assistant that wrote it. A view with a
/// source is as it was written: what it shows is known once its API answered (`crate::live`).
pub fn read(name: &str, body: &str) -> Result<Value, String> {
    let view = CONTRACT.views.get(name).ok_or_else(|| {
        let known: Vec<_> = names().map(|(n, _)| n).collect();
        format!("there is no view “{name}”; there are: {}", known.join(", "))
    })?;
    let written: Value = serde_json::from_str(body).map_err(|e| format!("it is not valid JSON ({e})"))?;
    if live::source(&written).is_some() {
        let wrong = live::wrong_source(name, &written).or_else(|| live::wrong_calls(name, &written));
        return wrong.map_or(Ok(written), Err);
    }
    let data = settled(view.get("schema"), written);
    match misfit(&view["schema"], &data, "", 0).or_else(|| live::wrong_calls(name, &data)) {
        Some(wrong) => Err(wrong),
        None => Ok(data),
    }
}

/// The way an answer proposes to go on (ADR-0230), if it does: `think`, `compare`, `research`, `automate`, `check` or `goal`.
pub fn advised(answer: &str) -> Option<&'static str> {
    let (_, view) = answer.rsplit_once("```view:advice\n")?;
    let (body, _) = view.split_once("\n```")?;
    let data = read("advice", body).ok()?;
    ["think", "compare", "research", "automate", "check", "goal"]
        .into_iter()
        .find(|way| data["way"] == *way)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn patterns(value: &Value, out: &mut Vec<String>) {
        match value {
            Value::Object(o) => o.iter().for_each(|(k, v)| match v.as_str() {
                Some(p) if k == "pattern" => out.push(p.to_owned()),
                _ => patterns(v, out),
            }),
            Value::Array(a) => a.iter().for_each(|v| patterns(v, out)),
            _ => {}
        }
    }

    #[test]
    fn every_example_fits_its_own_view() {
        assert_eq!(names().count(), 30);
        for (name, about) in names() {
            assert!(!about.is_empty(), "{name}");
            let example = CONTRACT.views[name]["example"].to_string();
            assert!(read(name, &example).is_ok(), "{name}: {:?}", read(name, &example));
            assert!(help(name).unwrap().contains("Example:"), "{name}");
        }
        assert_eq!(help("teleport"), None);
        let index = index();
        assert_eq!(index.lines().count(), 30);
        assert!(
            index.contains("facts {items: [{label, value}], title?}: "),
            "{index}"
        );
        assert!(
            index.contains("tree {items: [{label, items?: […], note?}], title?}: "),
            "{index}"
        );
        // Sent with every request, from the cache of the provider: it stays short.
        assert!(index.len() < 5200, "{}", index.len());
    }

    #[test]
    fn every_pattern_of_the_contract_is_one_we_read() {
        let whole: Value =
            serde_json::from_str(include_str!("../../../contracts/answer-views.json")).unwrap();
        let mut found = Vec::new();
        patterns(&whole, &mut found);
        found.sort();
        found.dedup();
        for (pattern, good, bad) in [
            (r"^\d{4}-\d{2}-\d{2}$", "2027-05-12", "12/05/2027"),
            (r"^\d{4}-\d{2}$", "2027-05", "2027-5"),
            ("^[A-Z]{2}$", "PT", "pt"),
            ("^[A-Za-z_][A-Za-z0-9_]{0,39}$", "per_night", "per night"),
            ("^https?://", "https://a.example", "javascript:1"),
            ("^#[0-9a-fA-F]{6}$", "#5b4bbd", "#5b4"),
            (
                "^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$",
                "0190b5a0-0000-7000-8000-000000000001",
                "0190b5a0",
            ),
        ] {
            assert!(
                written_as(pattern, good) && !written_as(pattern, bad),
                "{pattern}"
            );
            found.retain(|p| p != pattern);
        }
        assert!(found.is_empty(), "{found:?}");
    }

    #[test]
    fn says_what_does_not_fit() {
        let wrong = |name: &str, body: &str| read(name, body).unwrap_err();
        assert!(wrong("teleport", "{}").contains("no view"));
        assert!(wrong("table", "{").contains("not valid JSON"));
        assert_eq!(wrong("table", "{}"), "the view has no columns");
        assert_eq!(wrong("scene", r#"{"fps": 30}"#), "the view needs bodies or file");
        assert_eq!(
            wrong("map", r#"{"points": [{"lat": 120, "lng": 0, "label": "x"}]}"#),
            "points[0].lat is over 90"
        );
        assert!(
            wrong("chart", r#"{"type": "spiral", "series": [{"values": [1]}]}"#)
                .contains("type must be one of")
        );
        let data = read(
            "diagram",
            r#"{"title": null, "nodes": [{"id": "a", "label": "A", "kind": "cloud"}], "links": []}"#,
        )
        .unwrap();
        assert_eq!(data["nodes"][0].get("kind"), None);
        assert_eq!(data.get("title"), None);
    }
}
