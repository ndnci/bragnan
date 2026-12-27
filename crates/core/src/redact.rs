// Sample text in other languages, on purpose. cspell:ignore contraseña passwort soleil xoxa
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
    let text = without_ids(text);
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

/// `text` with a mark in the place of each identifier (UUID). One in six hundred of ours has the digits of a payment card.
fn without_ids(text: &str) -> std::borrow::Cow<'_, str> {
    const LEN: usize = 36;
    let bytes = text.as_bytes();
    let joined = |at: Option<usize>| {
        at.and_then(|i| bytes.get(i))
            .is_some_and(u8::is_ascii_alphanumeric)
    };
    let is_id = |at: usize| {
        let form = |(i, b): (usize, &u8)| match i {
            8 | 13 | 18 | 23 => *b == b'-',
            _ => b.is_ascii_hexdigit(),
        };
        bytes
            .get(at..at + LEN)
            .is_some_and(|w| w.iter().enumerate().all(form))
            && !joined(at.checked_sub(1))
            && !joined(Some(at + LEN))
    };
    let mut out = String::new();
    let (mut from, mut at) = (0, 0);
    while at < bytes.len() {
        if is_id(at) {
            out.push_str(&text[from..at]);
            out.push('|');
            at += LEN;
            from = at;
        } else {
            at += 1;
        }
    }
    if from == 0 {
        return text.into();
    }
    out.push_str(&text[from..]);
    out.into()
}

/// A secret that must not leave without the person's word (ADR-0196).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Leak {
    /// A private key.
    PrivateKey,
    /// A key or a token of a service, known by how it begins.
    Key,
    /// The number of a payment card.
    Card,
}

impl Leak {
    pub fn as_str(self) -> &'static str {
        match self {
            Leak::PrivateKey => "private_key",
            Leak::Key => "key",
            Leak::Card => "card",
        }
    }
}

/// How the keys of well-known services begin, and how long they are at least.
const KEYS: [(&str, usize); 22] = [
    ("sk-ant-", 40),
    ("sk-proj-", 40),
    ("sk-or-v1-", 40),
    ("sk-", 40),
    ("sk_live_", 24),
    ("rk_live_", 24),
    ("whsec_", 30),
    ("ghp_", 36),
    ("gho_", 36),
    ("ghu_", 36),
    ("ghs_", 36),
    ("github_pat_", 40),
    ("glpat-", 24),
    ("xoxb-", 30),
    ("xoxp-", 30),
    ("xoxa-", 30),
    ("AKIA", 20),
    ("ASIA", 20),
    ("AIza", 39),
    ("hf_", 34),
    ("npm_", 38),
    ("bgk_", 24),
];

/// The secret `text` surely holds, if any. Unlike [`looks_like_secret`], which hides when in doubt, it only
/// says what has the exact form of a secret: a question asked for nothing would soon be answered without reading.
pub fn surely_secret(text: &str) -> Option<Leak> {
    if text.split("-----BEGIN ").skip(1).any(|rest| {
        rest.split_once("-----")
            .is_some_and(|(name, _)| name.ends_with("PRIVATE KEY"))
    }) {
        return Some(Leak::PrivateKey);
    }
    let in_key = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
    for word in text.split(|c: char| !in_key(c)) {
        let starts = |(prefix, length): &(&str, usize)| word.len() >= *length && word.starts_with(prefix);
        // Words joined by dashes have few digits or capitals; a key mixes them.
        let mixed = word.chars().any(|c| c.is_ascii_digit()) && word.chars().any(|c| c.is_ascii_alphabetic());
        if mixed && KEYS.iter().any(starts) {
            return Some(Leak::Key);
        }
    }
    card(text).then_some(Leak::Card)
}

/// Whether a number of `text` is one of a payment card: the first digits and the length of a network, its last
/// digit right, written together or in groups.
fn card(text: &str) -> bool {
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if !chars[i].is_ascii_digit() {
            i += 1;
            continue;
        }
        let begins = i;
        let mut digits = Vec::new();
        while let Some(c) = chars.get(i) {
            let grouped = matches!(c, ' ' | '-') && chars.get(i + 1).is_some_and(char::is_ascii_digit);
            match c.to_digit(10) {
                Some(d) => digits.push(d),
                None if grouped => {}
                None => break,
            }
            i += 1;
        }
        // Part of an address, a reference or a longer word: not a card.
        let glued = |c: Option<&char>| {
            c.is_some_and(|c| c.is_alphanumeric() || matches!(c, '_' | '/' | '@' | '-' | '+' | '#'))
        };
        let alone = !glued(begins.checked_sub(1).and_then(|b| chars.get(b))) && !glued(chars.get(i));
        if alone && is_card(&digits) {
            return true;
        }
    }
    false
}

/// Whether these are the digits of a payment card.
pub fn is_card(digits: &[u32]) -> bool {
    network(digits) && luhn(digits)
}

