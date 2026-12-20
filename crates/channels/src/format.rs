//! An answer written in Markdown, for a chat app: its words, and what each part of them is. Each
//! app then says it its own way: Telegram with entities beside the text (nothing in the text is
//! interpreted), WhatsApp with its marks.
//!
//! Chats are read on a phone: a table becomes a few lines per row, and a formula its source.

use pulldown_cmark::{CodeBlockKind, CowStr, Event, Options, Parser, Tag, TagEnd};
use serde_json::{Value, json};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Style {
    Bold,
    Italic,
    Strike,
    Code,
    /// A block of code, with its language when it has one.
    Pre(String),
    Link(String),
    Quote,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Span {
    pub style: Style,
    /// Bytes of the text it covers.
    pub start: usize,
    pub end: usize,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Rich {
    pub text: String,
    /// In the order they start; one is inside another or apart from it, never astride.
    pub spans: Vec<Span>,
}

/// Where a list is: the number of its next item, or a dot.
type Level = Option<u64>;

#[derive(Default)]
struct Writer {
    out: Rich,
    open: Vec<(Option<Style>, usize)>,
    lists: Vec<Level>,
    /// Headings of the columns, then the cells of the row being read.
    columns: Vec<String>,
    row: Vec<String>,
    cell: Option<String>,
    in_code_block: bool,
}

impl Writer {
    fn push(&mut self, text: &str) {
        match &mut self.cell {
            Some(cell) => cell.push_str(text),
            None => self.out.text.push_str(text),
        }
    }

    /// Ends the line, and leaves an empty one when `apart`.
    fn new_block(&mut self, apart: bool) {
        if self.cell.is_some() {
            return;
        }
        let text = &mut self.out.text;
        let kept = text.trim_end_matches([' ', '\n']).len();
        // Never inside what is already marked.
        let floor = self.out.spans.iter().map(|s| s.end).max().unwrap_or(0);
        text.truncate(kept.max(floor));
        if !text.is_empty() {
            while !text.ends_with(if apart { "\n\n" } else { "\n" }) {
                text.push('\n');
            }
        }
    }

    /// `style` is dropped where it cannot be: code holds nothing, a quote holds no quote, and the
    /// cells of a table are rewritten.
    fn start(&mut self, style: Style) {
        let allowed = self.cell.is_none()
            && !(style == Style::Quote && self.open.iter().any(|(s, _)| *s == Some(Style::Quote)));
        self.open.push((allowed.then_some(style), self.out.text.len()));
    }

    fn end(&mut self) {
        let Some((style, start)) = self.open.pop() else {
            return;
        };
        let end = start + self.out.text.get(start..).map_or(0, |t| t.trim_end().len());
        if let Some(style) = style
            && end > start
        {
            self.out.spans.push(Span { style, start, end });
        }
    }

    fn styled(&mut self, style: Style, text: &str) {
        // Code cannot be inside emphasis or a link: the outer one stays.
        let alone = self
            .open
            .iter()
            .all(|(s, _)| matches!(s, None | Some(Style::Quote)));
        let start = self.out.text.len();
        self.push(text);
        if alone && self.cell.is_none() && !text.is_empty() {
            let end = self.out.text.len();
            self.out.spans.push(Span { style, start, end });
        }
    }

    /// One row: its first cell in bold, then a line per other cell, named by its column.
    fn write_row(&mut self) {
        let row = std::mem::take(&mut self.row);
        self.new_block(true);
        let name = row.first().map(|c| c.trim().to_owned()).unwrap_or_default();
        self.styled(Style::Bold, &name);
        for (i, value) in row.iter().enumerate().skip(1) {
            let value = value.trim();
            if value.is_empty() {
                continue;
            }
            self.new_block(false);
            match self.columns.get(i).map(|c| c.trim()) {
                Some(column) if !column.is_empty() => {
                    let line = format!("{column}: {value}");
                    self.push(&line);
                }
                _ => self.push(value),
            }
        }
    }
}

/// Only the web: a chat app opens what it is given.
fn web(href: &str) -> bool {
    let lower = href.to_ascii_lowercase();
    (lower.starts_with("https://") || lower.starts_with("http://")) && !href.contains(char::is_whitespace)
}

/// The words of an answer and what each part of them is.
pub fn rich(markdown: &str) -> Rich {
    let options = Options::ENABLE_TABLES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_MATH;
    let mut w = Writer::default();
    let text = |w: &mut Writer, t: CowStr<'_>| w.push(&t);
    for event in Parser::new_ext(markdown, options) {
        match event {
            Event::Start(tag) => match tag {
                Tag::Paragraph => {
                    // The first paragraph of an item follows its mark.
                    if !at_mark(&w) {
                        let apart = w.lists.is_empty();
                        w.new_block(apart);
                    }
                }
                Tag::Heading { .. } => {
                    w.new_block(true);
                    w.start(Style::Bold);
                }
                Tag::BlockQuote(_) => {
                    w.new_block(true);
                    w.start(Style::Quote);
                }
                Tag::CodeBlock(kind) => {
                    w.new_block(true);
                    w.in_code_block = true;
                    let lang = match kind {
                        CodeBlockKind::Fenced(l) => {
                            l.split_whitespace().next().unwrap_or_default().to_owned()
                        }
                        CodeBlockKind::Indented => String::new(),
                    };
                    w.start(Style::Pre(lang));
                }
                Tag::List(first) => {
                    let apart = w.lists.is_empty();
                    w.new_block(apart);
                    w.lists.push(first);
                }
                Tag::Item => {
                    // The first one keeps the empty line its list starts with.
                    if !w.out.text.ends_with("\n\n") {
                        w.new_block(false);
                    }
                    let indent = "  ".repeat(w.lists.len().saturating_sub(1));
                    let mark = match w.lists.last_mut() {
                        Some(Some(n)) => {
                            *n += 1;
                            format!("{}. ", *n - 1)
                        }
                        _ => "• ".to_owned(),
                    };
                    w.push(&format!("{indent}{mark}"));
                }
                Tag::Table(_) => w.columns.clear(),
                Tag::TableHead | Tag::TableRow => w.row.clear(),
                Tag::TableCell => w.cell = Some(String::new()),
                Tag::Emphasis => w.start(Style::Italic),
                Tag::Strong => w.start(Style::Bold),
                Tag::Strikethrough => w.start(Style::Strike),
                Tag::Link { dest_url, .. } if web(&dest_url) => {
                    w.start(Style::Link(dest_url.into_string()));
                }
                Tag::Link { .. } | Tag::Image { .. } => w.open.push((None, w.out.text.len())),
                _ => {}
            },
            Event::End(tag) => match tag {
                TagEnd::Heading(_)
                | TagEnd::BlockQuote(_)
                | TagEnd::Emphasis
                | TagEnd::Strong
                | TagEnd::Strikethrough
                | TagEnd::Link
                | TagEnd::Image => w.end(),
                TagEnd::CodeBlock => {
                    w.in_code_block = false;
                    w.end();
                }
                TagEnd::List(_) => {
                    w.lists.pop();
                }
                TagEnd::TableCell => {
                    let cell = w.cell.take().unwrap_or_default();
                    w.row.push(cell);
                }
                TagEnd::TableHead => w.columns = std::mem::take(&mut w.row),
                TagEnd::TableRow => w.write_row(),
                _ => {}
            },
            Event::Text(t) => text(&mut w, t),
            Event::Code(t) => w.styled(Style::Code, &t),
            Event::InlineMath(t) | Event::DisplayMath(t) => w.styled(Style::Code, t.trim()),
            Event::InlineHtml(t) | Event::Html(t) => {
                let tag = t.trim().to_ascii_lowercase();
                if tag.starts_with("<br") {
                    w.push("\n");
                } else {
                    text(&mut w, t);
                }
            }
            Event::SoftBreak | Event::HardBreak => {
                let line = format!("\n{}", "  ".repeat(w.lists.len()));
                w.push(if w.cell.is_some() { " " } else { &line });
            }
            Event::Rule => {
                w.new_block(true);
                w.push("—");
            }
            Event::TaskListMarker(done) => {
                // In place of the dot.
                if w.out.text.ends_with("• ") {
                    let kept = w.out.text.len() - "• ".len();
                    w.out.text.truncate(kept);
                }
                w.push(if done { "☑ " } else { "☐ " });
            }
            Event::FootnoteReference(t) => text(&mut w, t),
        }
    }
    let mut out = w.out;
    let kept = out.text.trim_end().len();
    out.text.truncate(kept);
    out.spans.retain(|s| s.end <= kept && s.start < s.end);
    out.spans.sort_by_key(|s| (s.start, std::cmp::Reverse(s.end)));
    out
}

/// Right after the mark of a list item.
fn at_mark(w: &Writer) -> bool {
    let line = w.out.text.rsplit('\n').next().unwrap_or_default().trim_start();
    !w.lists.is_empty()
        && (matches!(line, "• " | "☑ " | "☐ ")
            || line
                .strip_suffix(". ")
                .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())))
}

