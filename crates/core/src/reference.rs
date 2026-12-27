//! Lists whose every value is known, such as licenses, currencies and countries: people pick from
//! them, and the server refuses anything else. The app reads the same files
//! (`packages/reference`, `apps/web/src/lib/reference.ts`).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::LazyLock;

use serde::Deserialize;

/// A license of the SPDX list.
#[derive(Debug, Clone, Deserialize)]
pub struct License {
    /// Its SPDX identifier, such as `Apache-2.0`.
    pub id: String,
    /// Its official name.
    pub name: String,
    /// What it allows: `permissive`, `public_domain`, `weak_copyleft`, `copyleft`,
    /// `non_commercial` or `restricted`.
    pub kind: String,
    /// SPDX names it otherwise now (`GPL-3.0` became `GPL-3.0-only`): still read, no longer offered.
    #[serde(default)]
    pub old: bool,
}

#[derive(Deserialize)]
struct LicenseFile {
    licenses: Vec<License>,
    exceptions: Vec<String>,
}

struct Licenses {
    by_id: BTreeMap<String, License>,
    exceptions: BTreeMap<String, String>,
}

#[allow(clippy::expect_used)] // Compiled in and read by the tests below.
static LICENSES: LazyLock<Licenses> = LazyLock::new(|| {
    let f: LicenseFile = serde_json::from_str(include_str!("../../../packages/reference/licenses.json"))
        .expect("packages/reference/licenses.json");
    Licenses {
        by_id: f
            .licenses
            .into_iter()
            .map(|l| (l.id.to_ascii_lowercase(), l))
            .collect(),
        exceptions: f
            .exceptions
            .into_iter()
            .map(|e| (e.to_ascii_lowercase(), e))
            .collect(),
    }
});

#[allow(clippy::expect_used)]
static CURRENCIES: LazyLock<BTreeSet<String>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../packages/reference/currencies.json"))
        .expect("packages/reference/currencies.json")
});

#[allow(clippy::expect_used)]
static COUNTRIES: LazyLock<BTreeSet<String>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../packages/reference/countries.json"))
        .expect("packages/reference/countries.json")
});

#[allow(clippy::expect_used)]
static LANGUAGES: LazyLock<BTreeMap<String, Language>> = LazyLock::new(|| {
    let all: Vec<Language> = serde_json::from_str(include_str!("../../../packages/reference/languages.json"))
        .expect("packages/reference/languages.json");
    all.into_iter().map(|l| (l.code.clone(), l)).collect()
});

/// The license with this SPDX identifier, whatever its capitals.
pub fn license(id: &str) -> Option<&'static License> {
    LICENSES.by_id.get(&id.trim().to_ascii_lowercase())
}

/// An SPDX expression written the way SPDX writes it (`mit or apache-2.0` → `MIT OR Apache-2.0`),
/// or `None` when it names a license or an exception that does not exist.
pub fn license_expression(text: &str) -> Option<String> {
    if text.len() > 200 {
        return None;
    }
    let spaced = text.replace('(', " ( ").replace(')', " ) ");
    let words: Vec<&str> = spaced.split_whitespace().collect();
    let mut rest = words.as_slice();
    let out = either(&mut rest, 0)?;
    rest.is_empty().then_some(out)
}

fn keyword(rest: &mut &[&str], word: &str) -> bool {
    match rest.split_first() {
        Some((w, tail)) if w.eq_ignore_ascii_case(word) => {
            *rest = tail;
            true
        }
        _ => false,
    }
}

/// `a OR b`, where `AND` binds its sides first.
fn either(rest: &mut &[&str], depth: usize) -> Option<String> {
    let mut out = both(rest, depth)?;
    while keyword(rest, "OR") {
        out = format!("{out} OR {}", both(rest, depth)?);
    }
    Some(out)
}

fn both(rest: &mut &[&str], depth: usize) -> Option<String> {
    let mut out = one(rest, depth)?;
    while keyword(rest, "AND") {
        out = format!("{out} AND {}", one(rest, depth)?);
    }
    Some(out)
}

fn one(rest: &mut &[&str], depth: usize) -> Option<String> {
    if depth > 8 {
        return None;
    }
    if keyword(rest, "(") {
        let inner = either(rest, depth + 1)?;
        return keyword(rest, ")").then(|| format!("({inner})"));
    }
    let (word, tail) = rest.split_first()?;
    *rest = tail;
    // `+`: this version or a later one.
    let name = match license(word) {
        Some(l) => l.id.clone(),
        None => format!("{}+", license(word.strip_suffix('+')?)?.id),
    };
    if !keyword(rest, "WITH") {
        return Some(name);
    }
    let (word, tail) = rest.split_first()?;
    *rest = tail;
    let exception = LICENSES.exceptions.get(&word.to_ascii_lowercase())?;
    Some(format!("{name} WITH {exception}"))
}

