//! Small readers for what other agents write: Markdown memory files, `.env` files, JSON5
//! settings and YAML-like `key: value` lines, and the names that mark a value as a secret.

use std::collections::BTreeMap;

use bragnan_core::redact::looks_like_secret;
use serde_json::{Map, Value};

/// Longest memory item kept (the memory store's own limit).
pub const MAX_ITEM_CHARS: usize = 2000;
/// Items read from one document, at most.
pub const MAX_ITEMS: usize = 500;

/// A YAML front matter (`---` … `---`) as `key: value` pairs, and the text after it.
pub fn front_matter(text: &str) -> (BTreeMap<String, String>, &str) {
    let mut out = BTreeMap::new();
    let Some(rest) = text
        .strip_prefix("---\n")
        .or_else(|| text.strip_prefix("---\r\n"))
    else {
        return (out, text);
    };
    let Some(end) = rest.find("\n---") else {
        return (out, text);
    };
    for line in rest[..end].lines() {
        if let Some((k, v)) = line.split_once(':')
            && !k.starts_with(' ')
        {
            let v = v.trim().trim_matches(['"', '\'']);
            out.insert(k.trim().to_owned(), v.to_owned());
        }
    }
    let after = &rest[end + 4..];
    (
        out,
        after.trim_start_matches(['-']).trim_start_matches(['\r', '\n']),
    )
}

fn cut(s: &str) -> String {
    s.chars().take(MAX_ITEM_CHARS).collect()
}

fn bullet(line: &str) -> Option<&str> {
    let t = line.trim_start();
    for p in ["- [ ] ", "- [x] ", "- ", "* ", "+ "] {
        if let Some(r) = t.strip_prefix(p) {
            return Some(r);
        }
    }
    let digits = t.chars().take_while(char::is_ascii_digit).count();
    if digits > 0 && digits < 4 {
        let r = &t[digits..];
        if let Some(r) = r.strip_prefix(". ").or_else(|| r.strip_prefix(") ")) {
            return Some(r);
        }
    }
    None
}

/// The statements of a Markdown document: each list item and each paragraph, without headings,
/// code blocks or tables. Returns them and how many were left out because they look like a
/// secret.
pub fn markdown_items(text: &str) -> (Vec<String>, usize) {
    let (_, body) = front_matter(text);
    let mut items: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut fenced = false;
    let flush = |current: &mut String, items: &mut Vec<String>| {
        let t = current.split_whitespace().collect::<Vec<_>>().join(" ");
        if t.chars().count() >= 3 {
            items.push(cut(&t));
        }
        current.clear();
    };
    for line in body.lines() {
        let t = line.trim();
        if t.starts_with("```") || t.starts_with("~~~") {
            flush(&mut current, &mut items);
            fenced = !fenced;
            continue;
        }
        if fenced {
            continue;
        }
        // `§` separates entries in Hermes Agent's memory files.
        if t.is_empty()
            || t.starts_with('#')
            || t.starts_with('|')
            || t.starts_with("<!--")
            || t == "---"
            || t == "§"
        {
            flush(&mut current, &mut items);
            continue;
        }
        if let Some(rest) = bullet(line) {
            flush(&mut current, &mut items);
            current.push_str(rest);
        } else {
            current.push(' ');
            current.push_str(t);
        }
    }
    flush(&mut current, &mut items);
    let before = items.len();
    items.retain(|i| !looks_like_secret(i));
    let withheld = before - items.len();
    items.truncate(MAX_ITEMS);
    (items, withheld)
}

/// `KEY=value` lines of a `.env` file (`export` and quotes allowed, comments skipped).
pub fn dotenv(text: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for line in text.lines() {
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        let t = t.strip_prefix("export ").unwrap_or(t);
        let Some((k, v)) = t.split_once('=') else { continue };
        let k = k.trim();
        if k.is_empty() || !k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
            continue;
        }
        let v = v.trim();
        let v = if (v.starts_with('"') && v.ends_with('"') && v.len() >= 2)
            || (v.starts_with('\'') && v.ends_with('\'') && v.len() >= 2)
        {
            &v[1..v.len() - 1]
        } else {
            v.split(" #").next().unwrap_or(v).trim()
        };
        out.push((k.to_owned(), v.to_owned()));
    }
    out
}

