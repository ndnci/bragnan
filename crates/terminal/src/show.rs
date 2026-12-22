//! What is printed: answers as text a terminal can read, lists in columns, and nothing that drives it.

use std::collections::HashMap;
use std::io::IsTerminal as _;
use std::sync::LazyLock;

use bragnan_views::{Shows, Words};
use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag, TagEnd};
use serde::Deserialize;

/// Without the characters that would move the cursor, change the title or write over what is there: what is
/// printed comes from models, web pages and file names.
pub fn clean(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_control() || matches!(c, '\n' | '\t'))
        // Marks that turn the direction of what follows: a name could be read as another.
        .filter(|c| !matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
        .collect()
}

/// On one line, cut to `most` characters.
pub fn short(text: &str, most: usize) -> String {
    let line = clean(text).split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() <= most {
        return line;
    }
    line.chars().take(most.saturating_sub(1)).chain(['…']).collect()
}

/// Colours and weights, only where someone reads them.
#[derive(Debug, Clone, Copy)]
pub struct Ink(pub bool);

impl Ink {
    pub fn here() -> Self {
        Self(std::io::stdout().is_terminal() && std::env::var_os("NO_COLOR").is_none())
    }

    fn with(self, code: &str, text: &str) -> String {
        if self.0 && !text.is_empty() {
            format!("\x1b[{code}m{text}\x1b[0m")
        } else {
            text.to_owned()
        }
    }

    pub fn bold(self, text: &str) -> String {
        self.with("1", text)
    }

    pub fn quiet(self, text: &str) -> String {
        self.with("2", text)
    }

    pub fn accent(self, text: &str) -> String {
        self.with("35", text)
    }

    pub fn warning(self, text: &str) -> String {
        self.with("33", text)
    }
}

/// The server's own words for views, in every language.
macro_rules! languages {
    ($($code:literal),*) => {
        &[$(($code, include_str!(concat!("../../notify/messages/", $code, ".json")))),*]
    };
}
const LANGUAGES: &[(&str, &str)] = languages!(
    "ar", "az", "da", "de", "en", "es", "fi", "fr", "hi", "hy", "it", "ja", "ka", "ko", "nb", "nl", "pt",
    "ru", "sv", "tr", "uk", "zh"
);

static WORDS: LazyLock<HashMap<&str, Words>> = LazyLock::new(|| {
    #[derive(Deserialize)]
    #[serde(bound(deserialize = "'de: 'static"))]
    struct Texts {
        views: Words,
    }
    // Part of the program, and read by a test in each language.
    LANGUAGES
        .iter()
        .filter_map(|(code, texts)| Some((*code, serde_json::from_str::<Texts>(texts).ok()?.views)))
        .collect()
});

/// An answer as Markdown without its views, its links to screens of the app made whole.
pub fn plain(markdown: &str, locale: &str, site: &str) -> String {
    let markdown = bragnan_core::app_links::absolute(markdown, site);
    match WORDS.get(locale).or_else(|| WORDS.get("en")) {
        Some(words) => bragnan_views::plain(&markdown, words, locale, Shows::default()).markdown,
        None => markdown,
    }
}

/// The answers its last question proposes, in the order they are numbered.
pub fn choices(markdown: &str, locale: &str) -> Vec<String> {
    let shows = Shows {
        buttons: true,
        ..Shows::default()
    };
    WORDS
        .get(locale)
        .or_else(|| WORDS.get("en"))
        .and_then(|words| bragnan_views::plain(markdown, words, locale, shows).choices)
        .map(|c| c.options)
        .unwrap_or_default()
}

/// An answer to read in a terminal.
pub fn answer(markdown: &str, locale: &str, site: &str, ink: Ink) -> String {
    let markdown = clean(&plain(markdown, locale, site));
    if ink.0 {
        page(&markdown, ink)
    } else {
        markdown.trim_end().to_owned() + "\n"
    }
}

