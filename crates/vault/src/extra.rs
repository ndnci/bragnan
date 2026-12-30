//! Fields people add to an item under names of their own (ADR-0273): the client secret beside a client ID,
//! the customer number a bank asks for beside a password.
//!
//! They live encrypted with the other fields, under [`KEY`], as a list of `{id, label, value}`. Their names, like
//! the name of the item, are also in clear in its metadata: a list, a header of an API or the assistant can
//! say which one it means without opening the item. An `id` never changes when a field is renamed.

use bragnan_core::error::Error;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

/// Where the list is, in the fields of an item and in its metadata.
pub const KEY: &str = "extra";
/// Most fields one item can have besides its own.
pub const MAX: usize = 20;
/// Most bytes an import keeps in them, so that an item with a long note still fits.
const MAX_IMPORTED: usize = 32 * 1024;
/// Longest name of a field, in characters.
pub const MAX_LABEL: usize = 60;

/// A field as it shows in clear: which one it is, never its value.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Named {
    pub id: String,
    pub label: String,
}

/// A field as the person leaves it. Those of the item that are not in their list are removed.
#[derive(Debug, Clone, Default)]
pub struct Change {
    /// A field the item already has.
    pub id: Option<String>,
    pub label: String,
    /// Its new value; without one, the field keeps what it holds.
    pub value: Option<String>,
}

fn text<'a>(field: &'a Value, key: &str) -> &'a str {
    field.get(key).and_then(Value::as_str).unwrap_or_default()
}

fn entry(id: &str, label: &str, value: &str) -> Value {
    json!({ "id": id, "label": label, "value": value })
}

/// The same name gives the same id: an item read again from a password manager keeps its own.
fn id_of(label: &str, taken: &[String]) -> String {
    let digest = Sha256::digest(label.to_lowercase().as_bytes());
    let base: String = digest.iter().take(6).map(|b| format!("{b:02x}")).collect();
    let mut id = base.clone();
    let mut n = 2;
    while taken.contains(&id) {
        id = format!("{base}-{n}");
        n += 1;
    }
    id
}

fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 40 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

/// Checks the list of an item and returns it with the id of each, without those that hold nothing.
pub fn check(list: &Value, longest: usize) -> Result<Vec<Value>, Error> {
    let Value::Array(list) = list else {
        return Err(Error::field(KEY, "invalid"));
    };
    if list.len() > MAX {
        return Err(Error::field(KEY, "too_many"));
    }
    let mut ids: Vec<String> = list.iter().map(|f| text(f, "id").to_owned()).collect();
    let mut labels: Vec<String> = Vec::new();
    let mut out = Vec::new();
    for (i, field) in list.iter().enumerate() {
        let wrong = |part: &str, code: &str| Err(Error::field(&format!("{KEY}.{i}.{part}"), code));
        let (label, value) = (text(field, "label").trim(), text(field, "value"));
        if value.trim().is_empty() {
            continue;
        }
        if label.is_empty() {
            return wrong("label", "required");
        }
        if label.chars().count() > MAX_LABEL {
            return wrong("label", "too_long");
        }
        if label.chars().any(char::is_control) {
            return wrong("label", "invalid");
        }
        // The name is kept in clear: a key pasted in its place is not.
        let shown = json!({ "label": label });
        if bragnan_core::redact::redact_json(&shown) != shown {
            return wrong("label", "contains_secret");
        }
        if value.len() > longest {
            return wrong("value", "too_long");
        }
        let lower = label.to_lowercase();
        if labels.contains(&lower) {
            return wrong("label", "duplicate");
        }
        labels.push(lower);
        let id = match text(field, "id") {
            "" => id_of(label, &ids),
            id if valid_id(id) && ids.iter().filter(|x| *x == id).count() == 1 => id.to_owned(),
            _ => return wrong("label", "invalid"),
        };
        ids.push(id.clone());
        out.push(entry(&id, label, value));
    }
    Ok(out)
}

/// The list of an item after the changes of the person, in their order.
pub fn changed(fields: &Map<String, Value>, changes: &[Change]) -> Result<Value, Error> {
    let kept = |id: &str| of(fields).find(|f| text(f, "id") == id).map(|f| text(f, "value"));
    let mut out = Vec::with_capacity(changes.len());
    for (i, c) in changes.iter().enumerate() {
        let wrong = |part: &str| Error::field(&format!("{KEY}.{i}.{part}"), "required");
        let id = c.id.as_deref().unwrap_or_default();
        let value = c
            .value
            .as_deref()
            .filter(|v| !v.trim().is_empty())
            .or_else(|| kept(id))
            .ok_or_else(|| wrong("value"))?;
        if c.label.trim().is_empty() {
            return Err(wrong("label"));
        }
        out.push(entry(if kept(id).is_some() { id } else { "" }, &c.label, value));
    }
    Ok(Value::Array(out))
}

