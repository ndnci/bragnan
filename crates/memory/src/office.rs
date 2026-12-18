//! Text of Word, Excel and PowerPoint files (Office Open XML: `.docx`, `.xlsx`, `.pptx`).
//!
//! These are zip archives of XML parts. They are untrusted: the archive is read with limits on
//! the number of entries and on what each entry and all of them may inflate to (whatever their
//! headers claim), and the XML with a streaming parser that expands no custom entity (no DTD
//! processing), so neither a zip bomb nor an entity bomb gets through. The worker also runs this
//! in a separate process with CPU, memory and time limits.

use std::collections::HashMap;
use std::io::{Cursor, Read};

use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};

use crate::extract::{ExtractError, MAX_TEXT_BYTES};

/// Entries an archive may hold.
pub const MAX_ENTRIES: usize = 10_000;
/// What one XML part may inflate to.
pub const MAX_PART_BYTES: u64 = 64 * 1024 * 1024;
/// What all the parts read from one file may inflate to.
pub const MAX_TOTAL_BYTES: u64 = 256 * 1024 * 1024;
/// Slides or sheets read from one file.
const MAX_PARTS: usize = 2_000;

struct Archive {
    zip: zip::ZipArchive<Cursor<Vec<u8>>>,
    inflated: u64,
}

fn unreadable(m: impl Into<String>) -> ExtractError {
    ExtractError::Unreadable(m.into())
}

impl Archive {
    fn open(bytes: &[u8]) -> Result<Self, ExtractError> {
        let zip = zip::ZipArchive::new(Cursor::new(bytes.to_vec()))
            .map_err(|_| unreadable("not an Office document"))?;
        if zip.len() > MAX_ENTRIES {
            return Err(ExtractError::TooLarge);
        }
        Ok(Self { zip, inflated: 0 })
    }

    fn names(&self) -> Vec<String> {
        self.zip
            .file_names()
            .filter_map(|n| n.ok().map(|n| n.into_owned()))
            .collect()
    }

    /// A part, or none when the archive has no such entry.
    fn part(&mut self, name: &str) -> Result<Option<Vec<u8>>, ExtractError> {
        let entry = match self.zip.by_name(name) {
            Ok(e) => e,
            Err(zip::result::ZipError::FileNotFound) => return Ok(None),
            Err(_) => return Err(unreadable("a part of the document is damaged")),
        };
        if entry.size() > MAX_PART_BYTES || self.inflated + entry.size() > MAX_TOTAL_BYTES {
            return Err(ExtractError::TooLarge);
        }
        let mut out = Vec::new();
        // `take` bounds what is really inflated, whatever the header claims.
        entry
            .take(MAX_PART_BYTES + 1)
            .read_to_end(&mut out)
            .map_err(|_| unreadable("a part of the document is damaged"))?;
        self.inflated += out.len() as u64;
        if out.len() as u64 > MAX_PART_BYTES || self.inflated > MAX_TOTAL_BYTES {
            return Err(ExtractError::TooLarge);
        }
        Ok(Some(out))
    }

    fn required(&mut self, name: &str) -> Result<Vec<u8>, ExtractError> {
        self.part(name)?
            .ok_or_else(|| unreadable("this is not the kind of Office document its name says"))
    }
}

/// Text that stops growing at the extraction limit.
#[derive(Default)]
struct Out {
    text: String,
    full: bool,
}

impl Out {
    fn push(&mut self, s: &str) {
        if self.full {
            return;
        }
        if self.text.len() + s.len() > MAX_TEXT_BYTES {
            self.full = true;
            return;
        }
        self.text.push_str(s);
    }
}

fn local(name: &[u8]) -> &[u8] {
    name.rsplit(|b| *b == b':').next().unwrap_or(name)
}

fn attr(e: &BytesStart<'_>, key: &[u8]) -> Option<String> {
    e.attributes().flatten().find_map(|a| {
        (a.key.as_ref() == key || local(a.key.as_ref()) == key && !key.contains(&b':')).then(|| {
            let raw = String::from_utf8_lossy(&a.value).into_owned();
            quick_xml::escape::unescape(&raw)
                .map(|c| c.into_owned())
                .unwrap_or(raw)
        })
    })
}

