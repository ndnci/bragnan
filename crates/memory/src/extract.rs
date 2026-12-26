//! Text extractors: plain text, Markdown, HTML, email (RFC 5322), PDF, and Word, Excel and
//! PowerPoint files (see [`crate::office`]).
//!
//! Parsers of untrusted documents can crash or blow up; the worker runs [`extract`] in a separate
//! process with CPU, memory and time limits (see `bragnan-worker extract`). Inputs and outputs are
//! bounded here too.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::chunking::Format;

/// Largest document accepted for ingestion.
pub const MAX_INPUT_BYTES: usize = 25 * 1024 * 1024;
/// Largest extracted text kept (the rest is dropped and the source is marked truncated).
pub const MAX_TEXT_BYTES: usize = 8 * 1024 * 1024;

/// In the metadata of a document: how many of its pages have no text, or too little of it.
pub const SCANNED: &str = "pages_without_text";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Text,
    Markdown,
    Html,
    Email,
    Pdf,
    Docx,
    Xlsx,
    Pptx,
    /// A photo or a scan: a model that sees reads it (ADR-0160).
    Picture,
}

const DOCX: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml.document";
const XLSX: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet";
const PPTX: &str = "application/vnd.openxmlformats-officedocument.presentationml.presentation";

impl Kind {
    /// From a MIME type, or else from the file name's extension.
    pub fn detect(mime: &str, file_name: Option<&str>) -> Option<Kind> {
        let mime = mime.split(';').next().unwrap_or("").trim().to_ascii_lowercase();
        let by_mime = match mime.as_str() {
            "text/plain" => Some(Kind::Text),
            "text/markdown" | "text/x-markdown" => Some(Kind::Markdown),
            "text/html" | "application/xhtml+xml" => Some(Kind::Html),
            "message/rfc822" => Some(Kind::Email),
            "application/pdf" => Some(Kind::Pdf),
            DOCX => Some(Kind::Docx),
            XLSX => Some(Kind::Xlsx),
            PPTX => Some(Kind::Pptx),
            _ => None,
        };
        let ext = file_name
            .and_then(|n| n.rsplit_once('.'))
            .map(|(_, e)| e.to_ascii_lowercase());
        let by_ext = match ext.as_deref() {
            Some("txt" | "text" | "log" | "csv") => Some(Kind::Text),
            Some("md" | "markdown") => Some(Kind::Markdown),
            Some("html" | "htm" | "xhtml") => Some(Kind::Html),
            Some("eml") => Some(Kind::Email),
            Some("pdf") => Some(Kind::Pdf),
            Some("docx") => Some(Kind::Docx),
            Some("xlsx") => Some(Kind::Xlsx),
            Some("pptx") => Some(Kind::Pptx),
            _ => None,
        };
        // A precise extension beats a generic text/plain (e.g. notes.md sent as text/plain).
        match (by_mime, by_ext) {
            (Some(Kind::Text), Some(e)) => Some(e),
            (Some(m), _) => Some(m),
            (None, e) => e,
        }
    }

    /// [`Kind::detect`], and the pictures a model that sees may read. Asked for only where someone chose the
    /// file: the pictures of an archive or of a web page are not all read.
    pub fn detect_seen(mime: &str, file_name: Option<&str>) -> Option<Kind> {
        let picture = |m: &str| {
            matches!(
                m,
                "image/png" | "image/jpeg" | "image/jpg" | "image/webp" | "png" | "jpg" | "jpeg" | "webp"
            )
        };
        let kind = mime.split(';').next().unwrap_or("").trim().to_ascii_lowercase();
        let ext = file_name
            .and_then(|n| n.rsplit_once('.'))
            .map(|(_, e)| e.to_ascii_lowercase());
        Kind::detect(mime, file_name)
            .or_else(|| (picture(&kind) || ext.as_deref().is_some_and(picture)).then_some(Kind::Picture))
    }

    /// Whether what it says may be only in pictures: photographed paper.
    pub fn may_be_scanned(self) -> bool {
        matches!(self, Kind::Pdf | Kind::Picture)
    }