/// The list made from names and values read elsewhere, and whether something had to be left out. Names said
/// twice are numbered, too long ones are cut: an import never stops because of them.
pub fn imported(read: Vec<(String, String)>, longest: usize) -> (Vec<Value>, bool) {
    let mut left_out = false;
    let mut out: Vec<Value> = Vec::new();
    let mut labels: Vec<String> = Vec::new();
    let mut size = 0;
    for (label, value) in read {
        if value.trim().is_empty() {
            continue;
        }
        let clean: String = label.split_whitespace().collect::<Vec<_>>().join(" ");
        let clean = if clean.is_empty() { "?".to_owned() } else { clean };
        let base: String = clean.chars().take(MAX_LABEL).collect();
        let mut label = base.clone();
        let mut n = 2;
        while labels.contains(&label.to_lowercase()) {
            let short: String = base.chars().take(MAX_LABEL - 4).collect();
            label = format!("{} {n}", short.trim_end());
            n += 1;
        }
        let alone = json!([entry("", &label, &value)]);
        match check(&alone, longest) {
            Ok(mut one) if out.len() < MAX && size + value.len() <= MAX_IMPORTED => {
                size += value.len();
                labels.push(label.to_lowercase());
                out.append(&mut one);
            }
            _ => left_out = true,
        }
    }
    (out, left_out)
}

/// The fields of a decrypted item that the person named.
pub fn of(fields: &Map<String, Value>) -> impl Iterator<Item = &Value> {
    fields.get(KEY).and_then(Value::as_array).into_iter().flatten()
}

/// What the field called `which` holds: its id, or its name in any case.
pub fn value<'a>(fields: &'a Map<String, Value>, which: &str) -> Option<&'a str> {
    let which = which.trim();
    of(fields)
        .find(|f| text(f, "id") == which)
        .or_else(|| of(fields).find(|f| text(f, "label").to_lowercase() == which.to_lowercase()))
        .map(|f| text(f, "value"))
}

/// Every name and value, for an export.
pub fn pairs(fields: &Map<String, Value>) -> impl Iterator<Item = (&str, &str)> {
    of(fields).map(|f| (text(f, "label"), text(f, "value")))
}

/// What goes in the metadata, in clear: the names, never a value. `None` when there is none.
pub fn names(fields: &Map<String, Value>) -> Option<Value> {
    let named: Vec<Value> = of(fields)
        .map(|f| json!({ "id": text(f, "id"), "label": text(f, "label") }))
        .collect();
    (!named.is_empty()).then_some(Value::Array(named))
}

/// The names kept in the metadata of an item.
pub fn named(metadata: &Value) -> Vec<Named> {
    metadata
        .get(KEY)
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    const LONGEST: usize = 100;

    fn item(list: Value) -> Map<String, Value> {
        let checked = check(&list, LONGEST).unwrap();
        Map::from_iter([(KEY.to_owned(), Value::Array(checked))])
    }

    #[test]
    fn a_field_keeps_its_id_and_its_value_when_it_is_renamed() {
        let before = item(json!([
            { "label": "Client ID", "value": "abc" },
            { "label": "Client secret", "value": "s3cret" },
        ]));
        let ids: Vec<Named> = named(&json!({ KEY: names(&before) }));
        let after = changed(
            &before,
            &[
                Change {
                    id: Some(ids[1].id.clone()),
                    label: "Secret".into(),
                    value: None,
                },
                Change {
                    id: None,
                    label: "Tenant".into(),
                    value: Some("t-1".into()),
                },
            ],
        )
        .unwrap();
        let after = item(after);
        assert_eq!(value(&after, &ids[1].id), Some("s3cret"));
        assert_eq!(value(&after, "secret"), Some("s3cret"));
        assert_eq!(value(&after, "TENANT"), Some("t-1"));
        assert_eq!(value(&after, "Client ID"), None, "left out of the list: removed");
        assert!(!names(&after).unwrap().to_string().contains("s3cret"));
    }

    #[test]
    fn what_is_wrong_is_said_beside_the_field() {
        let long = "x".repeat(MAX_LABEL + 1);
        for (list, field, code) in [
            (
                json!([{ "label": " ", "value": "a" }]),
                "extra.0.label",
                "required",
            ),
            (
                json!([{ "label": long, "value": "a" }]),
                "extra.0.label",
                "too_long",
            ),
            (
                json!([{ "label": "One", "value": "a" }, { "label": "one", "value": "b" }]),
                "extra.1.label",
                "duplicate",
            ),
            (
                json!([{ "label": "One", "value": "a".repeat(LONGEST + 1) }]),
                "extra.0.value",
                "too_long",
            ),
            (json!("no"), "extra", "invalid"),
            (
                json!(vec![json!({ "label": "a", "value": "b" }); MAX + 1]),
                "extra",
                "too_many",
            ),
        ] {
            let e = check(&list, LONGEST).unwrap_err();
            assert_eq!(
                (e.fields[0].field.as_str(), e.fields[0].code.as_str()),
                (field, code)
            );
        }
        let e = changed(
            &Map::new(),
            &[Change {
                label: "New".into(),
                ..Change::default()
            }],
        )
        .unwrap_err();
        assert_eq!(e.fields[0].field, "extra.0.value");
    }

    #[test]
    fn an_import_never_stops_because_of_a_name() {
        let read = |label: &str, value: &str| (label.to_owned(), value.to_owned());
        let (list, left_out) = imported(
            vec![
                read("PIN", "1"),
                read("pin", "2"),
                read("", "3"),
                read("Empty", " "),
                read(&"y".repeat(90), "4"),
                read("Big", &"z".repeat(LONGEST + 1)),
            ],
            LONGEST,
        );
        let labels: Vec<&str> = list.iter().map(|f| text(f, "label")).collect();
        assert_eq!(labels, ["PIN", "pin 2", "?", "y".repeat(MAX_LABEL).as_str()]);
        assert!(left_out, "the value that is too long is said");
        assert_eq!(check(&Value::Array(list.clone()), LONGEST).unwrap(), list);
    }
}
