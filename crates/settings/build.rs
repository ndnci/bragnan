//! Takes the words of the instance's settings from the catalogs of the web app, so that a setting has the
//! same name on its screen, in what the assistant asks and in the terminal, with what each
//! setting is for. The parts of the server (`part.<name>`) and the settings of a person that change
//! from the chat (`my.<id>`) are named there too, for what the assistant proposes (ADR-0140).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;

use serde_json::{Map, Value, json};

fn main() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let messages = root.join("packages/i18n/messages");
    let limits = root.join("contracts/limits.json");
    println!("cargo::rerun-if-changed={}", messages.display());
    println!("cargo::rerun-if-changed={}", limits.display());
    let personal = root.join("crates/agent/src/settings_catalog.rs");
    println!("cargo::rerun-if-changed={}", personal.display());
    println!("cargo::rerun-if-changed=build.rs");
    let personal = personal_settings(&std::fs::read_to_string(personal).expect("the settings of a person"));
    let read = |path: &Path| -> Value {
        serde_json::from_slice(&std::fs::read(path).expect("a catalog of packages/i18n")).expect("valid JSON")
    };
    let limits = read(&limits);
    let mut all = Map::new();
    for entry in std::fs::read_dir(&messages).unwrap() {
        let path = entry.unwrap().path();
        let Some(locale) = path
            .file_name()
            .and_then(|n| n.to_str())
            .and_then(|n| n.strip_suffix(".json"))
        else {
            continue;
        };
        let catalog = read(&path);
        let mut units = Map::new();
        for (unit, texts) in catalog["options"]["units"].as_object().into_iter().flatten() {
            let kept: Map<String, Value> = texts
                .as_object()
                .into_iter()
                .flatten()
                .filter(|(k, _)| match k.as_str() {
                    "steps" | "open" => false,
                    // For the model only.
                    "example" => locale == "en",
                    k => !k.ends_with("Hint"),
                })
                .filter_map(|(k, v)| Some((k.clone(), Value::String(with_limits(v.as_str()?, &limits)))))
                .collect();
            units.insert(unit.clone(), Value::Object(kept));
        }
        for (part, texts) in catalog["server"]["parts"].as_object().into_iter().flatten() {
            if let Some(name) = texts["name"].as_str() {
                units.insert(
                    format!("part.{part}"),
                    json!({ "name": name, "about": texts["what"] }),
                );
            }
        }
        for (id, label) in &personal {
            let at = |path: &str| path.split('.').fold(&catalog, |v, key| &v[key]);
            let mut texts = Map::new();
            texts.insert("name".into(), at(label).clone());
            for (value, word) in catalog["settings"]["themes"]
                .as_object()
                .into_iter()
                .flatten()
                .filter(|_| id == "theme")
            {
                texts.insert(format!("value_{value}"), word.clone());
            }
            units.insert(format!("my.{id}"), Value::Object(texts));
        }
        all.insert(locale.to_owned(), Value::Object(units));
    }
    let out = Path::new(&std::env::var("OUT_DIR").unwrap()).join("texts.json");
    std::fs::write(out, serde_json::to_vec(&all).unwrap()).unwrap();
}

/// The id and the label of the settings a person changes from the chat, in the table of the assistant: one line
/// each, `setting("id", "section", "label", …)`.
fn personal_settings(source: &str) -> Vec<(String, String)> {
    source
        .lines()
        .map(str::trim)
        .filter(|l| l.starts_with("setting(\"") && !l.ends_with("SCREEN),"))
        .map(|l| {
            let words: Vec<&str> = l.split('"').collect();
            (words[1].to_owned(), words[5].to_owned())
        })
        .collect()
}

/// `{$name}` stands for a number of `contracts/limits.json`.
fn with_limits(text: &str, limits: &Value) -> String {
    let mut text = text.to_owned();
    while let Some(at) = text.find("{$") {
        let end = at + text[at..].find('}').expect("a closed {$name}");
        let value = &limits[&text[at + 2..end]]["value"];
        assert!(!value.is_null(), "no such limit: {}", &text[at..=end]);
        text.replace_range(at..=end, &value.to_string());
    }
    text
}
