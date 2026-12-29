//! A view whose JSON was not written right, put right without asking a model again. What goes wrong is always
//! the same: a new line written as it is in the middle of a text, a quote left as it is, an end that never came,
//! or, in a long answer written in several replies, a model that forgot it was in a view and went on in Markdown.

use std::fmt::Write as _;
use std::ops::Range;

use serde_json::Value;

use crate::contract;
use crate::text::find;

/// How many ends of a block are tried for a view that has blocks of its own in its texts.
const ENDS: usize = 12;
/// Marks where a text stopped being JSON. Private use: nobody writes it.
const HERE: char = '\u{F8FF}';

/// `markdown` with its views that can be put right by themselves. The others are as they were, for
/// [`crate::problems`]. Nothing is lost: what no longer fits in a view is under it, as the words it is.
pub fn repaired(markdown: &str) -> String {
    let mut out = markdown.to_owned();
    if !markdown.contains("view:") {
        return out;
    }
    // One at a time: what was in a block that never ended may hold others.
    let mut from = 0;
    while let Some((range, new)) = find(&out)
        .0
        .into_iter()
        .filter(|v| v.range.start >= from && contract::read(&v.name, &v.body).is_err())
        .find_map(|v| right(&out, v.range, &v.name))
    {
        from = range.start + 1;
        out.replace_range(range, &new);
    }
    out
}

/// The name of the view an answer stops in the middle of, if it does.
pub fn left_open(answer: &str) -> Option<String> {
    let last = find(answer).0.pop()?;
    let ended = answer[last.range.clone()].lines().skip(1).any(is_end);
    (!ended && answer[last.range.end..].trim().is_empty()).then_some(last.name)
}

/// What to put in place of the view that starts there, and up to where.
fn right(markdown: &str, range: Range<usize>, name: &str) -> Option<(Range<usize>, String)> {
    contract::names().find(|(known, _)| *known == name)?;
    let whole = &markdown[range.start..];
    let first = whole.find('\n')? + 1;
    let ends = ends(whole, first);
    for quotes in [Quotes::AsWritten, Quotes::Guessed] {
        for end in &ends {
            let json = Json::read(whole[first..end.start].trim_end(), quotes);
            if !json.ran_over && contract::read(name, &json.text).is_ok() {
                let block = format!("```view:{name}\n{}\n```{}", json.text, end.after(whole));
                return Some((range.start..range.start + end.end, block));
            }
        }
    }
    let end = ends.first()?;
    let said = in_words(name, whole[first..end.start].trim_end())?;
    Some((
        range.start..range.start + end.end,
        format!("{said}{}", end.after(whole)),
    ))
}

/// Where a block can end: the line that says so, or the end of the text.
struct End {
    start: usize,
    end: usize,
}

impl End {
    fn after(&self, whole: &str) -> &'static str {
        if whole[..self.end].ends_with('\n') {
            "\n"
        } else {
            ""
        }
    }
}

fn is_end(line: &str) -> bool {
    line.trim() == "```"
}

fn ends(whole: &str, first: usize) -> Vec<End> {
    let mut at = first;
    let mut ends: Vec<End> = Vec::new();
    for line in whole[first..].split_inclusive('\n') {
        if is_end(line) && ends.len() < ENDS {
            ends.push(End {
                start: at,
                end: at + line.len(),
            });
        }
        at += line.len();
    }
    if ends.is_empty() {
        ends.push(End {
            start: whole.len(),
            end: whole.len(),
        });
    }
    ends
}

#[derive(Clone, Copy, PartialEq)]
enum Quotes {
    AsWritten,
    /// One that nothing of JSON follows is part of the text.
    Guessed,
}

struct Json {
    text: String,
    /// It ended in the middle of a text that had new lines: that was no longer JSON.
    ran_over: bool,
}