/// Walks an XML part, calling `on` for each start, end and text event (references resolved).
enum Xml<'a> {
    Start(&'a BytesStart<'a>),
    End(&'a [u8]),
    Text(&'a str),
}

fn walk(xml: &[u8], mut on: impl FnMut(Xml<'_>)) -> Result<(), ExtractError> {
    let mut reader = Reader::from_reader(xml);
    let mut buf = Vec::new();
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => on(Xml::Start(&e)),
            Ok(Event::Empty(e)) => {
                on(Xml::Start(&e));
                on(Xml::End(local(e.name().as_ref())));
            }
            Ok(Event::End(e)) => on(Xml::End(local(e.name().as_ref()))),
            Ok(Event::Text(t)) => {
                let s = t
                    .xml10_content()
                    .map_err(|_| unreadable("invalid text encoding"))?;
                on(Xml::Text(&s));
            }
            Ok(Event::CData(t)) => on(Xml::Text(&String::from_utf8_lossy(&t.into_inner()))),
            Ok(Event::GeneralRef(r)) => {
                let resolved = match r.resolve_char_ref() {
                    Ok(Some(c)) => Some(c.to_string()),
                    Ok(None) => r
                        .decode()
                        .ok()
                        .and_then(|n| quick_xml::escape::resolve_predefined_entity(&n))
                        .map(str::to_string),
                    Err(_) => None,
                };
                // Custom entities are never expanded.
                if let Some(s) = resolved {
                    on(Xml::Text(&s));
                }
            }
            Ok(Event::Eof) => return Ok(()),
            Ok(_) => {}
            Err(_) => return Err(unreadable("the document's XML is invalid")),
        }
        buf.clear();
    }
}

/// The numbered parts `prefix<N>.xml`, in order.
fn numbered(names: &[String], prefix: &str) -> Vec<String> {
    let mut found: Vec<(u32, String)> = names
        .iter()
        .filter_map(|n| {
            let num = n.strip_prefix(prefix)?.strip_suffix(".xml")?.parse().ok()?;
            Some((num, n.clone()))
        })
        .collect();
    found.sort();
    found.into_iter().map(|(_, n)| n).take(MAX_PARTS).collect()
}

// ── Word ────────────────────────────────────────────────────────────────────

/// Paragraphs, headings (as Markdown) and tables of `word/document.xml`.
pub fn docx(bytes: &[u8]) -> Result<(String, Option<String>), ExtractError> {
    let mut a = Archive::open(bytes)?;
    let xml = a.required("word/document.xml")?;
    let mut out = Out::default();
    let mut para = String::new();
    let mut level: Option<usize> = None;
    let mut in_text = false;
    // Paragraphs of the current table cell, and the cells of the current row.
    let mut cells: Vec<String> = Vec::new();
    let mut row: Vec<String> = Vec::new();
    let mut table_depth = 0usize;
    let mut title: Option<String> = None;
    walk(&xml, |ev| match ev {
        Xml::Start(e) => match local(e.name().as_ref()) {
            b"t" => in_text = true,
            b"tab" => para.push('\t'),
            b"br" | b"cr" => para.push('\n'),
            b"pStyle" => {
                let style = attr(e, b"w:val").or_else(|| attr(e, b"val")).unwrap_or_default();
                let lower = style.to_ascii_lowercase();
                level = if lower == "title" {
                    Some(1)
                } else {
                    lower
                        .strip_prefix("heading")
                        .and_then(|n| n.trim().parse::<usize>().ok())
                        .map(|n| n.clamp(1, 6))
                };
            }
            b"tbl" => table_depth += 1,
            _ => {}
        },
        Xml::Text(s) if in_text => para.push_str(s),
        Xml::Text(_) => {}
        Xml::End(name) => match name {
            b"t" => in_text = false,
            b"p" => {
                let text = para.trim().to_string();
                para.clear();
                if table_depth > 0 {
                    if !text.is_empty() {
                        cells.push(text);
                    }
                } else if !text.is_empty() {
                    if let Some(n) = level {
                        if title.is_none() {
                            title = Some(text.chars().take(300).collect());
                        }
                        out.push(&format!("{} {text}\n\n", "#".repeat(n)));
                    } else {
                        out.push(&format!("{text}\n\n"));
                    }
                }
                level = None;
            }
            b"tc" => {
                row.push(cells.join(" "));
                cells.clear();
            }
            b"tr" => {
                while row.last().is_some_and(String::is_empty) {
                    row.pop();
                }
                if !row.is_empty() {
                    out.push(&format!("{}\n", row.join(" | ")));
                }
                row.clear();
            }
            b"tbl" => {
                table_depth = table_depth.saturating_sub(1);
                if table_depth == 0 {
                    out.push("\n");
                }
            }
            _ => {}
        },
    })?;
    Ok((out.text, title))
}

