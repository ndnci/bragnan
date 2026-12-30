//! What the steps of a request say (ADR-0254): every sentence of the code is in the catalogs, no text of theirs is left
//! without its sentence, and each language has all of them, with the same holes.
#![allow(clippy::unwrap_used)]

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

type Catalog = BTreeMap<String, String>;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn catalog(locale: &str) -> Catalog {
    let path = root().join("messages").join(format!("{locale}.json"));
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

/// The sources without their tests.
fn sources(dir: &Path, out: &mut Vec<(String, String)>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            sources(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") && !path.ends_with("said.rs") {
            let text = std::fs::read_to_string(&path).unwrap();
            let code = text.split("#[cfg(test)]\nmod tests").next().unwrap().to_owned();
            out.push((path.display().to_string(), code));
        }
    }
}

/// The string literal that begins at this place, with its escapes read.
fn literal(code: &str) -> Option<String> {
    let mut out = String::new();
    let mut chars = code.trim_start().strip_prefix('"')?.chars();
    loop {
        match chars.next()? {
            '"' => return Some(out),
            '\\' => match chars.next()? {
                // The next line goes on with the same sentence.
                '\n' => {
                    let rest = chars.as_str().trim_start();
                    chars = rest.chars();
                }
                'n' => out.push('\n'),
                other => out.push(other),
            },
            c => out.push(c),
        }
    }
}

fn holes(text: &str) -> BTreeSet<&str> {
    text.split('{')
        .skip(1)
        .filter_map(|after| after.split_once('}').map(|(name, _)| name))
        .collect()
}

/// Names and signs alone are the same everywhere.
fn has_words(text: &str) -> bool {
    let mut left = text.to_owned();
    for hole in holes(text) {
        left = left.replace(&format!("{{{hole}}}"), "");
    }
    left.chars().filter(|c| c.is_alphabetic()).count() > 1
}

#[test]
fn every_sentence_of_a_step_is_in_the_catalogs() {
    let known: BTreeSet<String> = catalog("en").into_values().collect();
    let mut files = Vec::new();
    sources(&root().join("src"), &mut files);
    let mut seen = 0;
    let mut missing = Vec::new();
    for (path, code) in &files {
        for start in ["said!(", "Said::from(", "said::line(", "summary: \""] {
            for (at, _) in code.match_indices(start) {
                let from = if start.ends_with('"') {
                    at + start.len() - 1
                } else {
                    at + start.len()
                };
                let Some(text) = literal(&code[from..]) else {
                    continue;
                };
                seen += 1;
                if has_words(&text) && !known.contains(&text) {
                    missing.push(format!("{path}: {text}"));
                }
            }
        }
    }
    assert!(seen > 250, "only {seen} sentences were found");
    assert!(
        missing.is_empty(),
        "add them to crates/agent/messages/en.json:\n{}",
        missing.join("\n")
    );
}

#[test]
fn no_text_is_left_without_its_sentence() {
    let mut files = Vec::new();
    sources(&root().join("src"), &mut files);
    let code: String = files
        .into_iter()
        .map(|(_, code)| code.replace("\\\"", "\"").replace("\\\n", ""))
        .collect();
    // A sentence may be cut over several lines in the code.
    let flat = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
    let code = flat(&code);
    let left: Vec<String> = catalog("en")
        .into_values()
        .filter(|text| !code.contains(&flat(text)))
        .collect();
    assert!(left.is_empty(), "nothing says them any more: {left:#?}");
}

#[test]
fn each_language_says_all_of_them_with_the_same_holes() {
    let english = catalog("en");
    let sentences: BTreeSet<&String> = english.values().collect();
    assert_eq!(sentences.len(), english.len(), "a sentence is there twice");
    for (locale, ..) in bragnan_core::locale::LOCALES {
        let theirs = catalog(locale);
        assert_eq!(
            theirs.keys().collect::<Vec<_>>().len(),
            english.len(),
            "{locale} lacks some, run `make translate`"
        );
        for (key, text) in &english {
            let said = theirs.get(key).unwrap_or_else(|| panic!("{locale}: {key}"));
            assert!(!said.trim().is_empty(), "{locale}: {key}");
            assert_eq!(holes(said), holes(text), "{locale}: {key}");
        }
    }
}
