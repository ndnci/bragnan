//! The languages of Bragnan: what people can choose for the interface and for the answers. The same
//! list as `packages/i18n/src/index.ts` and the CHECK of `users.locale`; tests compare them.

/// Code (ISO 639-1) and English name, the name models are given.
pub const LOCALES: [(&str, &str); 22] = [
    ("en", "English"),
    ("fr", "French"),
    ("es", "Spanish"),
    ("it", "Italian"),
    ("de", "German"),
    ("nl", "Dutch"),
    ("pt", "European Portuguese"),
    ("sv", "Swedish"),
    ("da", "Danish"),
    ("nb", "Norwegian Bokmål"),
    ("fi", "Finnish"),
    ("zh", "Simplified Chinese"),
    ("ja", "Japanese"),
    ("ko", "Korean"),
    ("ar", "Arabic"),
    ("hi", "Hindi"),
    ("az", "Azerbaijani"),
    ("hy", "Armenian"),
    ("ka", "Georgian"),
    ("tr", "Turkish"),
    ("ru", "Russian"),
    ("uk", "Ukrainian"),
];

/// The codes alone, English first.
pub fn codes() -> impl Iterator<Item = &'static str> {
    LOCALES.iter().map(|(code, _)| *code)
}

/// The code as it is in the list, or English.
pub fn supported(locale: &str) -> &'static str {
    codes().find(|code| *code == locale).unwrap_or("en")
}

/// The English name of a language; English for an unknown code.
pub fn english_name(locale: &str) -> &'static str {
    LOCALES
        .iter()
        .find(|(code, _)| *code == locale)
        .map_or("English", |(_, name)| name)
}

/// The language as a browser says it to sites: with a region where a browser has several of the language.
pub fn of_browser(locale: &str) -> &'static str {
    match supported(locale) {
        "en" => "en-US",
        "pt" => "pt-PT",
        "zh" => "zh-CN",
        other => other,
    }
}

/// The direction a page in this language is read in, as the `dir` of HTML.
pub fn direction(locale: &str) -> &'static str {
    if locale == "ar" { "rtl" } else { "ltr" }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_languages_fall_back_to_english() {
        assert_eq!(supported("ka"), "ka");
        assert_eq!(supported("xx"), "en");
        assert_eq!(english_name("uk"), "Ukrainian");
        assert_eq!(english_name("xx"), "English");
        assert_eq!((of_browser("zh"), of_browser("fr")), ("zh-CN", "fr"));
        assert_eq!((direction("ar"), direction("fr")), ("rtl", "ltr"));
    }
}
