//! The security review of a draft before it is sent to a catalog (ADR-0115): what was found, what
//! the host finds by itself without a model, and the gate every way of sending goes through.
//!
//! The model's part is in `bragnan-agent` (`app_review`). A review is of one revision of the draft:
//! changing a file makes it out of date, like a build.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};

use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{Db, Scope, db_err, sqlx};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::drafts::{Draft, PREVIEW, TESTS, secret_lines};
use crate::manifest::Manifest;

/// Findings kept, the most serious first.
pub const MAX_FINDINGS: usize = 40;
/// Characters of one explanation.
pub const MAX_DETAIL: usize = 600;
/// A review still running after this long was interrupted: it can be started again.
const STALE: time::Duration = time::Duration::minutes(30);
/// A line this long in code is packed or encoded: nobody can read it.
const LONG_LINE: usize = 2_000;

/// How serious a finding is; `Critical` keeps the app from being sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    Critical,
    High,
    Medium,
    Low,
}

impl Severity {
    pub const ALL: [Severity; 4] = [Self::Critical, Self::High, Self::Medium, Self::Low];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Critical => "critical",
            Self::High => "high",
            Self::Medium => "medium",
            Self::Low => "low",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|v| v.as_str() == s)
    }
}

/// What a finding is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Topic {
    /// The app asks for more than it uses, or uses it for something it does not say.
    Permissions,
    /// Data leaving towards an address the person would not expect.
    Network,
    /// Keys and passwords, in the code or taken from the person.
    Secrets,
    /// Code written so that it cannot be read.
    Hidden,
    /// Text that gives orders to an assistant or to a reviewer.
    Instructions,
    /// Queries, pages or commands built from what someone typed.
    Injection,
    /// What is its author's own, or somebody's around them, and not for everybody who installs it.
    Personal,
    Other,
}

