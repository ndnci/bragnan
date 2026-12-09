//! Turning raw messages into what the agent and the interface show.

use mail_parser::{Message as Parsed, MessageParser};
use serde::Serialize;

/// Longest body text given back for one message.
pub const MAX_TEXT: usize = 20_000;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Summary {
    pub folder: String,
    pub uid: u32,
    pub from: String,
    pub to: Vec<String>,
    pub subject: String,
    /// RFC 3339.
    pub date: Option<String>,
    pub message_id: Option<String>,
    pub seen: bool,
    pub size: Option<u32>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Attachment {
    pub name: String,
    pub content_type: String,
    pub size: usize,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Message {
    pub from: String,
    /// The bare address of the first sender, lowercase.
    pub from_address: Option<String>,
    pub to: Vec<String>,
    pub cc: Vec<String>,
    pub reply_to: Option<String>,
    pub subject: String,
    pub date: Option<String>,
    pub message_id: Option<String>,
    pub references: Vec<String>,
    /// Plain text (HTML converted), at most [`MAX_TEXT`] characters.
    pub text: String,
    pub truncated: bool,
    pub attachments: Vec<Attachment>,
}

fn parsed(raw: &[u8]) -> Option<Parsed<'_>> {
    MessageParser::default().parse(raw)
}

fn display(list: Option<mail_parser::AddressList<'_>>) -> Vec<String> {
    list.map(|a| {
        a.mailboxes()
            .filter_map(|m| match (m.name(), m.address()) {
                (Some(n), Some(e)) => Some(format!("{n} <{e}>")),
                (None, Some(e)) => Some(e.to_owned()),
                _ => None,
            })
            .take(50)
            .collect()
    })
    .unwrap_or_default()
}

/// A search result from the header fields the search fetched.
pub fn summary(folder: &str, uid: u32, header: &[u8], seen: bool, size: Option<u32>) -> Option<Summary> {
    // A header block alone parses as a message with an empty body.
    let mut raw = header.to_vec();
    raw.extend_from_slice(b"\r\n");
    let m = parsed(&raw)?;
    Some(Summary {
        folder: folder.to_owned(),
        uid,
        from: display(m.from()).into_iter().next().unwrap_or_default(),
        to: display(m.to()),
        subject: m.subject().unwrap_or_default().chars().take(300).collect(),
        date: m.date().map(|d| d.to_rfc3339()),
        message_id: m.message_id().map(str::to_owned),
        seen,
        size,
    })
}

/// The values of a header, topmost first, unfolded, for every occurrence.
pub fn header_values(raw: &[u8], name: &str) -> Vec<String> {
    let Some(m) = parsed(raw) else {
        return Vec::new();
    };
    m.headers()
        .all(name)
        .map(|h| {
            String::from_utf8_lossy(h.raw_value())
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
        })
        .collect()
}

fn html_text(html: &str) -> String {
    // Tags out, entities for the common characters; good enough to read a message.
    let mut out = String::with_capacity(html.len() / 2);
    let mut in_tag = false;
    let mut skip_until: Option<&str> = None;
    let lower = html.to_ascii_lowercase();
    let mut i = 0;
    let bytes = html.as_bytes();
    while i < bytes.len() {
        if let Some(end) = skip_until {
            if lower[i..].starts_with(end) {
                i += end.len();
                skip_until = None;
            } else {
                i += 1;
            }
            continue;
        }
        if !in_tag && lower[i..].starts_with("<script") {
            skip_until = Some("</script>");
            continue;
        }
        if !in_tag && lower[i..].starts_with("<style") {
            skip_until = Some("</style>");
            continue;
        }
        match bytes[i] {
            b'<' => {
                in_tag = true;
                if lower[i..].starts_with("<br")
                    || lower[i..].starts_with("<p")
                    || lower[i..].starts_with("</p")
                    || lower[i..].starts_with("<div")
                    || lower[i..].starts_with("<li")
                {
                    out.push('\n');
                }
            }
            b'>' => in_tag = false,
            _ if !in_tag => {
                let ch = html[i..].chars().next().unwrap_or(' ');
                out.push(ch);
                i += ch.len_utf8();
                continue;
            }
            _ => {}
        }
        i += 1;
    }
    out.replace("&nbsp;", " ")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&amp;", "&")
}

/// The whole message: headers, text and the list of attachments (their content is not read).
pub fn message(raw: &[u8]) -> Option<Message> {
    let m = parsed(raw)?;
    let text = match m.body_text(0) {
        Some(t) => t.into_owned(),
        None => m.body_html(0).map(|h| html_text(&h)).unwrap_or_default(),
    };
    let truncated = text.chars().count() > MAX_TEXT;
    let text: String = text.chars().take(MAX_TEXT).collect();
    let from_address = m
        .from()
        .and_then(|a| a.first())
        .and_then(|a| a.address().map(str::to_ascii_lowercase));
    Some(Message {
        from: display(m.from()).into_iter().next().unwrap_or_default(),
        from_address,
        to: display(m.to()),
        cc: display(m.cc()),
        reply_to: display(m.reply_to()).into_iter().next(),
        subject: m.subject().unwrap_or_default().chars().take(300).collect(),
        date: m.date().map(|d| d.to_rfc3339()),
        message_id: m.message_id().map(str::to_owned),
        references: m
            .references()
            .map(|r| {
                (0..r.len().min(50))
                    .filter_map(|i| r.get(i).map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default(),
        text,
        truncated,
        attachments: m
            .attachments()
            .take(50)
            .map(|a| Attachment {
                name: a
                    .attachment_name()
                    .unwrap_or("attachment")
                    .chars()
                    .take(200)
                    .collect(),
                content_type: a
                    .content_type()
                    .map(|c| match c.subtype() {
                        Some(s) => format!("{}/{s}", c.ctype()),
                        None => c.ctype().to_owned(),
                    })
                    .unwrap_or_else(|| "application/octet-stream".into()),
                size: a.raw_body().len(),
            })
            .collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const RAW: &[u8] = b"From: Ada <ADA@example.org>\r\nTo: Bob <bob@example.net>\r\nSubject: Lunch\r\n\
Message-ID: <m1@example.org>\r\nAuthentication-Results: mx.example.net;\r\n dkim=pass header.d=example.org\r\n\
Date: Mon, 7 Dec 2026 10:00:00 +0000\r\nMIME-Version: 1.0\r\nContent-Type: text/html; charset=utf-8\r\n\r\n\
<html><style>p{}</style><p>Noon &amp; <b>the usual place</b>?</p><script>alert(1)</script></html>\r\n";

    #[test]
    fn messages_are_read_with_html_turned_into_text() {
        let m = message(RAW).unwrap_or_else(|| panic!("parse"));
        assert_eq!(m.from, "Ada <ADA@example.org>");
        assert_eq!(m.from_address.as_deref(), Some("ada@example.org"));
        assert_eq!(m.subject, "Lunch");
        assert!(m.text.contains("Noon & the usual place?"), "{}", m.text);
        assert!(!m.text.contains("alert") && !m.text.contains("p{}"));
        assert_eq!(
            header_values(RAW, "Authentication-Results"),
            vec!["mx.example.net; dkim=pass header.d=example.org"]
        );
    }
}