// ── PowerPoint ──────────────────────────────────────────────────────────────

/// The text of each slide (`ppt/slides/slideN.xml`), under a heading per slide.
pub fn pptx(bytes: &[u8]) -> Result<(String, Option<String>), ExtractError> {
    let mut a = Archive::open(bytes)?;
    let slides = numbered(&a.names(), "ppt/slides/slide");
    if slides.is_empty() {
        return Err(unreadable(
            "this is not the kind of Office document its name says",
        ));
    }
    let mut out = Out::default();
    let mut title = None;
    for (i, name) in slides.iter().enumerate() {
        let xml = a.required(name)?;
        let mut paras: Vec<String> = Vec::new();
        let mut para = String::new();
        let mut in_text = false;
        walk(&xml, |ev| match ev {
            Xml::Start(e) => match local(e.name().as_ref()) {
                b"t" => in_text = true,
                b"br" => para.push('\n'),
                _ => {}
            },
            Xml::Text(s) if in_text => para.push_str(s),
            Xml::Text(_) => {}
            Xml::End(b"t") => in_text = false,
            Xml::End(b"p") => {
                let t = para.trim().to_string();
                para.clear();
                if !t.is_empty() {
                    paras.push(t);
                }
            }
            Xml::End(_) => {}
        })?;
        let heading = paras.first().cloned().unwrap_or_default();
        if i == 0 && !heading.is_empty() {
            title = Some(heading.chars().take(300).collect());
        }
        out.push(&format!("## Slide {}", i + 1));
        if !heading.is_empty() {
            out.push(&format!(": {heading}"));
        }
        out.push("\n\n");
        for p in paras.iter().skip(1) {
            out.push(&format!("{p}\n\n"));
        }
    }
    Ok((out.text, title))
}

// ── Excel ───────────────────────────────────────────────────────────────────