impl Json {
    /// `body` as JSON that can be read: the new lines of its texts written as JSON has them, no comma before an
    /// end, and what it left open closed.
    fn read(body: &str, quotes: Quotes) -> Self {
        let mut text = String::with_capacity(body.len() + 16);
        let mut open: Vec<char> = Vec::new();
        let (mut inside, mut lines) = (false, false);
        // What is before it was already read, with the block it was in.
        let mut past = 0;
        let mut signs = body.char_indices();
        while let Some((at, c)) = signs.next() {
            if at < past {
                continue;
            }
            if !inside {
                match c {
                    '"' => (inside, lines) = (true, false),
                    '{' => open.push('}'),
                    '[' => open.push(']'),
                    '}' | ']' => {
                        open.pop();
                        without_comma(&mut text);
                    }
                    _ => {}
                }
                text.push(c);
                continue;
            }
            match c {
                '\\' => {
                    // An end in the middle of a sign: the sign is left out.
                    if let Some((_, sign)) = signs.next() {
                        text.push(c);
                        text.push(sign);
                    }
                }
                '"' if quotes == Quotes::Guessed && !ends_text(&body[at + 1..]) => text.push_str("\\\""),
                '"' => {
                    inside = false;
                    text.push(c);
                }
                '\n' => {
                    lines = true;
                    text.push_str("\\n");
                    if let Some(end) = block_in_text(&body[at + 1..]) {
                        text.push_str(&escaped(&body[at + 1..at + 1 + end]));
                        past = at + 1 + end;
                    }
                }
                '\r' => {}
                c if c.is_control() => text.push_str(&escaped(c.encode_utf8(&mut [0; 4]))),
                c => text.push(c),
            }
        }
        let ran_over = inside && lines;
        if inside {
            text.push('"');
        }
        while let Some(end) = open.pop() {
            without_comma(&mut text);
            text.push(end);
        }
        Self { text, ran_over }
    }
}

/// The length of the block of code `text` starts with, whose quotes end nothing: up to its end, without the new
/// line after it.
fn block_in_text(text: &str) -> Option<usize> {
    let head = text.lines().next()?;
    if !head.trim_start().starts_with("```") || is_end(head) {
        return None;
    }
    let ends = ends(text, text.find('\n')? + 1);
    let end = ends.first().filter(|e| e.start < e.end)?;
    Some(text[..end.end].trim_end_matches('\n').len())
}

fn escaped(text: &str) -> String {
    let json = Value::from(text).to_string();
    json[1..json.len() - 1].to_owned()
}

fn without_comma(json: &mut String) {
    if let Some(kept) = json.trim_end().strip_suffix(',') {
        json.truncate(kept.len());
    }
}

/// Whether what follows a quote is what follows a text in JSON.
fn ends_text(after: &str) -> bool {
    let after = after.trim_start();
    match after.chars().next() {
        None | Some('}' | ']' | ':') => true,
        // After the comma of a list or of an object comes another value.
        Some(',') => after[1..]
            .trim_start()
            .starts_with(|c: char| matches!(c, '"' | '{' | '[' | '-' | '0'..='9')),
        _ => false,
    }
}

/// A view that went on in Markdown in the middle of one of its texts: what was a view of it stays one, the rest is
/// the words it is.
fn in_words(name: &str, body: &str) -> Option<String> {
    let at = first_line_in_text(body)?;
    let head = format!("{}{HERE}", body[..at].trim_end_matches('\\'));
    let mut data: Value = serde_json::from_str(&Json::read(&head, Quotes::AsWritten).text).ok()?;
    let mut out = String::new();
    if let Some(items) = data.get_mut("items").and_then(Value::as_array_mut)
        && items.len() > 1
        && let Some(last) = items.pop()
    {
        let kept = data.to_string();
        contract::read(name, &kept).ok()?;
        let _ = write!(out, "```view:{name}\n{kept}\n```\n\n");
        data = last;
    }
    words(&data, &mut out);
    let (said, after) = out.split_once(HERE)?;
    if !after.trim().is_empty() {
        return None;
    }
    let mut rest = body[at..].replace("\\\"", "\"");
    // A table goes on: a line without anything would end it.
    if said.ends_with('|') && rest.trim_start().starts_with('|') {
        rest = format!("\n{}", rest.trim_start());
    }
    let inner = rest.lines().fold(false, |inside, line| {
        if inside {
            !is_end(line)
        } else {
            line.trim_start().starts_with("```")
        }
    });
    if inner {
        // The line that ended it all ended this one.
        rest.push_str("\n```");
    } else if rest.ends_with(['}', ']'])
        && let Some(kept) = rest
            .trim_end_matches(|c: char| c.is_whitespace() || matches!(c, '}' | ']'))
            .strip_suffix('"')
    {
        rest = kept.to_owned();
    }
    Some(format!("{said}{rest}"))
}

