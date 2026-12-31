// Samples in other languages, on purpose. cspell:ignore Économies Février Janvier Экономия Երևան أبريل
#![allow(clippy::unwrap_used)]
use super::*;

fn words() -> Words {
    Words {
        yes: "Yes",
        no: "No",
        total: "Total",
        others: "Others",
        series: "Series {n}",
        value: "Value",
        pros: "For",
        cons: "Against",
        changes: "What changed",
        sources: "Sources",
        answers: "Answers",
        picture: "Picture",
        change_in_app: "Change these values in the app.",
        play_in_app: "Turn it around and play it in the app.",
        live_in_app: "Open it in the app.",
        send_in_app: "Send it in the app.",
        answer_form: "Answer in one message.",
        answer_choice: "Answer with a number.",
        answer_choices: "Answer with one or more numbers.",
        answer_quantities: "Say what to change.",
        recommended: "recommended",
        more_rows: "And {n} more.",
        choose: "Choose",
        whole_way: "The whole way in Google Maps",
    }
}

const CHAT: Shows = Shows {
    pictures: true,
    buttons: true,
};

fn block(name: &str, body: &str) -> String {
    format!("```view:{name}\n{body}\n```")
}

fn text(markdown: &str) -> String {
    plain(markdown, &words(), "en", Shows::default()).markdown
}

#[test]
fn every_view_is_written_without_its_code() {
    for (name, _) in names() {
        let help = help(name).unwrap();
        let example = &help[help.find("```").unwrap()..];
        let out = plain(example, &words(), "en", CHAT);
        assert!(!out.markdown.contains("view:"), "{name}: {}", out.markdown);
        assert!(!out.markdown.contains("null"), "{name}: {}", out.markdown);
        assert!(
            out.markdown.len() > 5 || out.choices.is_some() || !out.pictures.is_empty(),
            "{name}: {}",
            out.markdown
        );
        assert_eq!(
            out.pictures.len(),
            usize::from(matches!(name, "chart" | "scene")),
            "{name}"
        );
        assert!(problems(example).is_empty(), "{name}");
    }
}

#[test]
fn formulas_have_the_values_the_answer_starts_with() {
    let controls = r#"{"inputs": [{"name": "people", "label": "People", "type": "slider", "value": 2, "min": 1, "max": 8}]}"#;
    let table = r#"{"columns": [{"label": "What"}, {"label": "Cost", "type": "number", "unit": "EUR"}],
                    "rows": [["Train", "= people * 34"], ["Hotel", 72], ["Bar | food", null]], "total": true}"#;
    let source = format!(
        "Each pays {{= 120 / people | EUR}}, not `{{= people}}`.\n\n{}\n\n{}",
        block("controls", controls),
        block("table", table)
    );
    let out = text(&source);
    assert!(out.starts_with("Each pays €60, not `{= people}`."), "{out}");
    assert!(out.contains("- People: **2**"), "{out}");
    assert!(out.contains("| Train | €68 |"), "{out}");
    assert!(out.contains("| Bar \\| food | – |"), "{out}");
    assert!(out.contains("| Total | €140 |"), "{out}");
}

