//! Takes the words of the instance's settings from the catalogs of the web app, so that a setting has the
//! same name on its screen, in what the assistant asks and in the terminal. English also keeps
//! what each setting is for.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;

use serde_json::{Map, Value};

fn main() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let messages = root.join("packages/i18n/messages");
    let limits = root.join("contracts/limits.json");
    println!("cargo::rerun-if-changed={}", messages.display());
    println!("cargo::rerun-if-changed={}", limits.display());
    println!("cargo::rerun-if-changed=build.rs");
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
                .filter(|(k, _)| {
                    let long =
                        matches!(k.as_str(), "about" | "steps" | "open" | "example") || k.ends_with("Hint");
                    !long || (locale == "en" && *k == "about")
                })
                .filter_map(|(k, v)| Some((k.clone(), Value::String(with_limits(v.as_str()?, &limits)))))
                .collect();
            units.insert(unit.clone(), Value::Object(kept));
        }
        all.insert(locale.to_owned(), Value::Object(units));
    }
    let out = Path::new(&std::env::var("OUT_DIR").unwrap()).join("texts.json");
    std::fs::write(out, serde_json::to_vec(&all).unwrap()).unwrap();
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