/// Each sheet under its name, one row per line, cells separated by ` | `. Values are what the
/// file stores (the last computed result of a formula, never the formula).
pub fn xlsx(bytes: &[u8]) -> Result<String, ExtractError> {
    let mut a = Archive::open(bytes)?;
    let workbook = a.required("xl/workbook.xml")?;
    // Sheet names and their relationship ids, in the workbook's order.
    let mut sheets: Vec<(String, String)> = Vec::new();
    walk(&workbook, |ev| {
        if let Xml::Start(e) = ev
            && local(e.name().as_ref()) == b"sheet"
            && let (Some(name), Some(rid)) = (attr(e, b"name"), attr(e, b"r:id"))
        {
            sheets.push((name, rid));
        }
    })?;
    let mut targets: HashMap<String, String> = HashMap::new();
    if let Some(rels) = a.part("xl/_rels/workbook.xml.rels")? {
        walk(&rels, |ev| {
            if let Xml::Start(e) = ev
                && local(e.name().as_ref()) == b"Relationship"
                && let (Some(id), Some(target)) = (attr(e, b"Id"), attr(e, b"Target"))
            {
                let path = match target.strip_prefix('/') {
                    Some(abs) => abs.to_string(),
                    None => format!("xl/{target}"),
                };
                targets.insert(id, path);
            }
        })?;
    }
    let mut shared: Vec<String> = Vec::new();
    if let Some(xml) = a.part("xl/sharedStrings.xml")? {
        let mut current = String::new();
        let mut in_text = false;
        let mut phonetic = false;
        walk(&xml, |ev| match ev {
            Xml::Start(e) => match local(e.name().as_ref()) {
                b"si" => current.clear(),
                b"t" => in_text = true,
                b"rPh" => phonetic = true,
                _ => {}
            },
            Xml::Text(s) if in_text && !phonetic => current.push_str(s),
            Xml::Text(_) => {}
            Xml::End(name) => match name {
                b"t" => in_text = false,
                b"rPh" => phonetic = false,
                b"si" => shared.push(std::mem::take(&mut current)),
                _ => {}
            },
        })?;
    }
    let mut out = Out::default();
    for (name, rid) in sheets.iter().take(MAX_PARTS) {
        let Some(path) = targets.get(rid) else { continue };
        let Some(xml) = a.part(path)? else { continue };
        out.push(&format!("## {name}\n\n"));
        let mut row: Vec<String> = Vec::new();
        let mut cell_type = String::new();
        let mut value = String::new();
        let mut in_value = false;
        walk(&xml, |ev| match ev {
            Xml::Start(e) => match local(e.name().as_ref()) {
                b"c" => {
                    cell_type = attr(e, b"t").unwrap_or_default();
                    value.clear();
                }
                b"v" | b"t" => in_value = true,
                _ => {}
            },
            Xml::Text(s) if in_value => value.push_str(s),
            Xml::Text(_) => {}
            Xml::End(name) => match name {
                b"v" | b"t" => in_value = false,
                b"c" => {
                    let v = value.trim();
                    let shown = match cell_type.as_str() {
                        "s" => v
                            .parse::<usize>()
                            .ok()
                            .and_then(|i| shared.get(i))
                            .cloned()
                            .unwrap_or_default(),
                        "b" => if v == "1" { "TRUE" } else { "FALSE" }.to_string(),
                        _ => v.to_string(),
                    };
                    let shown = shown.replace(['\n', '\r'], " ");
                    if !shown.trim().is_empty() {
                        row.push(shown.trim().to_string());
                    }
                }
                b"row" => {
                    if !row.is_empty() {
                        out.push(&format!("{}\n", row.join(" | ")));
                    }
                    row.clear();
                }
                _ => {}
            },
        })?;
        out.push("\n");
    }
    Ok(out.text)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;
    use std::io::Write;

    pub(crate) fn archive(parts: &[(&str, &str)]) -> Vec<u8> {
        let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (name, body) in parts {
            w.start_file(*name, zip::write::SimpleFileOptions::default())
                .unwrap();
            w.write_all(body.as_bytes()).unwrap();
        }
        w.finish().unwrap().into_inner()
    }

    const W: &str = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main""#;

    #[test]
    fn word_paragraphs_headings_and_tables() {
        let doc = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?><w:document {W}><w:body>
            <w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t>Leave policy</w:t></w:r></w:p>
            <w:p><w:r><w:t xml:space="preserve">Everyone gets </w:t></w:r><w:r><w:t>25 days &amp; more</w:t></w:r></w:p>
            <w:tbl><w:tr><w:tc><w:p><w:r><w:t>Team</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>Days</w:t></w:r></w:p></w:tc></w:tr>
            <w:tr><w:tc><w:p><w:r><w:t>Sales</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>27</w:t></w:r></w:p></w:tc></w:tr></w:tbl>
            </w:body></w:document>"#
        );
        let (text, title) = docx(&archive(&[("word/document.xml", &doc)])).unwrap();
        assert_eq!(title.as_deref(), Some("Leave policy"));
        assert!(
            text.starts_with("# Leave policy\n\nEveryone gets 25 days & more\n\n"),
            "{text}"
        );
        assert!(text.contains("Team | Days\nSales | 27\n"), "{text}");
    }

    #[test]
    fn powerpoint_slides_in_order() {
        let slide = |t: &str, body: &str| {
            format!(
                r#"<p:sld xmlns:p="p" xmlns:a="a"><p:cSld><p:spTree>
                <p:sp><p:txBody><a:p><a:r><a:t>{t}</a:t></a:r></a:p></p:txBody></p:sp>
                <p:sp><p:txBody><a:p><a:r><a:t>{body}</a:t></a:r></a:p></p:txBody></p:sp>
                </p:spTree></p:cSld></p:sld>"#
            )
        };
        let s1 = slide("Roadmap 2027", "Launch in March");
        let s2 = slide("Budget", "Two hires");
        let s10 = slide("Questions", "Ask us");
        let (text, title) = pptx(&archive(&[
            ("ppt/slides/slide10.xml", &s10),
            ("ppt/slides/slide2.xml", &s2),
            ("ppt/slides/slide1.xml", &s1),
        ]))
        .unwrap();
        assert_eq!(title.as_deref(), Some("Roadmap 2027"));
        let first = text.find("Slide 1: Roadmap 2027").unwrap();
        let second = text.find("Slide 2: Budget").unwrap();
        let third = text.find("Slide 3: Questions").unwrap();
        assert!(first < second && second < third, "{text}");
        assert!(text.contains("Launch in March"));
    }

    #[test]
    fn excel_sheets_with_shared_strings() {
        let workbook = r#"<workbook xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets>
            <sheet name="Prices" sheetId="1" r:id="rId1"/></sheets></workbook>"#;
        let rels = r#"<Relationships><Relationship Id="rId1" Target="worksheets/sheet1.xml" Type="x"/></Relationships>"#;
        let strings = r#"<sst><si><t>Product</t></si><si><t>Price</t></si><si><r><t>Tea</t></r><r><t> pot</t></r><rPh><t>x</t></rPh></si></sst>"#;
        let sheet = r#"<worksheet><sheetData>
            <row r="1"><c r="A1" t="s"><v>0</v></c><c r="B1" t="s"><v>1</v></c></row>
            <row r="2"><c r="A2" t="s"><v>2</v></c><c r="B2"><f>1+1</f><v>12.5</v></c><c t="inlineStr"><is><t>new</t></is></c></row>
            </sheetData></worksheet>"#;
        let text = xlsx(&archive(&[
            ("xl/workbook.xml", workbook),
            ("xl/_rels/workbook.xml.rels", rels),
            ("xl/sharedStrings.xml", strings),
            ("xl/worksheets/sheet1.xml", sheet),
        ]))
        .unwrap();
        assert_eq!(text, "## Prices\n\nProduct | Price\nTea pot | 12.5 | new\n\n");
    }

    #[test]
    fn a_zip_bomb_is_refused_without_being_inflated() {
        // 80 MB of zeros compress to a few dozen kilobytes.
        let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
        w.start_file(
            "word/document.xml",
            zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated),
        )
        .unwrap();
        let zeros = vec![b' '; 1024 * 1024];
        for _ in 0..80 {
            w.write_all(&zeros).unwrap();
        }
        let bomb = w.finish().unwrap().into_inner();
        assert!(bomb.len() < 1024 * 1024);
        assert_eq!(docx(&bomb).err(), Some(ExtractError::TooLarge));
    }

    #[test]
    fn custom_entities_are_not_expanded_and_damaged_files_are_refused() {
        let doc = format!(
            r#"<!DOCTYPE w:document [<!ENTITY a "AAAAAAAAAA"><!ENTITY b "&a;&a;&a;&a;&a;">]>
            <w:document {W}><w:body><w:p><w:r><w:t>x&b;y</w:t></w:r></w:p></w:body></w:document>"#
        );
        let (text, _) = docx(&archive(&[("word/document.xml", &doc)])).unwrap();
        assert_eq!(text.trim(), "xy");
        assert!(matches!(docx(b"PK not really"), Err(ExtractError::Unreadable(_))));
        assert!(matches!(
            docx(&archive(&[("ppt/slides/slide1.xml", "<p/>")])),
            Err(ExtractError::Unreadable(_))
        ));
    }
}
