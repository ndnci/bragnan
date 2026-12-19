// Sample text in other languages, on purpose. cspell:disable
// dans eine está habite Meine médecin nicht Schwester sono sœur wohnt Ärztin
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
        "sv" => "swedish",
        "da" => "danish",
        "nb" => "norwegian",
        "fi" => "finnish",
        "ar" => "arabic",
        "hi" => "hindi",
        "hy" => "armenian",
        "tr" => "turkish",
        "ru" => "russian",
        _ => "simple",
    }
}

/// The language a script belongs to, when most letters of the text are written in it. Languages that
/// share a script are told apart by letters only one of them has.
fn by_script(text: &str) -> Option<&'static str> {
    let (mut letters, mut counts) = (0usize, [0usize; 8]);
    let mut ukrainian = false;
    for c in text
        .chars()
        .filter(|c| c.is_alphabetic())
        .take(2000)
        .flat_map(char::to_lowercase)
    {
        letters += 1;
        ukrainian |= matches!(c, 'і' | 'ї' | 'є' | 'ґ');
        let script = match c {
            '\u{0400}'..='\u{052f}' => 0,
            '\u{0600}'..='\u{06ff}' => 1,
            '\u{0900}'..='\u{097f}' => 2,
            '\u{0530}'..='\u{058f}' => 3,
            '\u{10a0}'..='\u{10ff}' => 4,
            '\u{3040}'..='\u{30ff}' => 5,
            '\u{ac00}'..='\u{d7af}' => 6,
            '\u{4e00}'..='\u{9fff}' => 7,
            _ => continue,
        };
        counts[script] += 1;
    }
    let most = |n: usize| n * 2 > letters;
    // Japanese mixes its own letters with Chinese characters.
    if counts[5] > 0 && most(counts[5] + counts[7]) {
        return Some("ja");
    }
    let script = (0..counts.len()).find(|i| most(counts[*i]))?;
    Some(match script {
        0 if ukrainian => "uk",
        _ => ["ru", "ar", "hi", "hy", "ka", "ja", "ko", "zh"][script],
    })
}

/// Guesses the language of a text from its script, then from frequent function words; `None` when
/// unsure.
/// Used only to pick a stemmer: a wrong guess degrades ranking, not correctness (exact words are
/// always indexed too).
pub fn detect(text: &str) -> Option<&'static str> {
    const LISTS: [(&str, &[&str]); 13] = [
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
        (
            "nl",
            &[
                "het", "een", "van", "niet", "ik", "dat", "zijn", "met", "voor", "op", "mijn", "ze",
            ],
        ),
        (
            "pt",
            &[
                "o", "os", "não", "uma", "um", "em", "para", "com", "meu", "minha", "está", "ela",
            ],
        ),
        (
            "sv",
            &[
                "och", "är", "att", "det", "inte", "jag", "som", "på", "ett", "för", "min", "hon",
            ],
        ),
        (
            "da",
            &[
                "og", "er", "at", "det", "ikke", "jeg", "som", "på", "et", "af", "min", "hun",
            ],
        ),
        (
            "nb",
            &[
                "og", "er", "å", "det", "ikke", "jeg", "som", "på", "et", "av", "min", "hun",
            ],
        ),
        (
            "fi",
            &[
                "ja", "on", "ei", "että", "se", "hän", "minun", "olen", "kanssa", "mutta", "myös", "oli",
            ],
        ),
        (
            "tr",
            &[
                "ve", "bir", "bu", "için", "ile", "çok", "ben", "benim", "değil", "var", "o", "da",
            ],
        ),
        (
            "az",
            &[
                "və", "bir", "bu", "üçün", "ilə", "çox", "mən", "mənim", "deyil", "var", "o", "də",
            ],
        ),
    ];
    if let Some(lang) = by_script(text) {
        return Some(lang);
    }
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
        assert_eq!(ts_config("ru"), "russian");
        assert_eq!(ts_config("ja"), "simple");
    }

    #[test]
    fn detects_common_languages() {
        assert_eq!(detect("My sister lives in Lyon and she is a doctor"), Some("en"));
        assert_eq!(detect("Ma sœur habite à Lyon et elle est médecin"), Some("fr"));
        assert_eq!(detect("Meine Schwester ist Ärztin und wohnt in Lyon"), Some("de"));
        assert_eq!(detect("ok"), None);
    }

    #[test]
    fn detects_the_languages_of_other_scripts_and_neighbours() {
        for (lang, text) in [
            ("ru", "Моя сестра живёт в Лионе"),
            ("uk", "Моя сестра живе в Ліоні"),
            ("ar", "أختي تعيش في ليون وهي طبيبة"),
            ("hi", "मेरी बहन ल्यों में रहती है"),
            ("hy", "Քույրս ապրում է Լիոնում"),
            ("ka", "ჩემი და ლიონში ცხოვრობს"),
            ("ja", "妹はリヨンに住んでいます"),
            ("ko", "제 여동생은 리옹에 살아요"),
            ("zh", "我妹妹住在里昂"),
            ("nl", "Mijn zus woont in Lyon en ze is niet bij een arts"),
            ("pt", "Minha irmã mora em Lyon com uma amiga"),
            ("sv", "Min syster bor i Lyon och hon är läkare"),
            ("da", "Jeg har et hus af træ og det er rødt"),
            ("nb", "Jeg liker å bo i et hus av tre"),
            ("fi", "Siskoni asuu Lyonissa ja hän on lääkäri"),
            ("tr", "Benim kız kardeşim doktor ve çok iyi bir insan"),
            ("az", "Mənim bacım həkimdir və çox yaxşı bir insandır"),
        ] {
            assert_eq!(detect(text), Some(lang), "{text}");
        }
        // A name in another script does not change the language of the sentence around it.
        assert_eq!(detect("My sister lives in Москва and she is a doctor"), Some("en"));
    }
}