/// A language, as people know it.
#[derive(Debug, PartialEq, Eq, Deserialize)]
pub struct Language {
    /// ISO 639-1, such as `fr`.
    pub code: String,
    /// Its English name.
    pub name: String,
}

impl Language {
    /// The name a model is given: that of Bragnan's own languages says which writing or which country.
    pub fn spoken(&self) -> &str {
        crate::locale::LOCALES
            .iter()
            .find(|(code, _)| *code == self.code)
            .map_or(self.name.as_str(), |(_, name)| name)
    }
}

/// The language of an ISO 639-1 code.
pub fn language(code: &str) -> Option<&'static Language> {
    LANGUAGES.get(code)
}

/// Every language, by code.
pub fn languages() -> impl Iterator<Item = &'static Language> {
    LANGUAGES.values()
}

/// The ISO 4217 code of a currency in use, in capitals.
pub fn currency(code: &str) -> Option<String> {
    let c = code.trim().to_ascii_uppercase();
    CURRENCIES.contains(&c).then_some(c)
}

/// The ISO 3166-1 code of a country or territory, in capitals. `UK`, which many write for the
/// United Kingdom, is read as `GB`.
pub fn country(code: &str) -> Option<String> {
    let mut c = code.trim().to_ascii_uppercase();
    if c == "UK" {
        c = "GB".into();
    }
    COUNTRIES.contains(&c).then_some(c)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;

    #[test]
    fn every_license_says_what_it_allows() {
        assert!(LICENSES.by_id.len() > 700, "{}", LICENSES.by_id.len());
        assert!(LICENSES.exceptions.len() > 80);
        let kinds = [
            "permissive",
            "public_domain",
            "weak_copyleft",
            "copyleft",
            "non_commercial",
            "restricted",
        ];
        for l in LICENSES.by_id.values() {
            assert!(kinds.contains(&l.kind.as_str()), "{}: {}", l.id, l.kind);
            assert!(!l.name.is_empty(), "{}", l.id);
        }
        for (id, kind) in [
            ("MIT", "permissive"),
            ("CC0-1.0", "public_domain"),
            ("MPL-2.0", "weak_copyleft"),
            ("CC-BY-SA-4.0", "copyleft"),
            ("CC-BY-NC-4.0", "non_commercial"),
            ("BUSL-1.1", "restricted"),
        ] {
            assert_eq!(license(id).unwrap().kind, kind, "{id}");
        }
        assert!(license("GPL-3.0").unwrap().old && !license("GPL-3.0-only").unwrap().old);
    }

    #[test]
    fn only_licenses_that_exist_are_accepted() {
        for (text, read) in [
            ("MIT", "MIT"),
            (" apache-2.0 ", "Apache-2.0"),
            ("mit or apache-2.0", "MIT OR Apache-2.0"),
            (
                "(MIT OR Apache-2.0) AND CC-BY-4.0",
                "(MIT OR Apache-2.0) AND CC-BY-4.0",
            ),
            ("EPL-1.0+", "EPL-1.0+"),
            ("GPL-2.0+", "GPL-2.0+"),
            (
                "gpl-2.0-only with classpath-exception-2.0",
                "GPL-2.0-only WITH Classpath-exception-2.0",
            ),
        ] {
            assert_eq!(license_expression(text).as_deref(), Some(read), "{text}");
        }
        for text in [
            "",
            "whatever",
            "MIT License",
            "MIT OR",
            "OR MIT",
            "(MIT",
            "MIT)",
            "MIT Apache-2.0",
            "MIT WITH whatever",
            "LicenseRef-mine",
            "+",
        ] {
            assert_eq!(license_expression(text), None, "{text}");
        }
        assert_eq!(license_expression(&"(".repeat(150)), None);
    }

    #[test]
    fn only_currencies_and_countries_that_exist_are_accepted() {
        assert_eq!(currency(" eur ").as_deref(), Some("EUR"));
        for c in ["ABC", "XXX", "XAU", "EURO", "", "€"] {
            assert_eq!(currency(c), None, "{c}");
        }
        assert_eq!(country("fr").as_deref(), Some("FR"));
        assert_eq!(country("UK").as_deref(), Some("GB"));
        for c in ["XX", "France", ""] {
            assert_eq!(country(c), None, "{c}");
        }
        assert_eq!((CURRENCIES.len(), COUNTRIES.len()), (155, 249));
    }
}
