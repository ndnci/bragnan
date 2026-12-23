// Sample text in other languages, on purpose. cspell:ignore contraseña passwort soleil
//! Types and helpers that keep secrets out of logs, events, errors and prompts.

use std::fmt;

/// Wraps a sensitive value so that `Debug`/`Display` never print it.
#[derive(Clone, PartialEq, Eq)]
pub struct Secret<T>(T);

impl<T> Secret<T> {
    pub fn new(value: T) -> Self {
        Self(value)
    }
    /// Explicit, greppable access to the inner value.
    pub fn expose(&self) -> &T {
        &self.0
    }
}

impl<T> fmt::Debug for Secret<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret([REDACTED])")
    }
}

impl<T> fmt::Display for Secret<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[REDACTED]")
    }
}

const REDACTED: &str = "[REDACTED]";

/// JSON keys whose values are always redacted, compared case-insensitively after removing `-`/`_`.
const SENSITIVE_KEYS: &[&str] = &[
    "password",
    "passphrase",
    "secret",
    "token",
    "accesstoken",
    "refreshtoken",
    "apikey",
    "authorization",
    "cookie",
    "setcookie",
    "privatekey",
    "clientsecret",
    "totp",
    "otp",
    "pin",
    "cvv",
    "cardnumber",
];

fn is_sensitive_key(key: &str) -> bool {
    let normalized: String = key
        .chars()
        .filter(|c| *c != '_' && *c != '-')
        .flat_map(char::to_lowercase)
        .collect();
    SENSITIVE_KEYS
        .iter()
        .any(|k| normalized == *k || normalized.ends_with(k))
}

/// Returns a copy of `value` where sensitive keys are replaced by `[REDACTED]` (recursively).
pub fn redact_json(value: &serde_json::Value) -> serde_json::Value {
    use serde_json::Value;
    match value {
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(k, v)| {
                    if is_sensitive_key(k) {
                        (k.clone(), Value::String(REDACTED.into()))
                    } else {
                        (k.clone(), redact_json(v))
                    }
                })
                .collect(),
        ),
        Value::Array(items) => Value::Array(items.iter().map(redact_json).collect()),
        other => other.clone(),
    }
}

/// Replaces every occurrence of each known secret value inside `text`.
/// Used on tool outputs before they reach models, logs or events.
pub fn scrub_known_secrets(text: &str, secrets: &[&str]) -> String {
    let mut out = text.to_owned();
    for s in secrets.iter().filter(|s| s.len() >= 4) {
        out = out.replace(s, REDACTED);
    }
    out
}

/// Whether free text appears to contain a credential or a payment card number: API keys and tokens
/// with well-known prefixes, private keys, "password: ..." assignments, long random-looking tokens
/// and numbers that pass the Luhn check. Used to keep secrets out of memory, embeddings and prompts
/// (they belong in the vault). Errs on the side of refusing.
pub fn looks_like_secret(text: &str) -> bool {
    const PREFIXES: [&str; 12] = [
        "sk-",
        "sk_live_",
        "rk_live_",
        "ghp_",
        "gho_",
        "github_pat_",
        "xoxb-",
        "xoxp-",
        "glpat-",
        "AKIA",
        "AIza",
        "hf_",
    ];
    if text.contains("-----BEGIN") && text.contains("PRIVATE KEY") {
        return true;
    }
    let lower = text.to_lowercase();
    for label in [
        "password",
        "passwd",
        "mot de passe",
        "passwort",
        "contraseña",
        "api key",
        "api_key",
        "secret key",
    ] {
        if let Some(i) = lower.find(label) {
            let rest = lower[i + label.len()..].trim_start();
            if (rest.starts_with(':') || rest.starts_with('=') || rest.starts_with("is "))
                && rest
                    .trim_start_matches([':', '='])
                    .trim_start_matches("is ")
                    .trim()
                    .len()
                    >= 4
            {
                return true;
            }
        }
    }
    let token_chars = |c: char| c.is_ascii_alphanumeric() || "-_+/=.".contains(c);
    for word in text.split(|c: char| !token_chars(c)) {
        if word.len() >= 16 && PREFIXES.iter().any(|p| word.starts_with(p)) {
            return true;
        }
        // Long, mixed letters and digits, few repeats: a random token.
        if word.len() >= 32 {
            let digits = word.chars().filter(char::is_ascii_digit).count();
            let letters = word.chars().filter(char::is_ascii_alphabetic).count();
            let upper = word.chars().filter(char::is_ascii_uppercase).count();
            let distinct = word.chars().collect::<std::collections::HashSet<_>>().len();
            if digits >= 4 && letters >= 8 && upper >= 2 && distinct >= 16 {
                return true;
            }
        }
    }
    // Payment cards: 13-19 digits (spaces or dashes allowed) passing Luhn.
    let mut digits: Vec<u32> = Vec::new();
    let check = |digits: &mut Vec<u32>| {
        let ok = (13..=19).contains(&digits.len()) && luhn(digits);
        digits.clear();
        ok
    };
    // The number of an email address is no card: hidden, nobody would see whom an approval writes to.
    let address = |word: &str| {
        word.split_once('@')
            .is_some_and(|(name, host)| !name.is_empty() && host.contains('.'))
    };
    let words = text.split_inclusive(char::is_whitespace);
    for c in words.flat_map(|w| if address(w) { "@" } else { w }.chars()) {
        if let Some(d) = c.to_digit(10) {
            digits.push(d);
        } else if c == ' ' || c == '-' {
            continue;
        } else if check(&mut digits) {
            return true;
        }
    }
    check(&mut digits)
}

