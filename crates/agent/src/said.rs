//! What the steps of a request say they did, in the language of the person (ADR-0254). The code holds the sentence in
//! English, with named holes ([`said!`]); the catalogs of `messages/` hold it in every language, found by that sentence.
//! What is not in them (a word of a service, a title) stays as it is.

use std::collections::HashMap;
use std::fmt;
use std::ops::Deref;
use std::sync::LazyLock;

type Catalog = HashMap<String, String>;

/// One catalog per language of [`bragnan_core::locale::LOCALES`], by key.
static CATALOGS: LazyLock<Vec<(&'static str, Catalog)>> = LazyLock::new(|| {
    macro_rules! catalogs {
        ($($locale:literal)*) => {
            vec![$(($locale, read($locale, include_str!(concat!("../messages/", $locale, ".json"))))),*]
        };
    }
    catalogs!("en" "fr" "es" "it" "de" "nl" "pt" "sv" "da" "nb" "fi" "zh" "ja" "ko" "ar" "hi" "az" "hy" "ka" "tr" "ru" "uk")
});

/// The key of each sentence, by its English.
static KEYS: LazyLock<HashMap<&'static str, &'static str>> = LazyLock::new(|| {
    CATALOGS[0]
        .1
        .iter()
        .map(|(key, text)| (text.as_str(), key.as_str()))
        .collect()
});

/// The catalogs are part of the program and every one is read by a test: none can be invalid here.
#[allow(clippy::expect_used)]
fn read(locale: &str, json: &str) -> Catalog {
    serde_json::from_str(json)
        .map_err(|e| format!("messages/{locale}.json: {e}"))
        .expect("a catalog of what the steps say")
}

/// A sentence of the catalogs in another language; `None` for anything else.
fn translated(english: &str, locale: &str) -> Option<&'static str> {
    let key = KEYS.get(english)?;
    let (_, catalog) = CATALOGS.iter().find(|(l, _)| *l == locale)?;
    catalog.get(*key).map(String::as_str)
}

/// A sentence without holes, in the language of the person; as it is when the catalogs do not have it.
pub fn line<'a>(english: &'a str, locale: &str) -> &'a str {
    translated(english, locale).unwrap_or(english)
}

/// What fills a hole.
#[derive(Debug, Clone, PartialEq)]
pub enum Part {
    /// A name, a number, an address: the same in every language.
    Text(String),
    /// Another sentence.
    Said(Said),
}

/// A sentence, read in English by the code and by the model.
#[derive(Debug, Clone, PartialEq)]
pub struct Said {
    english: String,
    template: Option<&'static str>,
    parts: Vec<(&'static str, Part)>,
}

impl Said {
    pub fn new(template: &'static str, parts: Vec<(&'static str, Part)>) -> Self {
        let english = fill(template, &parts, "en");
        Self {
            english,
            template: Some(template),
            parts,
        }
    }

    pub fn in_language(&self, locale: &str) -> String {
        match self.template.and_then(|t| translated(t, locale)) {
            Some(template) => fill(template, &self.parts, locale),
            None => self.english.clone(),
        }
    }
}

/// One pass over the sentence: what a part brings is never read as a hole.
fn fill(template: &str, parts: &[(&'static str, Part)], locale: &str) -> String {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some((before, after)) = rest.split_once('{') {
        out.push_str(before);
        let Some((name, after)) = after.split_once('}') else {
            out.push('{');
            rest = after;
            continue;
        };
        match parts.iter().find(|(n, _)| *n == name) {
            Some((_, Part::Text(text))) => out.push_str(text),
            Some((_, Part::Said(said))) => out.push_str(&said.in_language(locale)),
            None => {
                out.push('{');
                out.push_str(name);
                out.push('}');
            }
        }
        rest = after;
    }
    out.push_str(rest);
    out
}

impl Deref for Said {
    type Target = str;

    fn deref(&self) -> &str {
        &self.english
    }
}

impl fmt::Display for Said {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.english)
    }
}

impl PartialEq<str> for Said {
    fn eq(&self, other: &str) -> bool {
        self.english == other
    }
}

impl PartialEq<&str> for Said {
    fn eq(&self, other: &&str) -> bool {
        self.english == *other
    }
}

impl From<&'static str> for Said {
    fn from(sentence: &'static str) -> Self {
        // Found by the tests of the tools: `tests/said.rs` does not see a sentence that reaches here through a variable.
        debug_assert!(
            KEYS.contains_key(sentence) || sentence.chars().filter(|c| c.is_alphabetic()).count() < 2,
            "add it to crates/agent/messages/en.json: {sentence}"
        );
        Self::new(sentence, Vec::new())
    }
}

/// Words that are nobody's to translate: they are said as they are.
impl From<String> for Said {
    fn from(english: String) -> Self {
        Self {
            english,
            template: None,
            parts: Vec::new(),
        }
    }
}

impl From<Said> for Part {
    fn from(said: Said) -> Self {
        Self::Said(said)
    }
}

/// `said!("Read “{name}”.", name = file.name)`: the sentence is a text of `messages/en.json`, word for word
/// (`tests/said.rs` looks for each).
macro_rules! said {
    ($template:literal $(, $name:ident = $part:expr)* $(,)?) => {
        $crate::said::Said::new($template, vec![$((stringify!($name), said_part!($part))),*])
    };
}

/// A [`Said`] stays a sentence; anything else that can be displayed is written as it is.
macro_rules! said_part {
    ($part:expr) => {{
        #[allow(unused_imports)]
        use $crate::said::{AsSaid as _, AsShown as _};
        (&$crate::said::Hole(&$part)).part()
    }};
}

/// What [`said!`] puts in a hole. The two traits choose by themselves: the first that applies is the one of [`Said`].
pub struct Hole<'a, T: ?Sized>(pub &'a T);

pub trait AsSaid {
    fn part(&self) -> Part;
}

impl AsSaid for Hole<'_, Said> {
    fn part(&self) -> Part {
        Part::Said(self.0.clone())
    }
}

pub trait AsShown {
    fn part(&self) -> Part;
}

impl<T: fmt::Display + ?Sized> AsShown for &Hole<'_, T> {
    fn part(&self) -> Part {
        Part::Text(self.0.to_string())
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn a_sentence_is_said_in_the_language_of_the_person() {
        let found = said!("Searched the web: {n} result(s).", n = 3);
        assert_eq!(found, "Searched the web: 3 result(s).");
        let french = found.in_language("fr");
        assert!(french.contains('3') && french != *found, "{french}");
        assert_eq!(found.in_language("xx"), *found);
        assert_eq!(
            Said::from("words of a service".to_owned()).in_language("fr"),
            "words of a service"
        );
    }

    #[test]
    fn what_fills_a_hole_is_never_read_as_one_and_a_sentence_in_a_sentence_is_translated_too() {
        let said = said!("Looked at “{name}”.", name = "{n}");
        assert_eq!(said, "Looked at “{n}”.");
        let inner = Said::from("Listed the drives.");
        let outer = said!("Looked at “{name}”.", name = inner.clone());
        assert!(outer.in_language("fr").contains(&inner.in_language("fr")));
        assert_ne!(inner.in_language("fr"), *inner);
    }
}
