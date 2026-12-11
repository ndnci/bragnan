// Sample text in other languages, on purpose. cspell:ignore dans eine está habite Meine médecin nicht Schwester sono sœur wohnt Ärztin
//! Languages: the PostgreSQL text search configuration used for a text.

/// The configuration for a BCP 47 locale (`fr`, `fr-CA`...). Must match `memory_ts_config` in SQL.
pub fn ts_config(locale: &str) -> &'static str {
    match locale
        .split(['-', '_'])
        .next()
        .unwrap_or("")
        .to_ascii_lowercase()
        .as_str()
    {
        "en" => "english",
        "fr" => "french",
        "it" => "italian",
        "es" => "spanish",
        "de" => "german",
        "pt" => "portuguese",
        "nl" => "dutch",
        _ => "simple",
    }
}

/// Guesses the language of a text from frequent function words; `None` when unsure.
/// Used only to pick a stemmer: a wrong guess degrades ranking, not correctness (exact words are
/// always indexed too).
pub fn detect(text: &str) -> Option<&'static str> {
    const LISTS: [(&str, &[&str]); 5] = [
        (
            "en",
            &[
                "the", "and", "is", "of", "to", "in", "that", "it", "with", "for", "you", "my",
            ],
        ),
        (
            "fr",
            &[
                "le", "la", "les", "et", "est", "des", "une", "que", "pour", "dans", "pas", "je", "mon", "ma",
            ],
        ),
        (
            "it",
            &[
                "il", "di", "che", "è", "per", "una", "non", "sono", "della", "gli", "mio", "mia",
            ],
        ),
        (
            "es",
            &[
                "el", "los", "las", "es", "que", "por", "una", "con", "para", "del", "mi", "está", "y",
            ],
        ),
        (
            "de",
            &[
                "der", "die", "das", "und", "ist", "nicht", "ein", "eine", "mit", "ich", "zu", "mein",
            ],
        ),
    ];
    let words: Vec<String> = text
        .split(|c: char| !c.is_alphanumeric() && c != 'è' && c != 'á')
        .filter(|w| !w.is_empty())
        .take(400)
        .map(str::to_lowercase)
        .collect();
    if words.len() < 3 {
        return None;
    }
    let mut best: Option<(&str, usize)> = None;
    let mut second = 0;
    for (lang, list) in LISTS {
        let n = words.iter().filter(|w| list.contains(&w.as_str())).count();
        match best {
            Some((_, b)) if n <= b => second = second.max(n),
            _ => {
                if let Some((_, b)) = best {
                    second = second.max(b);
                }
                best = Some((lang, n));
            }
        }
    }
    let (lang, n) = best?;
    // At least two hits and a clear lead.
    (n >= 2 && n > second).then_some(lang)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;

    #[test]
    fn configs_follow_the_locale() {
        assert_eq!(ts_config("fr-CA"), "french");
        assert_eq!(ts_config("DE"), "german");
        assert_eq!(ts_config("ja"), "simple");
    }

    #[test]
    fn detects_common_languages() {
        assert_eq!(detect("My sister lives in Lyon and she is a doctor"), Some("en"));
        assert_eq!(detect("Ma sœur habite à Lyon et elle est médecin"), Some("fr"));
        assert_eq!(detect("Meine Schwester ist Ärztin und wohnt in Lyon"), Some("de"));
        assert_eq!(detect("ok"), None);
    }
}