/// The first new line written as it is in a text of `body`.
fn first_line_in_text(body: &str) -> Option<usize> {
    let (mut inside, mut signs) = (false, body.char_indices());
    while let Some((at, c)) = signs.next() {
        match c {
            '\\' if inside => {
                signs.next();
            }
            '"' => inside = !inside,
            '\n' if inside => return Some(at),
            _ => {}
        }
    }
    None
}

/// What a value says, in the order a person reads it.
fn words(value: &Value, out: &mut String) {
    const NAMES: [&str; 5] = ["title", "name", "label", "question", "caption"];
    const SAID: [&str; 8] = [
        "text",
        "about",
        "description",
        "note",
        "value",
        "answer",
        "items",
        "options",
    ];
    match value {
        Value::String(text) => {
            let _ = write!(out, "{text}\n\n");
        }
        Value::Array(all) => all.iter().for_each(|v| words(v, out)),
        Value::Object(all) => {
            let names = NAMES.iter().filter_map(|n| all.get(*n)?.as_str());
            for (i, name) in names.enumerate() {
                let _ = write!(out, "{}{name}\n\n", if i == 0 { "### " } else { "" });
            }
            SAID.iter()
                .filter_map(|k| all.get(*k))
                .for_each(|v| words(v, out));
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::problems;

    fn view(name: &str, body: &str) -> String {
        format!("```view:{name}\n{body}\n```")
    }

    /// The data of the only view of a text.
    fn only(markdown: &str) -> Value {
        let mut views = find(markdown).0;
        assert_eq!(views.len(), 1, "{markdown}");
        let v = views.remove(0);
        contract::read(&v.name, &v.body).unwrap_or_else(|e| panic!("{e}: {}", v.body))
    }

    #[test]
    fn what_is_right_is_left_as_it_is() {
        let good = format!(
            "Before.\n\n{}\n\nAfter.",
            view(
                "tabs",
                r#"{"items": [{"title": "A", "text": "One\n\n| a |\n|---|"}]}"#
            )
        );
        assert_eq!(repaired(&good), good);
        assert_eq!(
            repaired("Nothing of a view: ```rust\nlet a = 1;"),
            "Nothing of a view: ```rust\nlet a = 1;"
        );
        // One nobody can guess is for the model.
        let wrong = view("chart", r#"{"type": "pie of the month"}"#);
        assert_eq!(repaired(&wrong), wrong);
    }

    #[test]
    fn new_lines_quotes_commas_and_missing_ends_are_put_right() {
        let lines = view(
            "tabs",
            "{\"items\": [{\"title\": \"A\", \"text\": \"One\n\n| a |\n|---|\n| 1 |\"}, {\"title\": \"B\", \"text\": \"Two\"},]}",
        );
        let data = only(&repaired(&format!("Before.\n\n{lines}\n\nAfter.")));
        assert_eq!(data["items"][0]["text"], "One\n\n| a |\n|---|\n| 1 |");
        assert_eq!(data["items"][1]["title"], "B");

        let quotes = view(
            "callout",
            r#"{"tone": "info", "text": "They said "yes", then "no"."}"#,
        );
        assert_eq!(only(&repaired(&quotes))["text"], r#"They said "yes", then "no"."#);

        // Cut by the end of the answer.
        let cut = "```view:tabs\n{\"items\": [{\"title\": \"A\", \"text\": \"One\"}, {\"title\": \"B\", \"text\": \"Two and";
        let out = repaired(cut);
        assert_eq!(only(&out)["items"][1]["text"], "Two and");
        assert!(problems(&out).is_empty());
    }

    #[test]
    fn a_text_with_a_block_of_its_own_stays_in_its_view() {
        let inner = "```view:callout\n{\"tone\": \"info\", \"text\": \"Mind the gap\"}\n```";
        let source = format!(
            "{}\n\nAfter.",
            view(
                "tabs",
                &format!(
                    "{{\"items\": [{{\"title\": \"A\", \"text\": \"One\n\n{inner}\n\nEnd\"}}, {{\"title\": \"B\", \"text\": \"Two\"}}]}}"
                )
            )
        );
        let out = repaired(&source);
        assert!(out.ends_with("\n```\n\nAfter."), "{out}");
        let data = only(&out);
        assert_eq!(data["items"][0]["text"], format!("One\n\n{inner}\n\nEnd"));
        assert_eq!(data["items"][1]["title"], "B");
    }

    /// A long answer written in four replies: the second went on in Markdown, and nothing ever ended the tabs.
    #[test]
    fn a_view_that_went_on_in_markdown_is_the_words_it_is() {
        let gallery = "```view:gallery\n{\"items\":[{\"caption\":\"Rome\",\"image\":\"https://example.org/rome.jpg\"}]}";
        let source = format!(
            "Before.\n\n```view:tabs\n{{\"items\":[{{\"title\":\"Nantes\",\"text\":\"### France\\n\\n| Town | Time |\\n|---|---|\\n| Nice | 1h30 |\n\n\
             | Ajaccio | 1h50 |\n\n### Spain\n\n| Town | Time |\n|---|---|\n| Barcelona | 1h30 |\n\n## Pictures\n\n{gallery}\n```\n\n## Sources\n\nThe airports."
        );
        let out = repaired(&source);
        assert!(
            out.starts_with("Before.\n\n### Nantes\n\n### France\n\n| Town | Time |\n|---|---|\n| Nice | 1h30 |\n| Ajaccio | 1h50 |\n\n### Spain"),
            "{out}"
        );
        assert!(out.ends_with(&format!(
            "## Pictures\n\n{gallery}\n```\n\n## Sources\n\nThe airports."
        )));
        assert!(problems(&out).is_empty());
        assert_eq!(only(&out)["items"][0]["caption"], "Rome");
        assert_eq!(repaired(&out), out);
    }

    #[test]
    fn the_tabs_that_were_whole_stay_tabs() {
        let out = repaired(
            "```view:tabs\n{\"items\":[{\"title\":\"A\",\"text\":\"One\"},{\"title\":\"B\",\"text\":\"Two\n\nand more\n",
        );
        let (tabs, rest) = out.split_once("\n```\n\n").expect("the first tab is a view");
        assert_eq!(only(&format!("{tabs}\n```"))["items"][0]["title"], "A");
        assert_eq!(rest.trim_end(), "### B\n\nTwo\n\nand more");
    }

    #[test]
    fn it_says_where_an_answer_was_cut() {
        let open = "Here:\n\n```view:tabs\n{\"items\":[{\"title\":\"A\",\"text\":\"On";
        assert_eq!(left_open(open).as_deref(), Some("tabs"));
        assert_eq!(left_open(&format!("{open}e\"}}]}}\n```")), None);
        assert_eq!(left_open(&format!("{open}e\"}}]}}\n```\n\nAnd th")), None);
        assert_eq!(left_open("Nothing."), None);
    }
}