impl Rich {
    /// At most `max` characters, the end said by "…"; what was marked past it is dropped.
    pub fn bounded(mut self, max: usize) -> Self {
        if self.text.chars().count() <= max {
            return self;
        }
        let cut = self
            .text
            .char_indices()
            .nth(max.saturating_sub(1))
            .map_or(self.text.len(), |(i, _)| i);
        self.text.truncate(cut);
        self.spans.retain(|s| s.start < cut);
        for s in &mut self.spans {
            s.end = s.end.min(cut);
        }
        self.text.push('…');
        self
    }

    /// Telegram's entities: offsets and lengths count UTF-16 code units.
    pub fn telegram_entities(&self) -> Vec<Value> {
        let units =
            |range: std::ops::Range<usize>| self.text.get(range).map_or(0, |t| t.encode_utf16().count());
        self.spans
            .iter()
            .map(|s| {
                let (kind, extra) = match &s.style {
                    Style::Bold => ("bold", None),
                    Style::Italic => ("italic", None),
                    Style::Strike => ("strikethrough", None),
                    Style::Code => ("code", None),
                    Style::Pre(lang) => ("pre", (!lang.is_empty()).then_some(("language", lang))),
                    Style::Link(url) => ("text_link", Some(("url", url))),
                    Style::Quote => ("blockquote", None),
                };
                let mut entity =
                    json!({ "type": kind, "offset": units(0..s.start), "length": units(s.start..s.end) });
                if let Some((key, value)) = extra {
                    entity[key] = json!(value);
                }
                entity
            })
            .collect()
    }

