// Arabic, on purpose. cspell:ignore مرحبا بالعالم nمرحبا
//! The files are read back with what reads the documents of people, and every part is checked as XML.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::io::{Cursor, Read};

use bragnan_memory::office;
use serde_json::json;

use super::*;

/// A PNG of one point.
const DOT: &[u8] = &[
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 0x0d, 0x49, 0x48, 0x44, 0x52, 0, 0, 0, 1, 0, 0,
    0, 1, 8, 6, 0, 0, 0, 0x1f, 0x15, 0xc4, 0x89, 0, 0, 0, 0x0d, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63,
    0xf8, 0xcf, 0xc0, 0xf0, 0x1f, 0, 5, 0, 1, 0xff, 0x56, 0xc7, 0x2f, 0x0d, 0, 0, 0, 0, 0x49, 0x45, 0x4e,
    0x44, 0xae, 0x42, 0x60, 0x82,
];

fn about() -> About {
    About {
        title: "The plan".into(),
        author: "Ada".into(),
        language: "en".into(),
    }
}

fn pictures() -> Pictures {
    let dot = Picture {
        bytes: DOT.to_vec(),
        jpeg: false,
        width: 800,
        height: 400,
    };
    Pictures::from([("file:one".to_owned(), dot)])
}

fn write(content: serde_json::Value) -> Result<Vec<u8>, String> {
    let content: Content = serde_json::from_value(content).unwrap();
    content.write(Look::Plain, &about(), &pictures()).map_err(|e| e.0)
}

/// The parts of a file: every one in XML is read to its end, and every relationship leads somewhere.
fn parts(file: &[u8]) -> HashMap<String, String> {
    let mut zip = zip::ZipArchive::new(Cursor::new(file)).unwrap();
    let mut out = HashMap::new();
    let mut names = Vec::new();
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).unwrap();
        let name = entry.name().unwrap().into_owned();
        names.push(name.clone());
        if !(name.ends_with(".xml") || name.ends_with(".rels")) {
            continue;
        }
        let mut text = String::new();
        entry.read_to_string(&mut text).unwrap();
        let mut reader = quick_xml::Reader::from_str(&text);
        loop {
            match reader.read_event() {
                Ok(quick_xml::events::Event::Eof) => break,
                Ok(_) => {}
                Err(e) => panic!("{name}: {e}"),
            }
        }
        out.insert(name, text);
    }
    for (name, text) in out.iter().filter(|(n, _)| n.ends_with(".rels")) {
        let folder = name.split("_rels/").next().unwrap();
        for r in text
            .split("<Relationship ")
            .skip(1)
            .filter(|r| !r.contains("External"))
        {
            let target = r.split("Target=\"").nth(1).unwrap().split('"').next().unwrap();
            let mut path: Vec<&str> = folder.split('/').filter(|p| !p.is_empty()).collect();
            for piece in target.split('/') {
                match piece {
                    ".." => {
                        path.pop();
                    }
                    p => path.push(p),
                }
            }
            assert!(names.contains(&path.join("/")), "{name} leads to {target}");
        }
    }
    out
}

const TEXT: &str = "# The plan\n\nA **bold** idea with a [link](https://example.test/a?b=1&c=2), `code` and a [trap](javascript:alert(1)).\n\n\
## First part\n\n- one\n- two\n  1. inside\n  2. again\n\n    more of it\n- [x] done\n\n3. third\n4. fourth\n\n\
| What | Price |\n|---|---|\n| Pen & paper | 12.50 € |\n| Book | 7 € |\n\n<!-- page -->\n\n## Second part\n\n> Quoted\n\n\
```rust\nfn main() {}\n  let a = \"<b>\";\n```\n\n![A dot](file:one)\n\n---\n\n### Under it\n\nمرحبا بالعالم\n\n<b>as text</b>\n";