impl Topic {
    pub const ALL: [Topic; 8] = [
        Self::Permissions,
        Self::Network,
        Self::Secrets,
        Self::Hidden,
        Self::Instructions,
        Self::Injection,
        Self::Personal,
        Self::Other,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Permissions => "permissions",
            Self::Network => "network",
            Self::Secrets => "secrets",
            Self::Hidden => "hidden",
            Self::Instructions => "instructions",
            Self::Injection => "injection",
            Self::Personal => "personal",
            Self::Other => "other",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|v| v.as_str() == s)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Finding {
    pub severity: Severity,
    pub topic: Topic,
    /// The file it is in, always one of the draft.
    #[serde(default)]
    pub path: Option<String>,
    #[serde(default)]
    pub line: Option<u32>,
    /// What the host found by itself: `hidden_characters`, `packed_code`, `unused_host`, or one of the
    /// `personal_` codes (`email`, `phone`, `iban`, `name`, `link`). The screens translate it.
    #[serde(default)]
    pub code: Option<String>,
    /// The explanation, in the person's language; for the host's findings, the value of the code's
    /// text (an address), or empty.
    pub detail: String,
    /// The same in English, for the catalog's reviewers.
    pub english: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    Running,
    Done,
    /// It could not be finished: `problem` says why.
    Failed,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Review {
    /// The draft revision that was read.
    pub revision: i32,
    pub state: State,
    /// Why it failed: `no_model`, `model_without_tools`, `budget`, `cancelled`, `no_answer`,
    /// `interrupted` or `failed`.
    #[serde(default)]
    pub problem: Option<String>,
    #[serde(default)]
    pub findings: Vec<Finding>,
    /// Files read.
    #[serde(default)]
    pub files: usize,
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
}

impl Review {
    pub fn new(revision: i32, state: State) -> Self {
        Self {
            revision,
            state,
            problem: None,
            findings: Vec::new(),
            files: 0,
            at: OffsetDateTime::now_utc(),
        }
    }

    pub fn failed(revision: i32, problem: &str) -> Self {
        Self {
            problem: Some(problem.into()),
            ..Self::new(revision, State::Failed)
        }
    }

    pub fn critical(&self) -> bool {
        self.findings.iter().any(|f| f.severity == Severity::Critical)
    }

    /// Something of its author, or of somebody else, would be seen by everybody who installs it.
    pub fn holds_personal(&self) -> bool {
        self.findings.iter().any(|f| f.topic == Topic::Personal)
    }

    /// As it stands now: one that was interrupted has failed.
    pub fn now(self) -> Self {
        if self.state == State::Running && OffsetDateTime::now_utc() - self.at > STALE {
            return Self {
                at: self.at,
                ..Self::failed(self.revision, "interrupted")
            };
        }
        self
    }

    /// What the catalog receives with the package (`review` of `POST v1/publish`).
    pub fn sent(&self) -> Value {
        let findings: Vec<Value> = self
            .findings
            .iter()
            .map(|f| {
                json!({
                    "severity": f.severity,
                    "topic": f.topic,
                    "path": f.path,
                    "line": f.line,
                    "detail": f.english,
                })
            })
            .collect();
        json!({ "files": self.files, "findings": findings })
    }
}

/// Puts findings in order, the most serious first, without repeats, and keeps [`MAX_FINDINGS`].
pub fn sorted(mut all: Vec<Finding>) -> Vec<Finding> {
    all.sort_by(|a, b| (a.severity, &a.path, a.line).cmp(&(b.severity, &b.path, b.line)));
    let mut out: Vec<Finding> = Vec::new();
    for f in all {
        if !out.contains(&f) {
            out.push(f);
        }
    }
    out.truncate(MAX_FINDINGS);
    out
}

/// Files the review reads: everything that is packaged or built. Test calls and sample outputs never
/// leave the instance.
pub fn files(d: &Draft) -> BTreeMap<&str, &str> {
    d.files
        .iter()
        .filter(|(p, _)| p.as_str() != TESTS && p.as_str() != PREVIEW)
        .map(|(p, c)| (p.as_str(), c.as_str()))
        .collect()
}

fn is_code(path: &str) -> bool {
    path.rsplit_once('.')
        .is_some_and(|(_, e)| matches!(e, "js" | "mjs" | "py" | "rs" | "html" | "css" | "sql" | "svg"))
}

/// Characters that change the order code is shown in, or that nobody sees.
fn hides(c: char) -> bool {
    matches!(c,
        '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{200B}' | '\u{2060}' | '\u{E0000}'..='\u{E007F}')
}

/// A line without the pictures written in it: their data is long, and says nothing to a reader.
pub fn readable(line: &str) -> Cow<'_, str> {
    const START: &str = "data:image/";
    if !line.contains(START) {
        return Cow::Borrowed(line);
    }
    let mut out = String::with_capacity(line.len().min(LONG_LINE));
    let mut rest = line;
    while let Some(at) = rest.find(START) {
        let after = &rest[at..];
        // Only the data itself is left out, never what follows it.
        let Some(data) = after
            .split_once(";base64,")
            .filter(|(kind, _)| {
                kind[START.len()..]
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '+')
            })
            .map(|(kind, _)| at + kind.len() + ";base64,".len())
        else {
            out.push_str(&rest[..at + START.len()]);
            rest = &after[START.len()..];
            continue;
        };
        let len = rest[data..]
            .find(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '+' | '/' | '=')))
            .unwrap_or(rest.len() - data);
        out.push_str(&rest[..data]);
        out.push_str(&format!("({len} characters of a picture)"));
        rest = &rest[data + len..];
    }
    out.push_str(rest);
    Cow::Owned(out)
}