/// Markdown with weights and colours instead of its marks.
fn page(markdown: &str, ink: Ink) -> String {
    let mut out = String::new();
    // What is being written, with the marks open around it.
    let mut line = String::new();
    let mut lists: Vec<Option<u64>> = Vec::new();
    let (mut strong, mut code, mut heading, mut quote) = (0u32, false, false, 0usize);
    let mut link = String::new();
    let mut table: Option<Vec<Vec<String>>> = None;
    let end = |line: &mut String, out: &mut String, quote: usize| {
        for l in std::mem::take(line).trim_end().split('\n') {
            out.push_str(&"│ ".repeat(quote));
            out.push_str(l);
            out.push('\n');
        }
    };
    for event in Parser::new_ext(markdown, Options::ENABLE_TABLES | Options::ENABLE_TASKLISTS) {
        match event {
            Event::Start(Tag::Heading { .. }) => heading = true,
            Event::End(TagEnd::Heading(_)) => {
                heading = false;
                end(&mut line, &mut out, quote);
                out.push('\n');
            }
            Event::End(TagEnd::Paragraph) => {
                end(&mut line, &mut out, quote);
                if lists.is_empty() {
                    out.push('\n');
                }
            }
            Event::Start(Tag::BlockQuote(_)) => quote += 1,
            Event::End(TagEnd::BlockQuote(_)) => quote = quote.saturating_sub(1),
            Event::Start(Tag::List(from)) => {
                if !line.trim().is_empty() {
                    end(&mut line, &mut out, quote);
                }
                lists.push(from);
            }
            Event::End(TagEnd::List(_)) => {
                lists.pop();
                if lists.is_empty() {
                    out.push('\n');
                }
            }
            Event::Start(Tag::Item) => {
                line.push_str(&"  ".repeat(lists.len().saturating_sub(1)));
                match lists.last_mut() {
                    Some(Some(n)) => {
                        line.push_str(&format!("{n}. "));
                        *n += 1;
                    }
                    _ => line.push_str("• "),
                }
            }
            Event::End(TagEnd::Item) if !line.trim().is_empty() => end(&mut line, &mut out, quote),
            Event::TaskListMarker(done) => line.push_str(if done { "☑ " } else { "☐ " }),
            Event::Start(Tag::CodeBlock(kind)) => {
                code = true;
                if let CodeBlockKind::Fenced(lang) = kind
                    && !lang.is_empty()
                {
                    out.push_str(&ink.quiet(&format!("  {lang}\n")));
                }
            }
            Event::End(TagEnd::CodeBlock) => {
                code = false;
                out.push('\n');
            }
            Event::Start(Tag::Strong) => strong += 1,
            Event::End(TagEnd::Strong) => strong = strong.saturating_sub(1),
            Event::Start(Tag::Link { dest_url, .. }) => link = dest_url.into_string(),
            Event::End(TagEnd::Link) => {
                let to = std::mem::take(&mut link);
                if !line.contains(&to) {
                    line.push_str(&ink.quiet(&format!(" ({to})")));
                }
            }
            Event::Start(Tag::Table(_)) => table = Some(Vec::new()),
            Event::Start(Tag::TableHead | Tag::TableRow) => {
                if let Some(rows) = &mut table {
                    rows.push(Vec::new());
                }
            }
            Event::End(TagEnd::TableCell) => {
                if let Some(row) = table.as_mut().and_then(|t| t.last_mut()) {
                    row.push(std::mem::take(&mut line));
                }
            }
            Event::End(TagEnd::Table) => {
                out.push_str(&columns(&table.take().unwrap_or_default(), ink));
                out.push('\n');
            }
            Event::Text(text) if code => {
                for l in text.lines() {
                    out.push_str(&format!("    {l}\n"));
                }
            }
            // The cells of a table are measured before they are written.
            Event::Text(text) if table.is_some() => line.push_str(&text),
            Event::Text(text) if heading || strong > 0 => line.push_str(&ink.bold(&text)),
            Event::Text(text) => line.push_str(&text),
            Event::Code(text) if table.is_some() => line.push_str(&text),
            Event::Code(text) => line.push_str(&ink.accent(&text)),
            Event::SoftBreak => line.push(' '),
            Event::HardBreak => line.push('\n'),
            Event::Rule => out.push_str(&ink.quiet("────────\n\n")),
            Event::Html(text) | Event::InlineHtml(text) => line.push_str(&text),
            _ => {}
        }
    }
    if !line.trim().is_empty() {
        end(&mut line, &mut out, quote);
    }
    out.trim_end().to_owned() + "\n"
}