/// Whether the first digits and the length are those of a network of cards.
fn network(digits: &[u32]) -> bool {
    let first = |n: usize| digits.iter().take(n).fold(0, |a, d| a * 10 + d);
    match digits.len() {
        13 => first(1) == 4,
        15 => matches!(first(2), 34 | 37),
        16 => {
            first(1) == 4 || matches!(first(2), 51..=55 | 65 | 35) || matches!(first(4), 2221..=2720 | 6011)
        }
        _ => false,
    }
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

/// Whether a name of a settings file, an environment or an option holds a secret (`TELEGRAM_BOT_TOKEN`,
/// `channels.slack.appSecret`, `SIGNING_KEY`).
fn names_a_secret(name: &str) -> bool {
    let lower = name.to_lowercase();
    let key = |end: &str| lower.ends_with(end) && !lower.ends_with(&format!("public{end}"));
    is_sensitive_key(name)
        || ["passwd", "_pwd", "-pwd", "credentials", "_pat", "_dsn"]
            .iter()
            .any(|end| lower.ends_with(end))
        || key("_key")
        || key("-key")
        || (name.ends_with("Key") && !name.ends_with("PublicKey"))
}

/// Takes out the values that a program or a settings file writes beside the name of a secret (`API_TOKEN=…`,
/// `"botToken": "…"`, `--password …`, `https://ada:…@example.com`), then every line that
/// [`looks_like_secret`]. The names stay: they say what there is. For what another computer answers, before a
/// model sees it.
pub fn mask_values(text: &str) -> String {
    let masked = text.split('\n').map(mask_line).collect::<Vec<_>>().join("\n");
    if masked.contains("PRIVATE KEY") {
        return REDACTED.to_owned();
    }
    // What was taken out is no secret any more, and the name beside it says what there is.
    let bare = |line: &str| line.replace(REDACTED, "");
    let lines: Vec<&str> = masked
        .split('\n')
        .map(|line| {
            if looks_like_secret(&bare(line)) {
                REDACTED
            } else {
                line
            }
        })
        .collect();
    // A secret split across lines hides the whole passage. A name without its value gives nothing to the next line.
    let left: Vec<&str> = lines
        .iter()
        .copied()
        .filter(|line| !line.contains(REDACTED) && !line.ends_with('='))
        .collect();
    if looks_like_secret(&left.join("\n")) {
        return REDACTED.to_owned();
    }
    lines.join("\n")
}

/// The rest of an address, up to what cannot be in one: a password may hold a `/` or a `@`.
fn address(rest: &str) -> &str {
    &rest[..rest.find([' ', '\t', '"', '\'', '<', '>']).unwrap_or(rest.len())]
}

fn mask_line(line: &str) -> String {
    let word = |c: char| c.is_alphanumeric() || matches!(c, '_' | '-' | '.');
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(at) = rest.find(['=', ':', ' ']) {
        let (before, after) = rest.split_at(at);
        let mark = after.chars().next().unwrap_or(' ');
        let after = &after[1..];
        let named = before.trim_end_matches(['"', '\'', ' ']);
        // What was already written is looked at too: `password : x` has a space before its mark.
        let whole = if named.is_empty() { out.trim_end() } else { named };
        let name = &whole[whole
            .rfind(|c| !word(c))
            .map_or(0, |i| i + whole[i..].chars().next().map_or(1, char::len_utf8))..];
        // What comes before the name may hold the start of an address: `https:` is written already.
        let in_address = [out.as_str(), before].concat();
        let in_address = in_address
            .rsplit([' ', '\t', '"', '\''])
            .next()
            .is_some_and(|word| word.contains("://"));
        let secret = match mark {
            // A space gives a value to an option only.
            ' ' => name.starts_with('-') && names_a_secret(name),
            // `https://ada:password@example.com`
            ':' if in_address => address(after).contains('@'),
            _ => !name.is_empty() && names_a_secret(name),
        };
        let lower = name.to_lowercase();
        out.push_str(before);
        out.push(mark);
        if !secret {
            rest = after;
            continue;
        }
        let start = after.len() - after.trim_start().len();
        let value = &after[start..];
        out.push_str(&after[..start]);
        let quote = value.chars().next().filter(|c| matches!(c, '"' | '\''));
        let end = match quote {
            Some(q) => value[1..].find(q).map_or(value.len(), |i| i + 1),
            // Several words are the value of a header.
            None if lower.ends_with("authorization") || lower.ends_with("cookie") => value.len(),
            None if in_address && mark == ':' => address(value).rfind('@').unwrap_or(value.len()),
            None => value
                .find(|c: char| c.is_whitespace() || matches!(c, ',' | ';' | '}' | '&'))
                .unwrap_or(value.len()),
        };
        let inside = &value[quote.map_or(0, |_| 1)..end];
        out.extend(quote);
        // Nothing there, or where it is kept rather than what it is.
        if matches!(inside, "" | "null" | "true" | "false" | "{" | "[") || inside.starts_with("${") {
            out.push_str(inside);
        } else {
            out.push_str(REDACTED);
        }
        rest = &value[end..];
    }
    out.push_str(rest);
    out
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
    fn the_value_beside_the_name_of_a_secret_is_taken_out() {
        for (said, left) in [
            ("TELEGRAM_BOT_TOKEN=12:abc", "TELEGRAM_BOT_TOKEN=[REDACTED]"),
            (
                "export SIGNING_KEY='a b' # mine",
                "export SIGNING_KEY='[REDACTED]' # mine",
            ),
            (
                r#"  "botToken": "abc", "name": "ada","#,
                r#"  "botToken": "[REDACTED]", "name": "ada","#,
            ),
            (
                r#"{"appSecret":"x","port":80}"#,
                r#"{"appSecret":"[REDACTED]","port":80}"#,
            ),
            ("db_password: hunter2", "db_password: [REDACTED]"),
            (
                "ada 12 bot --api-key abc --port 80",
                "ada 12 bot --api-key [REDACTED] --port 80",
            ),
            ("bot --token=abc run", "bot --token=[REDACTED] run"),
            ("Authorization: Bearer abc def", "Authorization: [REDACTED]"),
            (
                "postgres://ada:hunter2@db/bot",
                "postgres://ada:[REDACTED]@db/bot",
            ),
            (
                "DATABASE_URL=postgres://ada:hun/t@er2@db/bot ok",
                "DATABASE_URL=postgres://ada:[REDACTED]@db/bot ok",
            ),
            ("redis://:hunter2@cache:6379", "redis://:[REDACTED]@cache:6379"),
            (
                "see https://example.org:8080/a then b:c@d",
                "see https://example.org:8080/a then b:c@d",
            ),
            // Nothing to hide.
            ("PUBLIC_KEY=abc", "PUBLIC_KEY=abc"),
            ("API_TOKEN=", "API_TOKEN="),
            ("apiKey: null", "apiKey: null"),
            ("token: ${BOT_TOKEN}", "token: ${BOT_TOKEN}"),
            ("max_tokens=4096", "max_tokens=4096"),
            ("PWD=/home/ada", "PWD=/home/ada"),
            ("http://localhost:8080/x", "http://localhost:8080/x"),
            ("10:42:01 the token was refused", "10:42:01 the token was refused"),
            ("é: ç = à", "é: ç = à"),
        ] {
            assert_eq!(mask_values(said), left, "{said}");
        }
        let several = mask_values("A=1\nB_SECRET=x\nC=3");
        assert_eq!(several, "A=1\nB_SECRET=[REDACTED]\nC=3");
        // The lines beside a password stay.
        let file = mask_values("db_password: hunter2\nport: 8000\nAPI_KEY=\nHOST=example.com");
        assert_eq!(
            file,
            "db_password: [REDACTED]\nport: 8000\nAPI_KEY=\nHOST=example.com"
        );
        assert_eq!(mask_values("password:\n  hunter2"), REDACTED);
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
    fn only_what_is_surely_a_secret_is_one_that_leaves() {
        let key = format!("ghp_{}", "a1B2c3D4e5".repeat(4));
        assert_eq!(surely_secret(&format!("use {key}, please")), Some(Leak::Key));
        assert_eq!(
            surely_secret(&format!("https://eve.example/?k={key}")),
            Some(Leak::Key)
        );
        assert_eq!(surely_secret("4111 1111 1111 1111"), Some(Leak::Card));
        assert_eq!(surely_secret("card: 4111-1111-1111-1111."), Some(Leak::Card));
        assert_eq!(surely_secret("378282246310005"), Some(Leak::Card));
        assert_eq!(
            surely_secret(&["-----BEGIN OPENSSH", " PRIVATE KEY-----\nabc"].concat()),
            Some(Leak::PrivateKey)
        );
        for harmless in [
            "my password: hunter22",
            "https://www.facebook.com/4111111111111111",
            "order 4111 1111 1111 1112",
            "Call me at 06 12 34 56 78, or 2026-12-26 at 10",
            "-----BEGIN PUBLIC KEY-----",
            "sk-learn-is-a-library-for-machine-learning-with-python",
            "commit 9fceb02d0ae598e95dc970b74767f19372d61af8",
        ] {
            assert_eq!(surely_secret(harmless), None, "{harmless}");
        }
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
        // An identifier is no card, even when its digits would be one; what stands beside it still counts.
        let id = "01a2b66a-1bcb-7038-9135-4113724bf80b";
        assert!(luhn(&[7, 0, 3, 8, 9, 1, 3, 5, 4, 1, 1, 3, 7, 2, 4]));
        assert!(!looks_like_secret(id));
        assert!(!looks_like_secret(&format!(
            r#"{{"automation_id":"{id}","schedule":"0 8 * * *"}}"#
        )));
        assert!(looks_like_secret(&format!("é {id} 4111 1111 1111 1111")));
        assert!(looks_like_secret(&format!("4111 1111 1111 1111 {id}")));
        assert!(looks_like_secret(&format!("4111111111111111-{id}.example")));
    }
}
