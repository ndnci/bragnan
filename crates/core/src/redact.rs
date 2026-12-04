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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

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
}
