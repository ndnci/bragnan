//! How much of a request a tool's words cover, without a model: in English, with the name and the
//! description the model reads, and in the person's language, with the name and the sentence they read
//! in Permissions (`tools.names` and `tools.about` of the catalogs). The better of the two counts, since
//! many people write to an assistant in both.
//!
//! No list of small words per language: a word that a quarter of the tools have says nothing about
//! which one is meant, whatever the language, and a rare one says the most.

use std::collections::{BTreeSet, HashMap};
use std::sync::LazyLock;

use crate::tools::ToolDef;

/// `{"fr": {"send_email": "Envoyer un e-mail. …"}}`, from the catalogs (`build.rs`).
static CATALOGS: LazyLock<HashMap<String, HashMap<String, String>>> = LazyLock::new(|| {
    serde_json::from_str(include_str!(concat!(env!("OUT_DIR"), "/tool_words.json"))).unwrap_or_default()
});

const STOP_WORDS: [&str; 24] = [
    "the", "and", "for", "with", "this", "that", "you", "your", "from", "are", "can", "use", "uses", "when",
    "what", "who", "how", "not", "all", "any", "its", "into", "one", "about",
];

/// Written without spaces between words, or, in Korean, with endings glued to words of two syllables:
/// pairs of characters stand for words.
fn in_pairs(c: char) -> bool {
    matches!(c,
        '\u{3040}'..='\u{30FF}' | '\u{31F0}'..='\u{31FF}' | '\u{3400}'..='\u{4DBF}'
        | '\u{4E00}'..='\u{9FFF}' | '\u{AC00}'..='\u{D7AF}' | '\u{F900}'..='\u{FAFF}')
}

/// Signs that belong to the letter before them (the virama of Hindi, a combining accent): no word ends there.
fn joins(c: char) -> bool {
    matches!(c, '\u{0300}'..='\u{036F}' | '\u{064B}'..='\u{065F}' | '\u{0900}'..='\u{0903}'
        | '\u{093C}'..='\u{094D}' | '\u{200C}' | '\u{200D}')
}

/// The letter without its accent: many people type without them.
fn plain(c: char) -> char {
    match c {
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' => 'a',
        'ç' => 'c',
        'è' | 'é' | 'ê' | 'ë' | 'ə' => 'e',
        'ì' | 'í' | 'î' | 'ï' | 'ı' => 'i',
        'ñ' => 'n',
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' => 'o',
        'ù' | 'ú' | 'û' | 'ü' => 'u',
        'ý' | 'ÿ' => 'y',
        'ğ' => 'g',
        'ş' => 's',
        'أ' | 'إ' | 'آ' => 'ا',
        'ё' => 'е',
        c => c,
    }
}

/// The article and the small words Arabic writes in one with the next.
fn without_article(word: &str) -> &str {
    ["وال", "بال", "كال", "فال", "ال", "لل"]
        .iter()
        .find_map(|p| word.strip_prefix(p).filter(|rest| rest.chars().count() >= 3))
        .unwrap_or(word)
}

fn words(text: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let mut word = String::new();
    let mut pairs: Vec<char> = Vec::new();
    // One more character than there is, for the last word.
    for c in text.to_lowercase().chars().map(plain).chain([' ']) {
        if !in_pairs(c) {
            out.extend(pairs.windows(2).map(|p| p.iter().collect::<String>()));
            pairs.clear();
        }
        if c.is_alphanumeric() && !in_pairs(c) || joins(c) && !word.is_empty() {
            word.push(c);
            continue;
        }
        let kept = without_article(&word);
        if kept.chars().count() >= 3 && !STOP_WORDS.contains(&kept) {
            out.insert(kept.to_owned());
        }
        word.clear();
        if in_pairs(c) {
            pairs.push(c);
        }
    }
    out
}

/// Same word, allowing for inflection: equal first five characters (or the whole shorter word).
fn same_stem(a: &str, b: &str) -> bool {
    if a.chars().next().is_some_and(in_pairs) {
        return a == b;
    }
    let n = a.chars().count().min(b.chars().count()).min(5);
    n >= 3 && a.chars().take(n).eq(b.chars().take(n))
}

/// Share of the query's words that the tool's name or description mentions, in `[0, 1]`.
fn in_english(query: &BTreeSet<String>, def: &ToolDef) -> f32 {
    if query.is_empty() {
        return 0.0;
    }
    let tool = words(&format!("{} {}", def.name.replace('_', " "), def.description));
    let hits = query
        .iter()
        .filter(|q| tool.iter().any(|t| same_stem(q, t)))
        .count();
    hits as f32 / query.len() as f32
}

/// The same with what people read of each tool in `locale`, each word weighing what it tells apart.
/// Zero for what is not in the catalogs (the tools of apps).
fn in_language(query: &BTreeSet<String>, defs: &[&ToolDef], locale: &str) -> Vec<f32> {
    let Some(catalog) = CATALOGS.get(locale) else {
        return vec![0.0; defs.len()];
    };
    let tools: Vec<BTreeSet<String>> = defs
        .iter()
        .map(|d| catalog.get(d.name).map(|t| words(t)).unwrap_or_default())
        .collect();
    let mut scores = vec![0.0; defs.len()];
    let mut most = 0.0;
    for q in query {
        let having: Vec<usize> = (0..tools.len())
            .filter(|i| tools[*i].iter().any(|t| same_stem(q, t)))
            .collect();
        if having.len() * 4 > tools.len() {
            continue;
        }
        let weight = (tools.len() as f32 / having.len().max(1) as f32).ln();
        most += weight;
        for i in having {
            scores[i] += weight;
        }
    }
    if most > 0.0 {
        for s in &mut scores {
            *s /= most;
        }
    }
    scores
}

/// How well each tool matches the words of `query`, in `[0, 1]`.
pub fn scores(defs: &[&ToolDef], query: &str, locale: &str) -> Vec<f32> {
    let query = words(query);
    let english = defs.iter().map(|d| in_english(&query, d));
    if locale == "en" {
        return english.collect();
    }
    english
        .zip(in_language(&query, defs, locale))
        .map(|(a, b)| a.max(b))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn split(text: &str) -> Vec<String> {
        words(text).into_iter().collect()
    }

    #[test]
    fn stems_tolerate_inflection() {
        assert!(same_stem("emails", "email"));
        assert!(same_stem("calendar", "calendars"));
        assert!(!same_stem("send", "sell"));
        assert!(!same_stem("送信", "送り"));
    }

    #[test]
    fn words_are_found_in_every_script() {
        assert_eq!(split("Réunion à l’hôtel"), ["hotel", "reunion"]);
        assert_eq!(split("メールを送信"), ["を送", "メー", "ルを", "ール", "送信"]);
        assert_eq!(split("메일을 보내"), ["메일", "보내", "일을"]);
        assert_eq!(split("في التقويم"), ["تقويم"]);
        // The virama does not cut a word of Hindi.
        assert_eq!(split("संपर्क"), ["संपर्क"]);
    }

    #[test]
    fn every_language_has_the_words_of_the_tools() {
        let english = CATALOGS["en"].len();
        assert!(english > 100, "{english}");
        for l in bragnan_core::locale::codes() {
            assert_eq!(CATALOGS[l].len(), english, "{l}");
        }
    }
}