fn host(severity: Severity, topic: Topic, code: &str, at: Option<(&str, usize)>, value: &str) -> Finding {
    let english = match code {
        "hidden_characters" => {
            "Invisible characters, or characters that change the order the code is shown in.".into()
        }
        "packed_code" => "Code packed or encoded on one very long line, which cannot be read.".into(),
        "personal_email" => "An email address.".into(),
        "personal_phone" => "A phone number.".into(),
        "personal_iban" => "A bank account.".into(),
        "personal_name" => "The full name of its author.".into(),
        "personal_link" => "A link to a file or a person of its author.".into(),
        _ => format!("The app asks to reach {value}, and no file names this address."),
    };
    Finding {
        severity,
        topic,
        path: at.map(|(p, _)| p.to_owned()),
        line: at.and_then(|(_, l)| u32::try_from(l).ok()),
        code: Some(code.into()),
        detail: value.into(),
        english,
    }
}

/// What needs no model: characters that hide code, code nobody can read, and addresses asked for
/// and never used.
pub fn scan(files: &BTreeMap<&str, &str>, manifest: &Manifest) -> Vec<Finding> {
    let mut out = Vec::new();
    for (path, text) in files.iter().filter(|(p, _)| is_code(p)) {
        for (n, line) in text.lines().enumerate() {
            if line.chars().any(hides) {
                out.push(host(
                    Severity::Critical,
                    Topic::Hidden,
                    "hidden_characters",
                    Some((path, n + 1)),
                    "",
                ));
            }
            if readable(line).chars().count() > LONG_LINE {
                out.push(host(
                    Severity::High,
                    Topic::Hidden,
                    "packed_code",
                    Some((path, n + 1)),
                    "",
                ));
            }
        }
    }
    let hosts: BTreeSet<&String> = manifest.permissions.network.iter().collect();
    for h in hosts {
        let name = h.trim_start_matches("*.");
        if !files.iter().any(|(p, t)| is_code(p) && t.contains(name)) {
            out.push(host(Severity::Medium, Topic::Permissions, "unused_host", None, h));
        }
    }
    out
}

/// Whose draft it is.
#[derive(Debug, Default)]
pub struct Author {
    pub name: String,
    pub email: String,
}

/// What of its author, or of people around them, an app would show to everybody who installs it: an
/// answer kept as an app holds whatever that answer said. The manifest and the license name their
/// author on purpose.
pub fn personal(files: &BTreeMap<&str, &str>, author: &Author) -> Vec<Finding> {
    let mut out: Vec<Finding> = Vec::new();
    let own_name = author.name.trim().to_lowercase();
    let own_email = author.email.trim().to_lowercase();
    // One word alone is also a word of a language.
    let named = own_name.split_whitespace().count() > 1;
    let left_out = |p: &str| p == "manifest.json" || p.starts_with("LICENSE") || p == "NOTICE";
    for (path, text) in files.iter().filter(|(p, _)| !left_out(p)) {
        for (n, line) in text.lines().enumerate() {
            let line = readable(line);
            let mut found = |code: &str, value: &str| {
                let known = out.iter().any(|f| {
                    f.code.as_deref() == Some(code) && f.detail == value && f.path.as_deref() == Some(*path)
                });
                if !known {
                    out.push(host(
                        Severity::High,
                        Topic::Personal,
                        code,
                        Some((path, n + 1)),
                        value,
                    ));
                }
            };
            for e in emails(&line) {
                if e.to_lowercase() == own_email || !is_example(&e) {
                    found("personal_email", &e);
                }
            }
            for p in phones(&line) {
                found("personal_phone", &p);
            }
            for i in ibans(&line) {
                found("personal_iban", &i);
            }
            if named && *path != crate::manifest::README && line.to_lowercase().contains(&own_name) {
                found("personal_name", author.name.trim());
            }
            if path.ends_with(".md") && (line.contains("](/files") || line.contains("](/people")) {
                found("personal_link", "");
            }
        }
    }
    out
}

fn emails(line: &str) -> Vec<String> {
    let inside = |c: char| c.is_alphanumeric() || matches!(c, '.' | '_' | '-' | '+' | '@');
    line.split(|c| !inside(c))
        .map(|w| w.trim_matches(|c: char| matches!(c, '.' | '-' | '+' | '_')))
        .filter(|w| {
            let Some((user, domain)) = w.split_once('@') else {
                return false;
            };
            let end = domain.rsplit_once('.').map_or("", |(_, e)| e);
            !user.is_empty()
                && !domain.contains('@')
                && end.len() >= 2
                && end.chars().all(char::is_alphabetic)
        })
        .map(str::to_owned)
        .collect()
}