#[test]
fn a_view_inside_a_tab_is_written_too() {
    let inside = block("facts", r#"{"items": [{"label": "Seats", "value": "12A"}]}"#);
    let tabs = serde_json::json!({ "items": [{ "title": "By train", "text": inside }] });
    let out = text(&block("tabs", &tabs.to_string()));
    assert_eq!(out, "**By train**\n\n- Seats: **12A**");
}

#[test]
fn what_does_not_fit_stays_as_written_and_is_told() {
    let source = format!("Before.\n\n{}\n\nAfter.", block("chart", r#"{"type": "spiral"}"#));
    assert_eq!(text(&source), source);
    let wrong = problems(&source);
    assert_eq!(wrong.len(), 1);
    assert_eq!(
        (wrong[0].name.as_str(), wrong[0].why.contains("series")),
        ("chart", true)
    );
    assert!(source[wrong[0].range.clone()].starts_with("```view:chart"));
    let good = block("chart", r#"{"type": "line", "series": [{"values": [1, 2]}]}"#);
    assert_eq!(
        mend(&source, &problems(&source), &format!("Here it is:\n\n{good}")),
        format!("Before.\n\n{good}\n\nAfter.")
    );
    // Nothing better, nothing changed.
    assert_eq!(mend(&source, &problems(&source), "Sorry."), source);
    assert_eq!(mend(&source, &problems(&source), &block("chart", "{}")), source);
}

#[test]
fn a_live_view_written_again_keeps_what_it_reads() {
    let source = block(
        "table",
        r#"{"source": {"api": "shop", "path": "/x"}, "columns": "Order"}"#,
    );
    let wrong = problems(&source);
    assert_eq!(wrong.len(), 1);
    let empty = block("table", r#"{"columns": [{"label": "Order"}], "rows": [[":id"]]}"#);
    assert_eq!(mend(&source, &wrong, &empty), source);
    let live = block(
        "table",
        r#"{"source": {"api": "shop", "path": "/x"}, "columns": [{"label": "Order"}],
            "rows": {"each": "", "give": ["{{/id}}"]}}"#,
    );
    assert_eq!(mend(&source, &wrong, &live), live);
}

#[test]
fn what_the_assistant_advises_comes_first_and_says_so() {
    let ask = block(
        "choices",
        r#"{"question": "Which day?", "options": [{"label": "Friday"}, {"label": "Sunday", "recommended": true}], "other": true}"#,
    );
    let out = plain(&ask, &words(), "en", CHAT);
    assert_eq!(out.choices.unwrap().options, ["Sunday", "Friday"]);
    assert_eq!(out.markdown, "- **Sunday** (recommended)");
    let numbered = text(&ask);
    assert!(
        numbered.contains("1. Sunday (recommended)\n2. Friday"),
        "{numbered}"
    );

    let form = text(&block(
        "form",
        r#"{"fields": [{"label": "Seat", "type": "radio", "options": ["Aisle", "Window"], "recommended": "Window"}]}"#,
    ));
    assert!(form.contains("Seat (Aisle / Window (recommended))"), "{form}");
}

#[test]
fn the_last_question_is_for_buttons() {
    let ask = block(
        "choices",
        r#"{"question": "Which day?", "options": [{"label": "Friday", "about": "Cheaper"}, {"label": "Sunday"}]}"#,
    );
    let out = plain(&format!("Two trains.\n\n{ask}"), &words(), "en", CHAT);
    assert_eq!(out.markdown, "Two trains.\n\n- **Friday**: Cheaper");
    let choices = out.choices.unwrap();
    assert_eq!(
        (choices.question.as_str(), choices.options.len()),
        ("Which day?", 2)
    );
    // Followed by something else, or where there is no button: numbers.
    let out = plain(&format!("{ask}\n\nTell me."), &words(), "en", CHAT);
    assert!(out.choices.is_none());
    assert!(out.markdown.contains("2. Sunday"), "{}", out.markdown);
    assert!(text(&ask).contains("Answer with a number."));
}

#[test]
fn an_answer_that_needs_something_says_what() {
    let ask = block(
        "choices",
        r#"{"question": "How do we go on?", "options": [
            {"label": "I give you my address", "about": "I write to it", "asks": [{"label": "Email", "type": "text"}]},
            {"label": "Later"}]}"#,
    );
    let out = plain(&ask, &words(), "en", CHAT);
    let choices = out.choices.unwrap();
    assert_eq!(choices.asks, [vec!["Email".to_owned()], Vec::new()]);
    assert_eq!(out.markdown, "- **I give you my address**: I write to it (Email)");
    assert!(text(&ask).contains("I write to it (Email)"));
    // The model reads what a field is once, with the form.
    assert_eq!(crate::contract::index().matches("select|radio").count(), 1);
}

#[test]
fn a_long_table_says_what_is_left_out() {
    let rows: Vec<_> = (0..40).map(|i| serde_json::json!([i])).collect();
    let table =
        serde_json::json!({ "columns": [{ "label": "N", "type": "number" }], "rows": rows, "total": true });
    let out = text(&block("table", &table.to_string()));
    assert!(out.contains("| 780 |"), "{out}");
    assert!(out.ends_with("And 11 more."), "{out}");
}

#[test]
fn changes_are_lines_taken_away_and_added() {
    let out = text(&block("diff", r#"{"before": "a\nb\nc", "after": "a\nB\nc"}"#));
    assert_eq!(out, "**What changed**\n\n```diff\n a\n-b\n+B\n c\n```");
}

const KINDS: [&str; 10] = [
    "line", "area", "bar", "stacked", "pie", "donut", "funnel", "scatter", "radar", "heatmap",
];

#[test]
fn every_kind_of_chart_is_a_picture() {
    for kind in KINDS {
        let chart = format!(
            r#"{{"type": "{kind}", "title": "Économies, Экономия, बचत", "unit": "EUR", "labels": ["Janvier", "Février", "Mars", "أبريل"],
                "series": [{{"name": "Porto", "values": [12, 19, null, 25]}}, {{"name": "Երևան", "values": [20, 18, 24, "= 3 * 7"]}}]}}"#
        );
        let out = plain(&block("chart", &chart), &words(), "fr", CHAT);
        assert_eq!(out.pictures.len(), 1, "{kind}");
        assert!(out.pictures[0].png.starts_with(b"\x89PNG"), "{kind}");
        // To look at them: BRAGNAN_CHARTS=<folder>.
        if let Ok(folder) = std::env::var("BRAGNAN_CHARTS") {
            std::fs::write(format!("{folder}/{kind}.png"), &out.pictures[0].png).unwrap();
        }
    }
}

#[test]
fn a_chart_we_cannot_write_in_is_a_table() {
    let chart = block(
        "chart",
        r#"{"type": "bar", "labels": ["東京"], "series": [{"name": "A", "values": [3]}]}"#,
    );
    let out = plain(&chart, &words(), "ja", CHAT);
    assert!(out.pictures.is_empty());
    assert!(out.markdown.contains("| 東京 | 3 |"), "{}", out.markdown);
    let curve = block(
        "chart",
        r#"{"type": "line", "x": {"from": 0, "to": 2, "steps": 2}, "series": [{"formula": "x ^ 2"}]}"#,
    );
    assert!(text(&curve).contains("| 2 | 4 |"), "{}", text(&curve));
}

#[test]
fn cards_say_how_many_and_a_document_follows_them() {
    let answer = r#"
```view:cards
{"title": "Shopping", "layout": "list", "items": [
  {"title": "Milk", "quantity": {"name": "milk", "value": 2}, "image": "https://shop.example/milk.jpg",
   "actions": [{"label": "See it", "url": "https://shop.example/milk"}, {"label": "Another", "say": "Another milk"}]},
  {"title": "Flour", "quantity": {"name": "flour", "value": 1.5, "unit": "kg"}}
], "total": {"value": "= milk * 1.2 + flour * 2", "unit": "EUR"}}
```

```view:document
{"title": "The list", "text": "Milk: {= milk}\n\n**{= milk * 1.2 | EUR}**"}
```
"#;
    let plain = plain(answer, &words(), "en", CHAT).markdown;
    for said in [
        "2 × **Milk**",
        "1.5\u{a0}kg · **Flour**",
        "See it: <https://shop.example/milk>",
        "Total: **€5.40**",
        "Say what to change.",
        "Milk: 2",
        "**€2.40**",
    ] {
        assert!(plain.contains(said), "{said} is not in {plain}");
    }
    // Nobody fetches a picture from a chat, and a sentence to press is no text to read.
    assert!(
        !plain.contains("milk.jpg") && !plain.contains("Another milk"),
        "{plain}"
    );
}

#[test]
fn an_answer_is_copied_with_its_form_and_without_its_programs() {
    let answer = "# Trains\n\nTake the **9:12**, see [the timetable](https://example.org/t) or [Files](/files).\n\n\
                  | From | To |\n|---|---|\n| Paris | Lyon |\n\n- [x] booked\n\n\
                  <img src=x onerror=alert(1)> [no](javascript:alert(1)) ![A map](/api/v1/files/1/content)\n";
    let copied = copy(answer, &words(), "en");
    assert!(copied.markdown.contains("**9:12**"));
    for part in [
        "<h1>Trains</h1>",
        "<strong>9:12</strong>",
        "<a href=\"https://example.org/t\">the timetable</a>",
        "or Files.",
        "<td>Paris</td>",
        "☑ booked",
        "&lt;img src=x onerror=alert(1)&gt;",
        "A map",
    ] {
        assert!(copied.html.contains(part), "{part} in {}", copied.html);
    }
    for never in ["<img", "href=\"javascript", "/api/v1/files", "href=\"/files"] {
        assert!(!copied.html.contains(never), "{never} in {}", copied.html);
    }
}

#[test]
fn the_views_of_an_answer_are_copied_as_text() {
    let answer = "```view:stats\n{\"items\":[{\"label\":\"Total\",\"value\":42}]}\n```\n";
    let copied = copy(answer, &words(), "en");
    assert!(
        copied.html.contains("42") && !copied.html.contains("view:"),
        "{}",
        copied.html
    );
}

#[test]
fn a_call_is_told_without_its_values() {
    use serde_json::json;
    for (call, told) in [
        (
            json!({ "path": "/people/{{email}}?x=1", "body": {} }),
            "POST /people/{email}",
        ),
        (json!({ "path": "/people" }), "GET /people"),
        (
            json!({ "path": "/people/1", "method": "PATCH", "body": {} }),
            "PATCH /people/1",
        ),
        (json!({ "graphql": "{ me { name } }" }), "GraphQL: me"),
        (
            json!({ "graphql": "mutation Add($t: String!) { # one\n note: addNote(text: $t, in: {a: 1}) @skip(if: false) { id } closeDay }" }),
            "GraphQL: addNote, closeDay",
        ),
        (json!({ "graphql": "nothing" }), "GraphQL"),
    ] {
        assert_eq!(crate::live::asks(&call), told);
        // Sent with the method the person was told, whether it is written or not.
        if let Some(method) = crate::live::as_told(&call)["method"].as_str() {
            assert!(told.starts_with(method));
        }
    }
}

#[test]
fn a_copy_for_others_reads_no_api() {
    let live = block(
        "table",
        r#"{"title":"Orders","source":{"api":"shop","path":"/orders"},"columns":[{"key":"n","label":"N"}],"rows":{"each":"/orders","give":{"n":"{{/n}}"}}}"#,
    );
    let chart = block(
        "chart",
        r#"{"type":"bar","labels":["A","B"],"series":[{"name":"S","values":[1,2]}]}"#,
    );
    let inside = serde_json::json!({ "items": [{ "title": "Now", "text": live }] }).to_string();
    let answer = format!(
        "Before\n\n{chart}\n\n{live}\n\n{}\n\nAfter",
        block("accordion", &inside)
    );
    let shown = still(&answer, &words(), "en");
    assert!(shown.contains(&chart), "{shown}");
    assert!(
        shown.contains("**Orders**") && shown.contains("Open it in the app."),
        "{shown}"
    );
    assert!(!shown.contains("shop") && !shown.contains("/orders"), "{shown}");
    assert!(shown.starts_with("Before") && shown.ends_with("After"), "{shown}");
    // One whose JSON is broken says no more.
    let broken = "```view:table\n{\"source\": {\"api\": \"shop\"\n```";
    assert_eq!(still(broken, &words(), "en"), "Open it in the app.");
}

#[test]
fn a_visitor_reads_the_values_that_are_given_and_nothing_of_where_they_come_from() {
    let live = serde_json::json!({ "source": { "api": "shop", "path": "/orders?key=1" }, "columns": [{ "label": "Order" }],
                       "rows": { "each": "/orders", "give": ["{{/number}}"] } });
    let form = serde_json::json!({ "fields": [{ "name": "text", "label": "Note", "type": "text" }],
                       "actions": [{ "label": "Add", "call": { "api": "shop", "path": "/notes", "body": { "text": "{{text}}" } } }] });
    let inside =
        serde_json::json!({ "items": [{ "title": "One", "text": format!("```view:form\n{form}\n```") }] });
    let page = format!(
        "# Orders\n\n```view:table\n{live}\n```\n\n```view:form\n{form}\n```\n\n```view:tabs\n{inside}\n```\n"
    );
    let given = serde_json::json!({ "columns": [{ "label": "Order" }], "rows": [["12"]] });
    let shown = for_visitors(&page, |_| Some(given.clone()), &words(), "en");
    assert!(shown.contains(r#"[["12"]]"#), "{shown}");
    assert!(
        shown.contains("Add") && !shown.contains("shop") && !shown.contains("/notes"),
        "{shown}"
    );
    assert!(problems(&shown).is_empty(), "{:?}", problems(&shown));
    let closed = for_visitors(&page, |_| None, &words(), "en");
    assert!(
        !closed.contains("shop") && !closed.contains("/orders"),
        "{closed}"
    );
    // What asks nothing stays word for word.
    let quiet = "Two plus two.\n\n```view:stats\n{\"items\":[{\"label\":\"Sum\",\"value\":4}]}\n```\n";
    assert_eq!(for_visitors(quiet, |_| None, &words(), "en"), quiet);
}

#[test]
fn a_map_says_its_places_and_opens_the_whole_way() {
    let places = r#"{"points":[{"lat":38.71165,"lng":-9.13344,"label":"Castle","address":"Rua de Santa Cruz","rating":4.5,"text":"Opens at 9:00","link":"https://castle.example"},{"lat":38.71045,"lng":-9.13306,"label":"Cathedral"},{"lat":38.7075,"lng":-9.1364,"label":"Square"}]"#;
    let said = text(&block("map", &format!("{places}}}")));
    assert!(
        said.contains(
            "- [Castle](https://www.openstreetmap.org/?mlat=38.71165&mlon=-9.13344#map=17/38.71165/-9.13344) ★ 4.5 · Rua de Santa Cruz: Opens at 9:00 <https://castle.example>"
        ),
        "{said}"
    );
    assert!(!said.contains("Google"), "{said}");
    let walk = text(&block("map", &format!(r#"{places},"way":"walk"}}"#)));
    assert!(walk.contains("2. [Cathedral]("), "{walk}");
    assert!(
        walk.contains(
            "[The whole way in Google Maps](https://www.google.com/maps/dir/?api=1&origin=38.71165%2C-9.13344&destination=38.7075%2C-9.1364&waypoints=38.71045%2C-9.13306&travelmode=walking)"
        ),
        "{walk}"
    );
    // Google goes by public transport between two places only.
    let transit = text(&block("map", &format!(r#"{places},"way":"transit"}}"#)));
    assert!(
        transit.contains("3. [Square](") && !transit.contains("Google"),
        "{transit}"
    );
}