    pub fn mime(self) -> &'static str {
        match self {
            Kind::Text => "text/plain",
            Kind::Markdown => "text/markdown",
            Kind::Html => "text/html",
            Kind::Email => "message/rfc822",
            Kind::Pdf => "application/pdf",
            Kind::Docx => DOCX,
            Kind::Xlsx => XLSX,
            Kind::Pptx => PPTX,
            Kind::Picture => "image/jpeg",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Extracted {
    pub text: String,
    pub markdown: bool,
    pub title: Option<String>,
    pub metadata: Value,
}

impl Extracted {
    pub fn format(&self) -> Format {
        if self.markdown {
            Format::Markdown
        } else {
            Format::Plain
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
pub enum ExtractError {
    #[error("the document is larger than the limit")]
    TooLarge,
    #[error("the document contains no text")]
    Empty,
    #[error("the document could not be read: {0}")]
    Unreadable(String),
}

/// Decodes text: UTF-8 (with or without BOM), UTF-16 with BOM, otherwise lossy UTF-8.
pub fn decode_text(bytes: &[u8]) -> String {
    if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        return String::from_utf8_lossy(rest).into_owned();
    }
    let utf16 = |rest: &[u8], le: bool| {
        let units: Vec<u16> = rest
            .as_chunks::<2>()
            .0
            .iter()
            .map(|p| {
                if le {
                    u16::from_le_bytes(*p)
                } else {
                    u16::from_be_bytes(*p)
                }
            })
            .collect();
        String::from_utf16_lossy(&units)
    };
    if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        return utf16(rest, true);
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        return utf16(rest, false);
    }
    String::from_utf8_lossy(bytes).into_owned()
}

/// Unix newlines, no control characters except tab and newline, at most three blank lines in a
/// row, bounded size.
pub fn clean(text: &str) -> (String, bool) {
    let mut out = String::with_capacity(text.len().min(MAX_TEXT_BYTES));
    let mut newlines = 0;
    let mut truncated = false;
    for c in text.replace("\r\n", "\n").replace('\r', "\n").chars() {
        if c == '\n' {
            newlines += 1;
            if newlines > 3 {
                continue;
            }
        } else if c.is_control() && c != '\t' {
            continue;
        } else {
            newlines = 0;
        }
        if out.len() + c.len_utf8() > MAX_TEXT_BYTES {
            truncated = true;
            break;
        }
        out.push(c);
    }
    (out.trim().to_string(), truncated)
}

fn html_title(html: &str) -> Option<String> {
    let lower = html.to_ascii_lowercase();
    let start = lower.find("<title")?;
    let open_end = start + lower[start..].find('>')? + 1;
    let end = open_end + lower[open_end..].find("</title")?;
    let title = html
        .get(open_end..end)?
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    (!title.is_empty()).then(|| title.chars().take(300).collect())
}

fn html_to_text(html: &[u8]) -> Result<String, ExtractError> {
    html2text::config::plain()
        .link_footnotes(false)
        .string_from_read(html, 100_000)
        .map_err(|e| ExtractError::Unreadable(e.to_string()))
}

/// A piece of a page as Markdown: its emphasis, its lists, its links and its blocks of code.
pub fn html_markdown(html: &str) -> Result<String, ExtractError> {
    // The converter keeps the lines of a block of code, but not that it is one, and marks what is in
    // bold or in `code` inside of it. Each block waits outside while the rest is converted.
    let lower = html.to_ascii_lowercase();
    let mut marked = String::with_capacity(html.len());
    let mut blocks = Vec::new();
    let mut from = 0;
    while let Some(at) = lower[from..].find("<pre").map(|i| from + i) {
        let Some(end) = lower[at..].find("</pre>").map(|i| at + i) else {
            break;
        };
        marked.push_str(&html[from..at]);
        marked.push_str(&format!("<p>{}</p>", place_of(blocks.len())));
        blocks.push(fenced(&html[at..end])?);
        from = end + "</pre>".len();
    }
    marked.push_str(&html[from..]);
    let mut text = html_to_text(marked.as_bytes())?;
    for (i, block) in blocks.iter().enumerate() {
        text = text.replacen(&place_of(i), block, 1);
    }
    Ok(text)
}

/// Where a block of code goes back: private characters, which no page writes.
fn place_of(block: usize) -> String {
    format!("\u{e000}{block}\u{e001}")
}

/// A `<pre>` without its end, as a block of code in its language.
fn fenced(pre: &str) -> Result<String, ExtractError> {
    let mut code = String::with_capacity(pre.len());
    let mut language = "";
    let mut rest = pre;
    while let Some(at) = rest.find('<') {
        code.push_str(&rest[..at]);
        let Some(end) = rest[at..].find('>') else { break };
        let tag = &rest[at..at + end];
        if tag.to_ascii_lowercase().starts_with("<br") {
            code.push('\n');
        }
        if let Some((_, named)) = tag.split_once("language-") {
            let len = named
                .find(|c: char| !c.is_ascii_alphanumeric() && !"+-#_".contains(c))
                .unwrap_or(named.len());
            language = &named[..len];
        }
        rest = &rest[at + end + 1..];
    }
    code.push_str(rest);
    // Its characters are still written as a page writes them (`&lt;`).
    let code = html_to_text(format!("<pre>{code}</pre>").as_bytes())?;
    let fence = if code.contains("```") { "`````" } else { "```" };
    Ok(format!(
        "{fence}{language}\n{}\n{fence}\n",
        code.trim_matches('\n')
    ))
}

pub fn extract(kind: Kind, bytes: &[u8]) -> Result<Extracted, ExtractError> {
    if bytes.len() > MAX_INPUT_BYTES {
        return Err(ExtractError::TooLarge);
    }
    let (raw, markdown, title, metadata) = match kind {
        Kind::Text => (decode_text(bytes), false, None, json!({})),
        Kind::Markdown => {
            let text = decode_text(bytes);
            let title = text
                .lines()
                .find_map(|l| l.strip_prefix("# ").map(|t| t.trim().to_string()));
            (text, true, title, json!({}))
        }
        Kind::Html => {
            let source = decode_text(bytes);
            let title = html_title(&source);
            (html_to_text(source.as_bytes())?, true, title, json!({}))
        }
        Kind::Email => email(bytes)?,
        Kind::Pdf => {
            let pages = crate::pages::texts(bytes)?;
            // Pages whose text is not in the file, or little of it: they may be photographs of paper.
            let scanned = pages
                .iter()
                .filter(|p| p.as_deref().is_none_or(crate::pages::sparse))
                .count();
            let mut metadata = json!({ "pages": pages.len() });
            if scanned > 0 {
                metadata[SCANNED] = json!(scanned);
            }
            let text: Vec<String> = pages.into_iter().flatten().collect();
            (text.join("\n\n"), false, None, metadata)
        }
        Kind::Picture => return Err(ExtractError::Empty),
        Kind::Docx => {
            let (text, title) = crate::office::docx(bytes)?;
            (text, true, title, json!({ "format": "docx" }))
        }
        Kind::Pptx => {
            let (text, title) = crate::office::pptx(bytes)?;
            (text, true, title, json!({ "format": "pptx" }))
        }
        Kind::Xlsx => (
            crate::office::xlsx(bytes)?,
            true,
            None,
            json!({ "format": "xlsx" }),
        ),
    };
    // What nobody sees in a file is not given to the assistant either (ADR-0196).
    let (text, truncated) = clean(&bragnan_core::hidden::seen(&raw).text);
    if text.is_empty() {
        return Err(ExtractError::Empty);
    }
    let mut metadata = metadata;
    if truncated {
        metadata["truncated"] = json!(true);
    }
    Ok(Extracted {
        text,
        markdown,
        title,
        metadata,
    })
}

type Parts = (String, bool, Option<String>, Value);

fn email(bytes: &[u8]) -> Result<Parts, ExtractError> {
    let msg = mail_parser::MessageParser::default()
        .parse(bytes)
        .ok_or_else(|| ExtractError::Unreadable("not an email message".into()))?;
    let subject = msg.subject().map(str::to_string);
    let from = msg
        .from()
        .and_then(|a| a.first())
        .map(|a| match (a.name(), a.address()) {
            (Some(n), Some(e)) => format!("{n} <{e}>"),
            (Some(n), None) => n.to_string(),
            (None, Some(e)) => e.to_string(),
            (None, None) => String::new(),
        });
    let to: Vec<String> = msg
        .to()
        .map(|a| {
            a.mailboxes()
                .filter_map(|x| x.address().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    let date = msg.date().map(|d| d.to_rfc3339());
    let body = match msg.body_text(0) {
        Some(t) => t.into_owned(),
        None => match msg.body_html(0) {
            Some(h) => html_to_text(h.as_bytes())?,
            None => String::new(),
        },
    };
    let mut head = String::new();
    if let Some(s) = &subject {
        head.push_str(&format!("Subject: {s}\n"));
    }
    if let Some(f) = &from {
        head.push_str(&format!("From: {f}\n"));
    }
    if let Some(d) = &date {
        head.push_str(&format!("Date: {d}\n"));
    }
    let attachments: Vec<String> = msg
        .attachments()
        .filter_map(|a| a.attachment_name().map(str::to_string))
        .take(50)
        .collect();
    Ok((
        format!("{head}\n{body}"),
        false,
        subject.clone(),
        json!({ "subject": subject, "from": from, "to": to, "date": date, "attachments": attachments }),
    ))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;

    #[test]
    fn detects_kinds_from_mime_and_extension() {
        assert_eq!(Kind::detect("text/plain", Some("notes.md")), Some(Kind::Markdown));
        assert_eq!(Kind::detect("application/pdf", None), Some(Kind::Pdf));
        assert_eq!(
            Kind::detect("application/octet-stream", Some("mail.EML")),
            Some(Kind::Email)
        );
        assert_eq!(Kind::detect("image/png", Some("a.png")), None);
        assert_eq!(Kind::detect_seen("image/png", Some("a.png")), Some(Kind::Picture));
        assert_eq!(Kind::detect_seen("", Some("Receipt.JPG")), Some(Kind::Picture));
        assert_eq!(Kind::detect_seen("application/pdf", None), Some(Kind::Pdf));
        assert_eq!(Kind::detect_seen("video/mp4", Some("a.mp4")), None);
        assert_eq!(
            Kind::detect("application/octet-stream", Some("Handbook.DOCX")),
            Some(Kind::Docx)
        );
        assert_eq!(Kind::detect(XLSX, None), Some(Kind::Xlsx));
        assert_eq!(Kind::detect("", Some("deck.pptx")), Some(Kind::Pptx));
        // Legacy binary formats are not read.
        assert_eq!(Kind::detect("application/msword", Some("old.doc")), None);
    }

    #[test]
    fn decodes_boms_and_cleans_controls() {
        assert_eq!(decode_text(&[0xEF, 0xBB, 0xBF, b'h', b'i']), "hi");
        let utf16: Vec<u8> = [0xFF, 0xFE]
            .into_iter()
            .chain("é!".encode_utf16().flat_map(u16::to_le_bytes))
            .collect();
        assert_eq!(decode_text(&utf16), "é!");
        let (text, truncated) = clean("a\r\nb\u{0}c\n\n\n\n\n\nd");
        assert_eq!(text, "a\nbc\n\n\nd");
        assert!(!truncated);
    }

    #[test]
    fn html_keeps_text_and_title_but_not_scripts() {
        let html = b"<html><head><title> My  page </title><script>alert(1)</script></head>\
                     <body><h1>Hello</h1><p>World <b>bold</b></p></body></html>";
        let out = extract(Kind::Html, html).unwrap();
        assert_eq!(out.title.as_deref(), Some("My page"));
        assert!(out.text.contains("Hello"));
        assert!(out.text.contains("World"));
        assert!(!out.text.contains("alert"));
    }

    #[test]
    fn email_headers_and_body() {
        let raw = b"From: Anna <anna@example.org>\r\nTo: me@example.org\r\nSubject: Dinner\r\n\
                    Date: Tue, 1 Dec 2026 10:00:00 +0000\r\n\r\nSee you at 8.\r\n";
        let out = extract(Kind::Email, raw).unwrap();
        assert_eq!(out.title.as_deref(), Some("Dinner"));
        assert!(
            out.text
                .starts_with("Subject: Dinner\nFrom: Anna <anna@example.org>")
        );
        assert!(out.text.contains("See you at 8."));
        assert_eq!(out.metadata["to"][0], "me@example.org");
    }

    #[test]
    fn a_piece_of_a_page_keeps_its_shape() {
        let md = html_markdown(
            "<p>Use <b>this</b>:</p><pre><code class=\"language-rust\">if a &lt; 1 {<br>  <b>b</b>()\n}</code></pre>\
             <ul><li>one</li></ul><PRE>two</PRE>",
        )
        .unwrap();
        assert!(md.contains("**this**"), "{md}");
        assert!(md.contains("```rust\nif a < 1 {\n  b()\n}\n```\n"), "{md}");
        assert!(md.contains("* one"), "{md}");
        assert!(md.contains("```\ntwo\n```"), "{md}");
    }

    #[test]
    fn empty_and_oversized_inputs_are_refused() {
        assert_eq!(extract(Kind::Text, b"  \n "), Err(ExtractError::Empty));
        assert_eq!(
            extract(Kind::Text, &vec![b'a'; MAX_INPUT_BYTES + 1]),
            Err(ExtractError::TooLarge)
        );
        assert!(matches!(
            extract(Kind::Pdf, b"not a pdf"),
            Err(ExtractError::Unreadable(_))
        ));
    }
}