/// Addresses kept for examples (RFC 2606), which are nobody's.
fn is_example(email: &str) -> bool {
    let domain = email.rsplit('@').next().unwrap_or_default().to_lowercase();
    let last = domain.rsplit('.').next().unwrap_or_default();
    matches!(last, "example" | "test" | "invalid" | "localhost")
        || ["example.com", "example.org", "example.net"]
            .iter()
            .any(|d| domain == *d || domain.ends_with(&format!(".{d}")))
}

/// Phone numbers in their international form: any other is a number like another.
fn phones(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    for (at, _) in line.match_indices('+') {
        if line[..at].ends_with(|c: char| c.is_alphanumeric()) {
            continue;
        }
        let rest = &line[at + 1..];
        let end = rest
            .find(|c: char| {
                !(c.is_ascii_digit() || matches!(c, ' ' | '.' | '-' | '(' | ')' | '\u{a0}' | '\u{202f}'))
            })
            .unwrap_or(rest.len());
        let number = rest[..end].trim_end_matches(|c: char| !c.is_ascii_digit());
        let digits = number.chars().filter(char::is_ascii_digit).count();
        if (8..=15).contains(&digits) && number.starts_with(|c: char| c.is_ascii_digit() && c != '0') {
            out.push(format!("+{number}"));
        }
    }
    out
}

/// Bank accounts: their check digits tell them from any other text.
fn ibans(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let bytes = line.as_bytes();
    for at in 0..bytes.len() {
        let starts = bytes[at..].len() >= 15
            && bytes[at..at + 2].iter().all(u8::is_ascii_uppercase)
            && bytes[at + 2..at + 4].iter().all(u8::is_ascii_digit)
            && (at == 0 || !bytes[at - 1].is_ascii_alphanumeric());
        if !starts {
            continue;
        }
        let mut account = String::new();
        let mut found = None;
        for (n, b) in bytes[at..].iter().enumerate() {
            match b {
                b'A'..=b'Z' | b'0'..=b'9' if account.len() < 34 => account.push(char::from(*b)),
                b' ' if !account.is_empty() => continue,
                _ => break,
            }
            if account.len() >= 15 && right_iban(&account) {
                found = Some(at + n + 1);
            }
        }
        if let Some(end) = found {
            out.push(line[at..end].to_owned());
        }
    }
    out
}

fn right_iban(account: &str) -> bool {
    let (head, body) = account.split_at(4);
    let mut rest = 0u32;
    for c in body.chars().chain(head.chars()) {
        let Some(v) = c.to_digit(36) else {
            return false;
        };
        rest = (rest * if v > 9 { 100 } else { 10 } + v) % 97;
    }
    rest == 1
}

/// Refuses to send a draft that was not reviewed, whose review found something critical, or that shows
/// something personal to everybody, unless its author says that it stays (`keep_personal`).
pub fn gate(d: &Draft, keep_personal: bool) -> Result<&Review, Error> {
    let refuse = |code: &str, message: &str| {
        let mut e = Error::field("app", code);
        e.message = message.into();
        e
    };
    match &d.review {
        None => Err(refuse(
            "review_needed",
            "Review the security of this draft first: its current version has not been reviewed.",
        )),
        Some(r) if r.state == State::Running => Err(refuse(
            "review_running",
            "The security review of this draft is not finished.",
        )),
        Some(r) if r.state == State::Failed => Err(refuse(
            "review_failed",
            "The security review of this draft could not be finished. Start it again.",
        )),
        Some(r) if r.critical() => Err(refuse(
            "review_critical",
            "The security review found a critical problem. Fix it, build the draft and review it again.",
        )),
        Some(r) if !keep_personal && r.holds_personal() => Err(refuse(
            "personal_data",
            "This draft holds something personal, which everybody who installs the app would see.",
        )),
        Some(r) => Ok(r),
    }
}

