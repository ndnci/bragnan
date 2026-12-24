//! An answer to paste somewhere else: its text, and the same with its headings, lists and tables.

use pulldown_cmark::{CowStr, Event, Options, Parser, Tag, TagEnd, html};

use crate::{Shows, Words, plain};

/// What goes on the clipboard: a word processor or an email takes `html`, the rest takes `markdown`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Copy {
    pub markdown: String,
    pub html: String,
}

/// Where a link may lead from a document: an answer never brings a program along.
fn leads(href: &str) -> bool {
    let lower = href.to_ascii_lowercase();
    ["https://", "http://", "mailto:"]
        .iter()
        .any(|scheme| lower.starts_with(scheme))
}

/// `answer` with its views written out, in the person's language.
pub fn copy(answer: &str, words: &Words, locale: &str) -> Copy {
    let markdown = plain(answer, words, locale, Shows::default()).markdown;
    let options = Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS;
    // The links left out, one inside the other: the end of each is left out with its start.
    let mut plain_links = Vec::new();
    let events = Parser::new_ext(&markdown, options).filter_map(|event| match event {
        // What looks like HTML in an answer is text.
        Event::Html(text) | Event::InlineHtml(text) => Some(Event::Text(text)),
        Event::Start(Tag::Link { ref dest_url, .. }) => {
            let kept = leads(dest_url);
            plain_links.push(!kept);
            kept.then_some(event)
        }
        Event::End(TagEnd::Link) => (!plain_links.pop().unwrap_or(false)).then_some(event),
        // A picture is behind the person's sign-in: its description stays.
        Event::Start(Tag::Image { .. }) | Event::End(TagEnd::Image) => None,
        Event::TaskListMarker(done) => {
            Some(Event::Text(CowStr::Borrowed(if done { "☑ " } else { "☐ " })))
        }
        other => Some(other),
    });
    let mut out = String::with_capacity(markdown.len() * 2);
    html::push_html(&mut out, events);
    Copy { markdown, html: out }
}
