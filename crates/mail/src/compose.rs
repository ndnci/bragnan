//! Messages written by the agent or the person: checked, then built as RFC 5322.

use bragnan_core::error::Error;
use lettre::Message;
use lettre::message::{Mailbox, header::ContentType};

/// Recipients of one message (To and Cc together).
pub const MAX_RECIPIENTS: usize = 20;
pub const MAX_SUBJECT: usize = 300;
pub const MAX_BODY: usize = 100_000;

#[derive(Debug, Clone, Default)]
pub struct Outgoing {
    pub to: Vec<String>,
    pub cc: Vec<String>,
    pub subject: String,
    /// Plain text.
    pub body: String,
    /// The message being answered (its Message-ID), to keep the thread together.
    pub in_reply_to: Option<String>,
    pub references: Vec<String>,
    /// Set by the caller to recognise the message later (`<…@…>`); generated when absent.
    pub message_id: Option<String>,
    /// Extra `X-Bragnan-Key` header, to find a draft again after a crash.
    pub key: Option<String>,
}

/// The `X-Bragnan-Key` header that marks drafts written by the agent.
#[derive(Clone)]
pub struct KeyHeader(String);

impl lettre::message::header::Header for KeyHeader {
    fn name() -> lettre::message::header::HeaderName {
        lettre::message::header::HeaderName::new_from_ascii_str("X-Bragnan-Key")
    }
    fn parse(s: &str) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        Ok(Self(s.to_owned()))
    }
    fn display(&self) -> lettre::message::header::HeaderValue {
        lettre::message::header::HeaderValue::new(Self::name(), self.0.clone())
    }
}

/// A Message-ID derived from a stable key (the call's idempotency key) and the sender's domain.
pub fn stable_message_id(key: &str, from: &str) -> String {
    use sha2::Digest;
    let digest = sha2::Sha256::digest(key.as_bytes());
    let hex: String = digest.iter().take(16).map(|b| format!("{b:02x}")).collect();
    let domain = from.rsplit_once('@').map(|(_, d)| d).unwrap_or("bragnan.invalid");
    format!("<{hex}.bragnan@{domain}>")
}

fn mailbox(field: &str, s: &str) -> Result<Mailbox, Error> {
    let s = s.trim();
    if s.contains(['\r', '\n']) {
        return Err(Error::field(field, "invalid"));
    }
    s.parse::<Mailbox>().map_err(|_| Error::field(field, "invalid"))
}

fn message_id(field: &str, s: &str) -> Result<String, Error> {
    let s = s.trim();
    let ok = s.len() <= 250
        && s.starts_with('<')
        && s.ends_with('>')
        && s.contains('@')
        && !s.contains(['\r', '\n', ' ']);
    if ok {
        Ok(s.to_owned())
    } else {
        Err(Error::field(field, "invalid"))
    }
}

/// Builds the message from `from` (the account's address and display name).
pub fn build(from: &str, name: Option<&str>, out: &Outgoing) -> Result<Message, Error> {
    if out.to.is_empty() {
        return Err(Error::field("to", "required"));
    }
    if out.to.len() + out.cc.len() > MAX_RECIPIENTS {
        return Err(Error::field("to", "too_many"));
    }
    let subject = out.subject.trim();
    if subject.contains(['\r', '\n']) || subject.chars().count() > MAX_SUBJECT {
        return Err(Error::field("subject", "invalid"));
    }
    if out.body.chars().count() > MAX_BODY {
        return Err(Error::field("body", "too_long"));
    }
    let sender = match name.map(str::trim).filter(|n| !n.is_empty()) {
        Some(n) => Mailbox::new(
            Some(n.to_owned()),
            from.parse().map_err(|_| Error::field("from", "invalid"))?,
        ),
        None => mailbox("from", from)?,
    };
    let mut b = Message::builder().from(sender).subject(subject);
    for t in &out.to {
        b = b.to(mailbox("to", t)?);
    }
    for c in &out.cc {
        b = b.cc(mailbox("cc", c)?);
    }
    if let Some(id) = &out.in_reply_to {
        b = b.in_reply_to(message_id("in_reply_to", id)?);
    }
    if !out.references.is_empty() {
        let refs = out
            .references
            .iter()
            .take(20)
            .map(|r| message_id("references", r))
            .collect::<Result<Vec<_>, _>>()?;
        b = b.references(refs.join(" "));
    }
    if let Some(id) = &out.message_id {
        b = b.message_id(Some(message_id("message_id", id)?));
    }
    if let Some(k) = &out.key {
        if !k
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, ':' | '-' | '_'))
            || k.len() > 200
        {
            return Err(Error::field("key", "invalid"));
        }
        b = b.header(KeyHeader(k.clone()));
    }
    b.header(ContentType::TEXT_PLAIN)
        .body(out.body.clone())
        .map_err(|_| Error::field("body", "invalid"))
}

/// Every address the message goes to, lowercase (for approvals and the activity log).
pub fn recipients(out: &Outgoing) -> Vec<String> {
    out.to
        .iter()
        .chain(&out.cc)
        .filter_map(|a| a.trim().parse::<Mailbox>().ok())
        .map(|m| m.email.to_string().to_ascii_lowercase())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_are_checked_before_they_are_built() {
        let ok = Outgoing {
            to: vec!["Bob <bob@example.net>".into()],
            subject: "Lunch".into(),
            body: "Noon?".into(),
            in_reply_to: Some("<m1@example.org>".into()),
            ..Default::default()
        };
        let m = build("ada@example.org", Some("Ada"), &ok).unwrap_or_else(|e| panic!("{e:?}"));
        let raw = String::from_utf8(m.formatted()).unwrap_or_default();
        assert!(raw.contains("From: Ada <ada@example.org>"));
        assert!(raw.contains("In-Reply-To: <m1@example.org>"));
        assert_eq!(recipients(&ok), vec!["bob@example.net"]);
        for bad in [
            Outgoing {
                to: vec![],
                ..ok.clone()
            },
            Outgoing {
                to: vec!["not an address".into()],
                ..ok.clone()
            },
            Outgoing {
                subject: "a\r\nBcc: eve@example.com".into(),
                ..ok.clone()
            },
            Outgoing {
                to: vec!["bob@example.net\r\nBcc: eve@example.com".into()],
                ..ok.clone()
            },
            Outgoing {
                in_reply_to: Some("no-brackets".into()),
                ..ok.clone()
            },
            Outgoing {
                to: vec!["a@example.net".into(); 21],
                ..ok.clone()
            },
        ] {
            assert!(build("ada@example.org", None, &bad).is_err(), "{bad:?}");
        }
    }
}