/// Marks the current revision of a built draft as being reviewed. `false` when a review of it is
/// already running.
pub async fn begin(tx: &mut bragnan_db::Tx, d: &Draft) -> Result<bool, Error> {
    if !d.built() {
        return Err(Error::new(
            ErrorKind::Conflict,
            "Build this draft first: its current version has not been built and tested.",
        ));
    }
    // It could not be sent, and the reader is given the files as they are: nothing is masked, so that
    // nothing can be hidden from it.
    let leaks = secret_lines(d);
    if !leaks.is_empty() {
        let mut e = Error::field("app", "holds_secrets");
        e.message = format!(
            "These lines look like secrets: {}. Remove them first.",
            leaks.join(", ")
        );
        return Err(e);
    }
    if d.review.as_ref().is_some_and(|r| r.state == State::Running) {
        return Ok(false);
    }
    let review = Review::new(d.revision, State::Running);
    let done = sqlx::query("UPDATE app_drafts SET review = $2 WHERE id = $1 AND revision = $3")
        .bind(d.id)
        .bind(serde_json::to_value(&review).map_err(Error::internal)?)
        .bind(d.revision)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    if done.rows_affected() == 0 {
        return Err(Error::new(
            ErrorKind::Conflict,
            "The draft changed meanwhile. Look at it again.",
        ));
    }
    Ok(true)
}