#[test]
fn a_text_becomes_a_word_file() {
    let file = write(
        json!({ "document": { "text": TEXT, "subtitle": "In short", "cover": true, "contents": true } }),
    )
    .unwrap();
    let parts = parts(&file);
    let (text, title) = office::docx(&file).unwrap();
    assert_eq!(title.as_deref(), Some("The plan"));
    for said in [
        "# The plan",
        "In short",
        "A bold idea with a link",
        "# First part",
        "one",
        "inside",
        "☑ done",
        "What | Price",
        "Pen & paper | 12.50 €",
        "Quoted",
        "fn main() {}\n  let a = \"<b>\";",
        "## Under it",
        "مرحبا",
        "<b>as text</b>",
    ] {
        assert!(text.contains(said), "{said} is not in:\n{text}");
    }
    let document = &parts["word/document.xml"];
    assert!(
        document.contains("<w:pStyle w:val=\"Heading1\"/>"),
        "the parts of a titled text are at the first level"
    );
    assert!(
        document.contains("<w:bidi/>") && document.contains("<w:rtl/>"),
        "Arabic is read from the right"
    );
    assert!(
        document.contains("w:anchor=\"_Toc0001\""),
        "the contents lead to the headings"
    );
    assert!(document.contains("<w:drawing>") && document.contains("descr=\"A dot\""));
    assert!(
        document.contains("<w:ind w:left=\"360\" w:hanging=\"300\"/>"),
        "an item to tick has its box for a mark"
    );
    let links = &parts["word/_rels/document.xml.rels"];
    assert!(links.contains("https://example.test/a?b=1&amp;c=2"));
    assert!(
        !links.contains("javascript"),
        "a link leads to a page or to an address"
    );
    assert!(parts["word/numbering.xml"].contains("<w:startOverride w:val=\"3\"/>"));
}

#[test]
fn a_picture_comes_from_files_only() {
    let why = write(json!({ "document": { "text": "![x](https://example.test/a.png)" } })).unwrap_err();
    assert!(why.contains("not one of Files"), "{why}");
    let why = write(json!({ "slides": [{ "title": "A", "picture": "file:two" }] })).unwrap_err();
    assert!(why.contains("Slide 1") && why.contains("find_files"), "{why}");
}

fn deck() -> serde_json::Value {
    json!({ "slides": [
        { "kind": "cover", "title": "The plan", "subtitle": "What we do next year" },
        { "kind": "section", "title": "Where we are" },
        { "title": "Three things", "points": ["**First** & foremost", { "text": "Second", "under": ["a detail"] }], "notes": "Say hello.\nThen go on." },
        { "title": "Side by side", "columns": [{ "title": "Before", "points": ["Slow"] }, { "title": "After", "points": ["Fast"] }] },
        { "title": "In numbers", "numbers": [{ "value": "42%", "label": "of people" }, { "value": "3", "label": "months" }], "points": ["Since May"] },
        { "title": "Sales", "chart": { "kind": "columns", "labels": ["Q1", "Q2"], "series": [{ "name": "2026", "values": [10, 12.5] }, { "name": "2027", "values": [14, null] }], "unit": "€" }, "points": ["Up"] },
        { "title": "Shares", "chart": { "kind": "pie", "labels": ["A", "B"], "series": [{ "values": [60, 40] }] } },
        { "title": "Table", "table": { "head": ["What", "Price"], "rows": [["Pen", "2 €"], ["Book", "12 €"]] } },
        { "title": "Someone said", "quote": { "text": "It works.", "author": "Ada" } },
        { "title": "A picture", "picture": "file:one", "points": ["What to see"] }
    ] })
}

#[test]
fn slides_become_a_powerpoint_file() {
    let file = write(deck()).unwrap();
    let parts = parts(&file);
    let (text, title) = office::pptx(&file).unwrap();
    assert_eq!(title.as_deref(), Some("The plan"));
    for said in [
        "## Slide 3: Three things",
        "First & foremost",
        "a detail",
        "Before",
        "42%",
        "Since May",
        "Pen",
        "It works.",
        "What to see",
    ] {
        assert!(text.contains(said), "{said} is not in:\n{text}");
    }
    assert!(parts["ppt/notesSlides/notesSlide3.xml"].contains("Say hello."));
    let chart = &parts["ppt/charts/chart6.xml"];
    assert!(
        chart.contains("<c:v>12.5</c:v>") && chart.contains("externalData"),
        "its numbers can be changed"
    );
    let types = &parts["[Content_Types].xml"];
    for n in 1..=10 {
        assert!(types.contains(&format!("/ppt/slides/slide{n}.xml")));
    }
}

#[test]
fn a_slide_that_is_too_full_is_sent_back() {
    let long = "A sentence that goes on and on, with more words than anybody reads on a wall. ".repeat(4);
    let points: Vec<_> = (0..12).map(|_| long.clone()).collect();
    let why = write(json!({ "slides": [{ "title": "Too much", "points": points }] })).unwrap_err();
    assert!(why.contains("Slide 1") && why.contains("two slides"), "{why}");
    let why = write(json!({ "slides": [{ "title": "Alone" }] })).unwrap_err();
    assert!(why.contains("nothing but its title"), "{why}");
    let why =
        write(json!({ "slides": [{ "title": "Both", "quote": { "text": "a" }, "picture": "file:one" }] }))
            .unwrap_err();
    assert!(why.contains("one of columns"), "{why}");
}