/// Replaces each line of `text` that [`looks_like_secret`] with a redaction marker. Used on
/// document passages before they are embedded, shown to a model or sent in events: a document may
/// hold a credential the user never meant the agent to read.
pub fn mask_secret_lines(text: &str) -> std::borrow::Cow<'_, str> {
    if !looks_like_secret(text) {
        return std::borrow::Cow::Borrowed(text);
    }
    if text.contains("PRIVATE KEY") {
        return std::borrow::Cow::Borrowed(REDACTED);
    }
    let masked: Vec<&str> = text
        .split('\n')
        .map(|line| if looks_like_secret(line) { REDACTED } else { line })
        .collect();
    let joined = masked.join("\n");
    // A secret split across lines (a card number, a PEM block) hides the whole passage.
    if looks_like_secret(&joined) {
        std::borrow::Cow::Borrowed(REDACTED)
    } else {
        std::borrow::Cow::Owned(joined)
    }
}

fn luhn(digits: &[u32]) -> bool {
    let sum: u32 = digits
        .iter()
        .rev()
        .enumerate()
        .map(|(i, d)| {
            if i % 2 == 1 {
                let x = d * 2;
                if x > 9 { x - 9 } else { x }
            } else {
                *d
            }
        })
        .sum();
    sum.is_multiple_of(10)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn secret_lines_are_masked() {
        let text = "Wi-Fi notes\npassword: hunter2hunter2\nRouter in the hall";
        let masked = mask_secret_lines(text);
        assert!(!masked.contains("hunter2"));
        assert!(masked.contains("Router in the hall"));
        assert_eq!(mask_secret_lines("nothing here"), "nothing here");
        let pem = "-----BEGIN RSA PRIVATE KEY-----\nabc\n-----END RSA PRIVATE KEY-----";
        assert_eq!(mask_secret_lines(pem), REDACTED);
    }

    #[test]
    fn secret_is_never_printed() {
        let s = Secret::new("hunter2".to_string());
        assert_eq!(format!("{s}"), "[REDACTED]");
        assert!(!format!("{s:?}").contains("hunter2"));
        assert_eq!(s.expose(), "hunter2");
    }

    #[test]
    fn redacts_nested_sensitive_keys() {
        let v = json!({"user":"a","Password":"x","nested":{"api_key":"k","list":[{"refresh-token":"r"}]},"count":2});
        let r = redact_json(&v);
        assert_eq!(r["Password"], "[REDACTED]");
        assert_eq!(r["nested"]["api_key"], "[REDACTED]");
        assert_eq!(r["nested"]["list"][0]["refresh-token"], "[REDACTED]");
        assert_eq!(r["user"], "a");
        assert_eq!(r["count"], 2);
    }

    #[test]
    fn scrubs_known_secret_values() {
        let out = scrub_known_secrets("login ok with sk-abc123 for bob", &["sk-abc123", "ab"]);
        assert_eq!(out, "login ok with [REDACTED] for bob");
    }

    #[test]
    fn detects_secrets_in_free_text() {
        assert!(looks_like_secret("my key is sk-proj-abcdefghijklmnop1234"));
        assert!(looks_like_secret("Password: hunter22"));
        assert!(looks_like_secret("mot de passe = soleil2026"));
        assert!(looks_like_secret("card 4111 1111 1111 1111 exp 12/29"));
        assert!(!looks_like_secret("to: ada-4111111111111111@example.test"));
        assert!(looks_like_secret("ada@example.test pays with 4111111111111111"));
        assert!(looks_like_secret("-----BEGIN OPENSSH PRIVATE KEY-----"));
        assert!(looks_like_secret("token aZ3kP9qL2mX8vB7nC4tR6yW1uE5oI0sDf"));
        assert!(!looks_like_secret("My sister Anna was born on 12 March 1990."));
        assert!(!looks_like_secret("I forgot my password again"));
        assert!(!looks_like_secret("Call me at 06 12 34 56 78"));
        assert!(!looks_like_secret("order 2026-12-05 #4412"));
    }
}