/// How many columns a text takes: two for the letters of East Asia and pictures.
fn wide(text: &str) -> usize {
    text.chars()
        .map(|c| match u32::from(c) {
            0x0300..=0x036f | 0x200b..=0x200f | 0xfe00..=0xfe0f => 0,
            0x1100..=0x115f | 0x2e80..=0xa4cf | 0xac00..=0xd7a3 | 0xf900..=0xfaff | 0xfe30..=0xfe6f => 2,
            0xff00..=0xff60 | 0xffe0..=0xffe6 | 0x1f300..=0x1faff | 0x20000..=0x3fffd => 2,
            _ => 1,
        })
        .sum()
}

/// Rows in columns, the first one as their titles.
pub fn columns(rows: &[Vec<String>], ink: Ink) -> String {
    let count = rows.iter().map(Vec::len).max().unwrap_or(0);
    let widths: Vec<usize> = (0..count)
        .map(|i| {
            rows.iter()
                .filter_map(|r| r.get(i))
                .map(|c| wide(c))
                .max()
                .unwrap_or(0)
        })
        .collect();
    let mut out = String::new();
    for (n, row) in rows.iter().enumerate() {
        let line: String = row
            .iter()
            .zip(&widths)
            .map(|(cell, w)| format!("{cell}{}  ", " ".repeat(w - wide(cell))))
            .collect();
        let line = line.trim_end();
        out.push_str(&if n == 0 { ink.bold(line) } else { line.to_owned() });
        out.push('\n');
    }
    out
}

/// A size as people read it.
pub fn size(bytes: i64) -> String {
    #[allow(clippy::cast_precision_loss)] // a size to read
    let mut n = bytes as f64;
    for unit in ["B", "KB", "MB", "GB"] {
        if n < 1024.0 {
            return if unit == "B" || n >= 10.0 {
                format!("{n:.0} {unit}")
            } else {
                format!("{n:.1} {unit}")
            };
        }
        n /= 1024.0;
    }
    format!("{n:.1} TB")
}

#[cfg(test)]
mod tests {
    // cspell:ignore titlec
    use super::*;

    #[test]
    fn nothing_printed_drives_the_terminal() {
        let bad = "a\x1b[2Jb\x07\x1b]0;title\x07\r\u{202e}c\nd";
        assert_eq!(clean(bad), "a[2Jb]0;titlec\nd");
        for ink in [Ink(false), Ink(true)] {
            let out = answer(
                &format!("```\n{bad}\n```\n[x](https://a.example/\x1b[31m)"),
                "en",
                "",
                ink,
            );
            assert!(
                !out.contains("\x1b[2J") && !out.contains("\x1b[31m") && !out.contains('\x07'),
                "{out:?}"
            );
        }
    }

    #[test]
    fn views_are_said_in_every_language() {
        assert_eq!(LANGUAGES.len(), bragnan_core::locale::codes().count());
        for code in bragnan_core::locale::codes() {
            assert!(WORDS.contains_key(code), "{code}");
        }
        let view = "```view:proscons\n{\"pros\": [\"Fast\"], \"cons\": [\"Dear\"]}\n```";
        let out = answer(view, "fr", "", Ink(false));
        assert!(out.contains("Fast") && !out.contains("view:"), "{out}");
    }

    #[test]
    fn an_answer_is_laid_out() {
        let text = "# Trip\n\nSee **now** [Files](/files).\n\n1. One\n2. Two\n   - in\n\n| A | Price |\n|---|---|\n| 日本 | 3 |\n| x | 12 |\n";
        let out = page(&plain(text, "en", "https://a.example"), Ink(true));
        assert!(out.contains("https://a.example/files"), "{out}");
        assert!(out.contains("1. One\n2. Two\n  • in\n"), "{out}");
        assert!(out.contains("日本  3\nx     12\n"), "{out}");
        assert!(!out.contains('#') && !out.contains("**"), "{out}");
    }

    #[test]
    fn sizes_and_lines_are_short() {
        assert_eq!(
            [size(12), size(2048), size(50 << 20)],
            ["12 B", "2.0 KB", "50 MB"]
        );
        assert_eq!(short("one\n two  three", 7), "one tw…");
    }
}