fn book() -> serde_json::Value {
    json!({ "sheets": [
        {
            "name": "Budget",
            "columns": [
                { "title": "What" }, { "title": "Paid on", "format": "date" }, { "title": "Price", "format": "money", "currency": "€" },
                { "title": "Count", "format": "number" }, { "title": "Cost", "format": "money", "currency": "€" }, { "title": "Share", "format": "percent" }
            ],
            "rows": [
                ["Pen", "2026-12-25", 1.5, 10, "=C2*D2", "=E2/E$5"],
                ["Book", "2026-12-26", "12", 2, "=C3*D3", "=E3/E$5"],
                ["Lamp", null, 40.25, 1, "=C4*D4", "=E4/E$5"]
            ],
            "total": "Total",
            "chart": { "kind": "columns", "labels": "What", "values": ["Cost"], "title": "What it costs" }
        },
        { "name": "Sum up", "columns": [{ "title": "Line" }, { "title": "Value", "format": "number" }], "rows": [["All", "=Budget!E5"], ["Found", "=VLOOKUP(\"Pen\",Budget!A2:D4,4,FALSE)"]] }
    ] })
}

#[test]
fn sheets_become_an_excel_file_with_its_results() {
    let file = write(book()).unwrap();
    let parts = parts(&file);
    let text = office::xlsx(&file).unwrap();
    assert!(text.contains("## Budget") && text.contains("## Sum up"), "{text}");
    // 15 + 24 + 40.25, by the formulas; 46381 is the 25th of December 2026.
    assert!(text.contains("Pen | 46381 | 1.5 | 10 | 15 |"), "{text}");
    assert!(text.contains("79.25"), "{text}");
    let sheet = &parts["xl/worksheets/sheet1.xml"];
    assert!(sheet.contains("<f>C2*D2</f><v>15</v>"), "{sheet}");
    assert!(sheet.contains("<f>SUM(E2:E4)</f><v>79.25</v>"), "{sheet}");
    assert!(
        sheet.contains("<autoFilter ref=\"A1:F4\"/>"),
        "the totals are not filtered"
    );
    assert!(parts.contains_key("xl/charts/chart1.xml"));
}

#[test]
fn a_formula_that_is_wrong_is_said_with_its_cell() {
    let with = |f: &str| {
        write(json!({ "sheets": [{ "name": "S", "columns": [{ "title": "a", "format": "number" }], "rows": [[0], [f]] }] })).unwrap_err()
    };
    assert!(with("=1/A2").contains("cell A3: the formula gives #DIV/0!"));
    assert!(with("=A3+1").contains("itself"));
    assert!(with("=WEBSERVICE(\"https://example.test\")").contains("WEBSERVICE"));
    let why = write(json!({ "sheets": [{ "name": "a/b", "columns": [{ "title": "a" }], "rows": [] }] }))
        .unwrap_err();
    assert!(why.contains("name of a sheet"), "{why}");
}

/// Writes one file of each kind and look in the folder `BRAGNAN_OFFICE_SAMPLES`, to be looked at.
#[test]
#[ignore = "writes files to look at"]
fn samples() {
    let Ok(folder) = std::env::var("BRAGNAN_OFFICE_SAMPLES") else {
        return;
    };
    let given = std::path::Path::new(&folder);
    for name in ["document", "slides", "sheets"] {
        let content: Content =
            serde_json::from_str(&std::fs::read_to_string(given.join(format!("{name}.json"))).unwrap())
                .unwrap();
        for (look, called) in [
            Look::Plain,
            Look::Forest,
            Look::Sunset,
            Look::Classic,
            Look::Night,
        ]
        .into_iter()
        .zip(Look::ALL)
        {
            let png = std::fs::read(given.join("picture.png")).unwrap();
            let size = |at: usize| u32::from_be_bytes(png[at..at + 4].try_into().unwrap());
            let picture = Picture {
                width: size(16),
                height: size(20),
                jpeg: false,
                bytes: png.clone(),
            };
            let file = content
                .write(
                    look,
                    &about(),
                    &Pictures::from([("file:one".to_owned(), picture)]),
                )
                .unwrap();
            std::fs::write(
                given.join(format!("{name}-{called}.{}", content.extension())),
                file,
            )
            .unwrap();
        }
    }
}
