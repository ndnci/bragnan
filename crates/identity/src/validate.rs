//! Input validation for identity fields. Errors use stable field/code pairs for i18n on clients.

use bragnan_core::Error;

pub const LOCALES: &[&str] = &[
    "en", "fr", "es", "it", "de", "nl", "pt", "sv", "da", "nb", "fi", "zh", "ja", "ko", "ar", "hi", "az",
    "hy", "ka", "tr", "ru", "uk",
];
pub const THEMES: &[&str] = &["system", "light", "dark"];

pub fn email(raw: &str) -> Result<String, Error> {
    let e = raw.trim().to_lowercase();
    let valid = e.len() >= 3
        && e.len() <= 320
        && !e.chars().any(char::is_whitespace)
        && e.matches('@').count() == 1
        && e.split_once('@').is_some_and(|(local, domain)| {
            !local.is_empty() && !domain.is_empty() && !domain.starts_with('.') && !domain.ends_with('.')
        });
    if valid {
        Ok(e)
    } else {
        Err(Error::field("email", "invalid"))
    }
}

/// A whole name, from a client that does not know the two others (ADR-0120).
pub fn display_name(raw: &str) -> Result<String, Error> {
    bounded("display_name", raw, 1, 120)
}

pub fn first_name(raw: &str) -> Result<String, Error> {
    bounded("first_name", raw, 1, 120)
}

/// Not everyone has one: it can be empty.
pub fn last_name(raw: &str) -> Result<String, Error> {
    bounded("last_name", raw, 0, 120)
}

pub fn workspace_name(raw: &str) -> Result<String, Error> {
    bounded("name", raw, 1, 120)
}

pub fn locale(raw: &str) -> Result<String, Error> {
    let l = raw.trim().to_lowercase();
    if LOCALES.contains(&l.as_str()) {
        Ok(l)
    } else {
        Err(Error::field("locale", "unsupported"))
    }
}

pub fn theme(raw: &str) -> Result<String, Error> {
    let t = raw.trim().to_lowercase();
    if THEMES.contains(&t.as_str()) {
        Ok(t)
    } else {
        Err(Error::field("theme", "unsupported"))
    }
}

/// IANA timezone names: conservative syntax check (full validation happens in the scheduler with tzdb).
pub fn timezone(raw: &str) -> Result<String, Error> {
    let t = raw.trim();
    let ok = !t.is_empty()
        && t.len() <= 64
        && t.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '_' | '-' | '+'));
    if ok {
        Ok(t.to_owned())
    } else {
        Err(Error::field("timezone", "invalid"))
    }
}

fn bounded(field: &str, raw: &str, min: usize, max: usize) -> Result<String, Error> {
    let v = raw.trim();
    let n = v.chars().count();
    if n < min {
        return Err(Error::field(field, "required"));
    }
    if n > max {
        return Err(Error::field(field, "too_long"));
    }
    if v.chars().any(char::is_control) {
        return Err(Error::field(field, "invalid"));
    }
    Ok(v.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn email_rules() {
        assert_eq!(
            email(" Alice@Example.ORG ").ok().as_deref(),
            Some("alice@example.org")
        );
        for bad in ["", "a", "a@", "@b", "a b@c.d", "a@@b", "a@.b", "a@b."] {
            assert!(email(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn names_and_enums() {
        assert!(display_name("  ").is_err());
        assert!(display_name(&"x".repeat(121)).is_err());
        assert_eq!(display_name(" Ada ").ok().as_deref(), Some("Ada"));
        assert!(display_name("bad\u{7}").is_err());
        assert!(locale("FR").is_ok());
        assert!(locale("xx").is_err());
        assert!(LOCALES.iter().copied().eq(bragnan_core::locale::codes()));
        assert!(theme("dark").is_ok());
        assert!(timezone("Europe/Paris").is_ok());
        assert!(timezone("Europe/Paris; DROP").is_err());
    }
}