    /// The text with WhatsApp's marks; a link is followed by its address, which WhatsApp opens.
    pub fn whatsapp(&self) -> String {
        // What to write at each place: ends first, the innermost one first; then starts.
        let mut marks: Vec<(usize, u8, usize, String)> = Vec::new();
        for (i, s) in self.spans.iter().enumerate() {
            let inner = self.spans.len() - i;
            let covered = self.text.get(s.start..s.end).unwrap_or_default();
            let (open, close) = match &s.style {
                Style::Bold => ("*", "*".to_owned()),
                Style::Italic => ("_", "_".to_owned()),
                Style::Strike => ("~", "~".to_owned()),
                Style::Code => ("`", "`".to_owned()),
                Style::Pre(_) => ("```", "```".to_owned()),
                Style::Link(url) if url == covered => continue,
                Style::Link(url) => ("", format!(" ({url})")),
                Style::Quote => {
                    // Each line of it.
                    marks.push((s.start, 1, i, "> ".to_owned()));
                    for (at, _) in covered.match_indices('\n') {
                        marks.push((s.start + at + 1, 1, i, "> ".to_owned()));
                    }
                    continue;
                }
            };
            marks.push((s.start, 1, i, open.to_owned()));
            marks.push((s.end, 0, inner, close));
        }
        marks.sort();
        let mut out = String::with_capacity(self.text.len() + marks.len() * 4);
        let mut from = 0;
        for (at, _, _, mark) in marks {
            out.push_str(self.text.get(from..at).unwrap_or_default());
            out.push_str(&mark);
            from = at;
        }
        out.push_str(self.text.get(from..).unwrap_or_default());
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn part(r: &Rich, n: usize) -> (&Style, &str) {
        let s = &r.spans[n];
        (&s.style, &r.text[s.start..s.end])
    }

    #[test]
    fn an_answer_keeps_its_words_and_what_they_are() {
        let r = rich(
            "## Your trip\n\nLeave **early**, see [the map](https://maps.example/x) and `gate 4`.\nBring:\n- a coat\n- shoes\n  1. brown\n  2. black\n\n- [x] tickets\n\n> Have fun\n> there",
        );
        assert_eq!(
            r.text,
            "Your trip\n\nLeave early, see the map and gate 4.\nBring:\n\n• a coat\n• shoes\n  1. brown\n  2. black\n☑ tickets\n\nHave fun\nthere"
        );
        assert_eq!(part(&r, 0), (&Style::Bold, "Your trip"));
        assert_eq!(part(&r, 1), (&Style::Bold, "early"));
        assert_eq!(
            part(&r, 2),
            (&Style::Link("https://maps.example/x".into()), "the map")
        );
        assert_eq!(part(&r, 3), (&Style::Code, "gate 4"));
        assert_eq!(part(&r, 4), (&Style::Quote, "Have fun\nthere"));
    }

    #[test]
    fn a_table_is_read_row_by_row() {
        let r = rich("| City | Cost | Note |\n|---|---|---|\n| **Porto** | 12 € | |\n| Faro | 9 € | sunny |");
        assert_eq!(r.text, "Porto\nCost: 12 €\n\nFaro\nCost: 9 €\nNote: sunny");
        assert_eq!(part(&r, 0), (&Style::Bold, "Porto"));
    }

    #[test]
    fn code_holds_nothing_else_and_keeps_its_language() {
        let r = rich("**run `this`**\n\n```sh\necho *hi*\n```\nthen");
        assert_eq!(r.text, "run this\n\necho *hi*\n\nthen");
        assert_eq!(r.spans.len(), 2);
        assert_eq!(part(&r, 0), (&Style::Bold, "run this"));
        assert_eq!(part(&r, 1), (&Style::Pre("sh".into()), "echo *hi*"));
    }

    #[test]
    fn only_the_web_is_a_link() {
        for bad in ["[x](javascript:alert(1))", "[x](tg://user?id=1)", "![x](file:1)"] {
            assert_eq!(
                rich(bad),
                Rich {
                    text: "x".into(),
                    spans: vec![]
                }
            );
        }
    }

    #[test]
    fn telegram_counts_as_it_wants() {
        let e = rich("🎮 **é🎮** [a](https://x.example)").telegram_entities();
        assert_eq!(e[0], json!({ "type": "bold", "offset": 3, "length": 3 }));
        assert_eq!(
            e[1],
            json!({ "type": "text_link", "offset": 7, "length": 1, "url": "https://x.example" })
        );
    }

    #[test]
    fn whatsapp_gets_its_own_marks() {
        let r = rich("# Hi\n\n**a *b*** ~~c~~ [d](https://x.example) https://y.example\n\n> e\n> f");
        assert_eq!(
            r.whatsapp(),
            "*Hi*\n\n*a _b_* ~c~ d (https://x.example) https://y.example\n\n> e\n> f"
        );
    }

    #[test]
    fn a_long_answer_is_cut_with_its_marks() {
        let r = rich("**abcdef** ghi").bounded(4);
        assert_eq!(r.text, "abc…");
        assert_eq!(part(&r, 0), (&Style::Bold, "abc"));
        assert_eq!(rich("**ab** cold tea `i`").bounded(5).spans.len(), 1);
    }
}
