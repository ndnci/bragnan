//! An answer for someone who has no account here: its views stay, but those that read an API of the person.

use serde_json::{Value, json};

use crate::text::find;
use crate::{Shows, Words, live, page, plain};

/// Whether something in a view reads an API, however deep: a view can be written in the text of another.
fn reads(value: &Value) -> bool {
    match value {
        Value::Object(all) => live::source(value).is_some() || all.values().any(reads),
        Value::Array(all) => all.iter().any(reads),
        Value::String(text) => find(text).0.iter().any(|v| written_live(&v.body)),
        _ => false,
    }
}

fn written_live(body: &str) -> bool {
    serde_json::from_str(body).map_or_else(|_| live::meant_live(body), |v| reads(&v))
}

/// `answer` where each view that reads an API is written out, without the API nor what it asks: what it shows is only
/// for who connected it.
pub fn still(answer: &str, words: &Words, locale: &str) -> String {
    let mut out = answer.to_owned();
    // From the end: the places of those before stay right.
    for view in find(answer).0.into_iter().rev() {
        if !written_live(&view.body) {
            continue;
        }
        let written = plain(&answer[view.range.clone()], words, locale, Shows::default()).markdown;
        // What could not be read is shown as code everywhere else: here it would name the API.
        let written = if written.contains("```view:") {
            words.live_in_app.to_owned()
        } else {
            written
        };
        let end = if answer[view.range.clone()].ends_with('\n') {
            "\n"
        } else {
            ""
        };
        out.replace_range(view.range, &format!("{written}{end}"));
    }
    out
}

/// The page of an app for people without an account (ADR-0202): its live views hold what `data` gives, those without
/// anything are written out, and no button says where it would have sent.
pub fn for_visitors(
    page: &str,
    data: impl Fn(&live::Live) -> Option<Value>,
    words: &Words,
    locale: &str,
) -> String {
    page::changed(
        &still(&live::with_data(page, data), words, locale),
        &|key, value| {
            // It stays a button, so that the view is still one that can be drawn; a page for visitors never lets it be pressed.
            (key == "call" && value.is_object())
                .then(|| json!({ "api": "off", "method": "POST", "path": "/" }))
        },
    )
}