/// `key: value` lines of a YAML file at any depth (enough to find secrets; lists and blocks are
/// ignored).
pub fn yaml_pairs(text: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for line in text.lines() {
        let t = line.trim().trim_start_matches("- ");
        if t.starts_with('#') {
            continue;
        }
        let Some((k, v)) = t.split_once(':') else { continue };
        let v = v.split(" #").next().unwrap_or(v).trim().trim_matches(['"', '\'']);
        if v.is_empty() || v == "|" || v == ">" {
            continue;
        }
        out.push((k.trim().trim_matches(['"', '\'']).to_owned(), v.to_owned()));
    }
    out
}

/// The words of a setting's name: `OPENAI_API_KEY` and `openaiApiKey` give `openai`, `api`,
/// `key`.
pub fn words(name: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut prev_lower = false;
    for c in name.chars() {
        if !c.is_ascii_alphanumeric() {
            if !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
            prev_lower = false;
            continue;
        }
        if c.is_ascii_uppercase() && prev_lower && !cur.is_empty() {
            out.push(std::mem::take(&mut cur));
        }
        prev_lower = c.is_ascii_lowercase() || c.is_ascii_digit();
        cur.push(c.to_ascii_lowercase());
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// Whether a setting with this name holds a secret (`…_KEY`, `…Token`, `password`, …).
pub fn secret_name(name: &str) -> bool {
    let w = words(name);
    let Some(last) = w.last() else { return false };
    matches!(
        last.as_str(),
        "key" | "apikey" | "token" | "secret" | "password" | "passwd" | "pat" | "credential"
    ) && !(w.len() >= 2 && matches!(w[w.len() - 2].as_str(), "public" | "max" | "num"))
}

/// Whether the name marks a password (kept as a login rather than an API key).
pub fn password_name(name: &str) -> bool {
    words(name)
        .last()
        .is_some_and(|l| l == "password" || l == "passwd")
}

/// Whether a value is a reference or a placeholder rather than a secret.
pub fn placeholder(v: &str) -> bool {
    let t = v.trim();
    t.len() < 4
        || t.starts_with('$')
        || t.starts_with("{{")
        || t.starts_with('<')
        || t.contains("your-")
        || t.contains("YOUR_")
        || t.chars().all(|c| c == '*' || c == 'x' || c == 'X' || c == '.')
}

/// A value shown masked: dots and its last four characters when it is long enough.
pub fn masked(v: &str) -> String {
    let n = v.chars().count();
    if n >= 12 {
        let tail: String = v.chars().skip(n - 4).collect();
        format!("••••{tail}")
    } else {
        "••••".to_owned()
    }
}

// ── JSON5 ───────────────────────────────────────────────────────────────────

/// Parses JSON5 (comments, trailing commas, unquoted keys, single quotes, hexadecimal numbers),
/// as OpenClaw writes its settings. `None` when it is not valid.
pub fn json5(text: &str) -> Option<Value> {
    let mut p = Json5 {
        s: text.as_bytes(),
        i: 0,
        depth: 0,
    };
    p.ws();
    let v = p.value()?;
    p.ws();
    (p.i == p.s.len()).then_some(v)
}

struct Json5<'a> {
    s: &'a [u8],
    i: usize,
    depth: usize,
}

impl Json5<'_> {
    fn peek(&self) -> Option<u8> {
        self.s.get(self.i).copied()
    }

    fn ws(&mut self) {
        loop {
            match self.peek() {
                Some(b' ' | b'\t' | b'\n' | b'\r') => self.i += 1,
                Some(b'/') if self.s.get(self.i + 1) == Some(&b'/') => {
                    while self.peek().is_some_and(|c| c != b'\n') {
                        self.i += 1;
                    }
                }
                Some(b'/') if self.s.get(self.i + 1) == Some(&b'*') => {
                    self.i += 2;
                    while self.i < self.s.len()
                        && !(self.peek() == Some(b'*') && self.s.get(self.i + 1) == Some(&b'/'))
                    {
                        self.i += 1;
                    }
                    self.i = (self.i + 2).min(self.s.len());
                }
                _ => return,
            }
        }
    }

    fn value(&mut self) -> Option<Value> {
        self.depth += 1;
        if self.depth > 64 {
            return None;
        }
        let v = match self.peek()? {
            b'{' => self.object(),
            b'[' => self.array(),
            b'"' | b'\'' => self.string().map(Value::String),
            _ => self.word(),
        };
        self.depth -= 1;
        v
    }

    fn object(&mut self) -> Option<Value> {
        self.i += 1;
        let mut map = Map::new();
        loop {
            self.ws();
            match self.peek()? {
                b'}' => {
                    self.i += 1;
                    return Some(Value::Object(map));
                }
                b'"' | b'\'' => {
                    let k = self.string()?;
                    self.entry(&mut map, k)?;
                }
                _ => {
                    let start = self.i;
                    while self
                        .peek()
                        .is_some_and(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'$' || c >= 0x80)
                    {
                        self.i += 1;
                    }
                    if self.i == start {
                        return None;
                    }
                    let k = std::str::from_utf8(&self.s[start..self.i]).ok()?.to_owned();
                    self.entry(&mut map, k)?;
                }
            }
            self.ws();
            match self.peek()? {
                b',' => self.i += 1,
                b'}' => {}
                _ => return None,
            }
        }
    }

    fn entry(&mut self, map: &mut Map<String, Value>, k: String) -> Option<()> {
        self.ws();
        if self.peek()? != b':' {
            return None;
        }
        self.i += 1;
        self.ws();
        let v = self.value()?;
        map.insert(k, v);
        Some(())
    }

    fn array(&mut self) -> Option<Value> {
        self.i += 1;
        let mut out = Vec::new();
        loop {
            self.ws();
            if self.peek()? == b']' {
                self.i += 1;
                return Some(Value::Array(out));
            }
            out.push(self.value()?);
            self.ws();
            match self.peek()? {
                b',' => self.i += 1,
                b']' => {}
                _ => return None,
            }
        }
    }

    fn string(&mut self) -> Option<String> {
        let quote = self.peek()?;
        self.i += 1;
        let mut out: Vec<u8> = Vec::new();
        loop {
            let c = self.peek()?;
            self.i += 1;
            match c {
                c if c == quote => break,
                b'\\' => {
                    let e = self.peek()?;
                    self.i += 1;
                    match e {
                        b'n' => out.push(b'\n'),
                        b't' => out.push(b'\t'),
                        b'r' => out.push(b'\r'),
                        b'b' => out.push(8),
                        b'f' => out.push(12),
                        b'0' => out.push(0),
                        b'\n' => {}
                        b'u' => {
                            let hex = std::str::from_utf8(self.s.get(self.i..self.i + 4)?).ok()?;
                            let code = u32::from_str_radix(hex, 16).ok()?;
                            self.i += 4;
                            let ch = char::from_u32(code).unwrap_or('\u{fffd}');
                            let mut b = [0u8; 4];
                            out.extend_from_slice(ch.encode_utf8(&mut b).as_bytes());
                        }
                        other => out.push(other),
                    }
                }
                c => out.push(c),
            }
        }
        String::from_utf8(out).ok()
    }

    fn word(&mut self) -> Option<Value> {
        let start = self.i;
        while self
            .peek()
            .is_some_and(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'+' | b'-' | b'_'))
        {
            self.i += 1;
        }
        let w = std::str::from_utf8(&self.s[start..self.i]).ok()?;
        match w {
            "" => None,
            "true" => Some(Value::Bool(true)),
            "false" => Some(Value::Bool(false)),
            "null" | "Infinity" | "-Infinity" | "+Infinity" | "NaN" => Some(Value::Null),
            w => {
                let (neg, digits) = match w.strip_prefix('-') {
                    Some(d) => (true, d),
                    None => (false, w.trim_start_matches('+')),
                };
                if let Some(hex) = digits.strip_prefix("0x").or_else(|| digits.strip_prefix("0X")) {
                    let n = i64::from_str_radix(hex, 16).ok()?;
                    return Some(Value::from(if neg { -n } else { n }));
                }
                if let Ok(n) = w.trim_start_matches('+').parse::<i64>() {
                    return Some(Value::from(n));
                }
                w.trim_start_matches('+').parse::<f64>().ok().map(Value::from)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_json5_as_openclaw_writes_it() {
        let text = r#"// OpenClaw settings
{
  agents: { defaults: { workspace: '~/.openclaw/workspace', maxTokens: 0x10, }, },
  /* channels */
  channels: { telegram: { botToken: "123:abc", enabled: true } },
  "quoted": [1, 2.5, -3, +4, null,],
}"#;
        assert_eq!(
            json5(text).unwrap(),
            json!({
                "agents": {"defaults": {"workspace": "~/.openclaw/workspace", "maxTokens": 16}},
                "channels": {"telegram": {"botToken": "123:abc", "enabled": true}},
                "quoted": [1, 2.5, -3, 4, null]
            })
        );
        assert!(json5("{ a: }").is_none());
        assert!(json5(&"[".repeat(100)).is_none());
    }

    #[test]
    fn names_tell_secrets_from_settings() {
        for s in [
            "OPENAI_API_KEY",
            "botToken",
            "apiKey",
            "key",
            "TELEGRAM_BOT_TOKEN",
            "SMTP_PASSWORD",
            "client_secret",
            "primaryApiKey",
        ] {
            assert!(secret_name(s), "{s}");
        }
        for s in [
            "MAX_TOKENS",
            "DISCORD_HOME_CHANNEL",
            "TOKEN_LIMIT",
            "PUBLIC_KEY",
            "MODAL_TOKEN_ID",
            "model",
        ] {
            assert!(!secret_name(s), "{s}");
        }
        assert_eq!(words("openaiApiKey"), vec!["openai", "api", "key"]);
        assert!(password_name("MAIL_PASSWORD"));
        assert!(
            placeholder("${OPENAI_API_KEY}") && placeholder("your-key-here") && !placeholder("abcd1234efgh")
        );
        assert_eq!(masked("0123456789abcdef"), "••••cdef");
        assert_eq!(masked("short"), "••••");
    }

    #[test]
    fn markdown_gives_items_without_headings_code_or_secrets() {
        let text = "---\nname: x\n---\n# About me\n\n- Prefers tea over coffee\n- Lives in Lyon\n  since 2019\n\
                    \nWorks as a nurse,\nnights mostly.\n\n```\ncode\n```\n| a | b |\n\n\
                    - api_key = sk-abcdefghijklmnop1234\n";
        let (items, withheld) = markdown_items(text);
        assert_eq!(
            items,
            vec![
                "Prefers tea over coffee",
                "Lives in Lyon since 2019",
                "Works as a nurse, nights mostly."
            ]
        );
        assert_eq!(withheld, 1);
        let (fm, body) = front_matter("---\nname: tea\ntype: user\n---\nLikes tea\n");
        assert_eq!(fm["type"], "user");
        assert_eq!(body, "Likes tea\n");
    }

    #[test]
    fn env_and_yaml_lines() {
        let env = "# keys\nexport OPENROUTER_API_KEY=\"abc def\"\nTELEGRAM_BOT_TOKEN=1:x # bot\nBAD LINE\n";
        assert_eq!(
            dotenv(env),
            vec![
                ("OPENROUTER_API_KEY".to_owned(), "abc def".to_owned()),
                ("TELEGRAM_BOT_TOKEN".to_owned(), "1:x".to_owned())
            ]
        );
        let yaml =
            "model:\n  default: \"anthropic/claude\"\n  api_key: 'abc'\n# api_key: no\nlist:\n  - name: x\n";
        assert_eq!(
            yaml_pairs(yaml),
            vec![
                ("default".to_owned(), "anthropic/claude".to_owned()),
                ("api_key".to_owned(), "abc".to_owned()),
                ("name".to_owned(), "x".to_owned())
            ]
        );
    }
}