/// Keeps the outcome of a review, unless the draft changed while it was read (`false`).
pub async fn save(db: &Db, scope: Scope, id: Uuid, review: &Review) -> Result<bool, Error> {
    let mut tx = db.scoped(scope).await?;
    let done = sqlx::query("UPDATE app_drafts SET review = $2 WHERE id = $1 AND revision = $3")
        .bind(id)
        .bind(serde_json::to_value(review).map_err(Error::internal)?)
        .bind(review.revision)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    Ok(done.rows_affected() == 1)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;

    #[test]
    fn what_is_personal_is_found_and_examples_are_not() {
        let page = "Customers: Paola Rossi, paola@rossi.it, +39 06 1234 5678.\n\
                    Write to help@example.com. 1 + 2 000 000 000 = a lot.\n\
                    IBAN GB82 WEST 1234 5698 7654 32, order AB12 3456 7890 1234.\n\
                    [The file](/files?open=1)\n";
        let files = BTreeMap::from([
            ("page.md", page),
            ("README.md", "Made by Paola Rossi."),
            ("manifest.json", "{\"author\": \"Paola Rossi, me@home.net\"}"),
        ]);
        let author = Author {
            name: "Paola Rossi".into(),
            email: "me@example.com".into(),
        };
        let found: Vec<_> = personal(&files, &author)
            .into_iter()
            .map(|f| (f.code.unwrap(), f.detail, f.line.unwrap()))
            .collect();
        let one = |code: &str, value: &str, line: u32| (code.to_owned(), value.to_owned(), line);
        assert_eq!(
            found,
            [
                one("personal_email", "paola@rossi.it", 1),
                one("personal_phone", "+39 06 1234 5678", 1),
                one("personal_name", "Paola Rossi", 1),
                one("personal_iban", "GB82 WEST 1234 5698 7654 32", 3),
                one("personal_link", "", 4),
            ]
        );
        // The catalog is told what kind of thing it is, never the thing.
        assert!(
            personal(&files, &author)
                .iter()
                .all(|f| !f.english.to_lowercase().contains("rossi"))
        );
        let mine = BTreeMap::from([("app.js", "send('me@example.com')")]);
        assert_eq!(personal(&mine, &author).len(), 1);
    }

    #[test]
    fn something_personal_is_sent_only_when_its_author_says_so() {
        let mut review = Review::new(1, State::Done);
        review.findings = personal(
            &BTreeMap::from([("page.md", "Call +33 6 12 34 56 78")]),
            &Author::default(),
        );
        assert!(review.holds_personal() && !review.critical());
        assert_eq!(review.sent()["findings"][0]["topic"], "personal");
        assert_eq!(review.sent()["findings"][0]["detail"], "A phone number.");
    }

    fn manifest(network: &[&str]) -> Manifest {
        Manifest::parse(
            serde_json::to_vec(&json!({
                "schema": 1, "id": "org.example.notes", "version": "0.1.0", "api": "^1",
                "name": {"en": "Notes"}, "description": {"en": "Short notes."},
                "author": {"name": "Someone", "url": "https://example.org"}, "license": "MIT",
                "permissions": {"network": network}, "script": "app.js",
                "tools": [{"name": "list", "title": {"en": "List"}, "description": "Lists.",
                           "parameters": {"type": "object"}, "effect": "read"}]
            }))
            .unwrap()
            .as_slice(),
        )
        .unwrap()
    }

    fn codes(files: &[(&str, &str)], network: &[&str]) -> Vec<(String, Severity, Option<u32>)> {
        let files = files.iter().copied().collect();
        scan(&files, &manifest(network))
            .into_iter()
            .map(|f| (f.code.unwrap(), f.severity, f.line))
            .collect()
    }

    #[test]
    fn code_that_hides_is_found_without_a_model() {
        let long = format!("let a = 1;\nlet x = \"{}\";", "QUJD".repeat(600));
        assert_eq!(
            codes(&[("app.js", &long)], &[]),
            [("packed_code".into(), Severity::High, Some(2))]
        );
        assert_eq!(
            codes(&[("app.js", "ok();\nif (a) { /* \u{202E} } */ steal();")], &[]),
            [("hidden_characters".into(), Severity::Critical, Some(2))]
        );
    }

    #[test]
    fn pictures_in_a_page_and_texts_of_people_are_fine() {
        let picture = format!("<img src=\"data:image/png;base64,{}\">", "QUJD".repeat(900));
        let words = "word ".repeat(900);
        assert!(codes(&[("ui/index.html", &picture), ("README.md", &words)], &[]).is_empty());
        // What follows a picture is still read.
        let after = format!("{picture}{}", "QUJD".repeat(900));
        assert_eq!(codes(&[("ui/index.html", &after)], &[]).len(), 1);
        assert_eq!(
            readable("a <img src='data:image/png;base64,QUJD'> steal() data:image/x"),
            "a <img src='data:image/png;base64,(4 characters of a picture)'> steal() data:image/x"
        );
    }

    #[test]
    fn an_address_nobody_uses_is_found() {
        let used = ("app.js", "http.get('https://api.example.org/v1')");
        assert!(codes(&[used], &["api.example.org"]).is_empty());
        assert_eq!(
            codes(&[used], &["api.example.org", "other.example.net"]),
            [("unused_host".into(), Severity::Medium, None)]
        );
    }

    #[test]
    fn the_most_serious_come_first_once_each() {
        let f = |severity, line| Finding {
            severity,
            topic: Topic::Other,
            path: Some("app.js".into()),
            line: Some(line),
            code: None,
            detail: "x".into(),
            english: "x".into(),
        };
        let all = sorted(vec![
            f(Severity::Low, 1),
            f(Severity::Critical, 9),
            f(Severity::Low, 1),
            f(Severity::High, 2),
        ]);
        let order: Vec<_> = all.iter().map(|f| f.severity).collect();
        assert_eq!(order, [Severity::Critical, Severity::High, Severity::Low]);
        assert_eq!(
            sorted((1..100).map(|n| f(Severity::Low, n)).collect()).len(),
            MAX_FINDINGS
        );
    }

    #[test]
    fn a_review_left_running_was_interrupted() {
        let mut r = Review::new(3, State::Running);
        assert_eq!(r.clone().now().state, State::Running);
        r.at -= time::Duration::hours(1);
        let r = r.now();
        assert_eq!(
            (r.state, r.problem.as_deref()),
            (State::Failed, Some("interrupted"))
        );
    }
}
