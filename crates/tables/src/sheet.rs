// Months of a test, and what French spreadsheets write. cspell:ignore vrai faux Lampe
//! The rows of a file somebody wants to make a table of: CSV and its cousins, Excel (`.xlsx`), and the archive Notion gives.
//!
//! A file comes from anywhere: what it unpacks to is counted before anything reads it, its cells are read one by one (a
//! single value at the far end of a sheet reserves nothing), and nothing in it is ever computed.

use std::io::{Cursor, Read};

use bragnan_core::error::{Error, ErrorKind};
use calamine::{DataRef, Reader, Xlsx};

/// The largest file.
pub const MAX_FILE: usize = 20 * 1024 * 1024;
/// What an archive may unpack to.
const MAX_UNPACKED: u64 = 200 * 1024 * 1024;
const MAX_ENTRIES: usize = 20_000;
/// Sheets, or files of an archive, that are offered.
const MAX_SHEETS: usize = 50;
/// Columns that are read. A table keeps fewer: the person chooses which.
pub const MAX_COLUMNS: usize = 200;
/// Rows of a sheet that are read: one more than a table holds, to say that there are too many.
const MAX_LINES: usize = crate::MAX_ROWS as usize + 1;

/// A sheet, or a file: the names of its columns, then its rows, each value as a text. A day is `2026-12-26`, and an
/// instant `2026-12-26T09:30:00` in the time zone of whoever wrote it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sheet {
    pub name: String,
    pub columns: Vec<String>,
    pub rows: Vec<Vec<String>>,
    /// Where each of them is in the file, as a spreadsheet or an editor counts: empty lines are left out of `rows`.
    pub lines: Vec<usize>,
}

type Line = (usize, Vec<String>);

fn refused(code: &str) -> Error {
    Error::field("file", code)
}

/// Every sheet of a file that has at least one column. A file nobody can read says why (`not_a_table`, `old_excel`,
/// `empty`, `too_large`).
pub fn read(file_name: &str, bytes: &[u8]) -> Result<Vec<Sheet>, Error> {
    if bytes.len() > MAX_FILE {
        return Err(Error::new(ErrorKind::PayloadTooLarge, "This file is too large."));
    }
    let base = stem(file_name);
    let sheets = if bytes.starts_with(b"PK\x03\x04") {
        archive(&base, bytes, 0)?
    } else if bytes.starts_with(&[0xD0, 0xCF, 0x11, 0xE0]) {
        return Err(refused("old_excel"));
    } else {
        text(&base, bytes)?.into_iter().collect()
    };
    if sheets.is_empty() {
        return Err(refused("empty"));
    }
    Ok(sheets)
}

/// The name of a file, without its folders, its extension, nor what Notion adds to it.
fn stem(file_name: &str) -> String {
    let name = file_name.rsplit(['/', '\\']).next().unwrap_or(file_name);
    let name = match name.rsplit_once('.') {
        Some((s, ext)) if !s.is_empty() && ext.len() <= 5 => s,
        _ => name,
    };
    let name = name.strip_suffix("_all").unwrap_or(name);
    let name = match name.rsplit_once(' ') {
        Some((s, id)) if id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit()) => s,
        _ => name,
    };
    let clean: String = name.chars().filter(|c| !c.is_control()).take(120).collect();
    clean.trim().to_owned()
}

fn archive(base: &str, bytes: &[u8], depth: u8) -> Result<Vec<Sheet>, Error> {
    let not = |_| refused("not_a_table");
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).map_err(not)?;
    if zip.len() > MAX_ENTRIES {
        return Err(refused("too_large"));
    }
    let names: Vec<String> = zip
        .file_names()
        .filter_map(|n| n.ok().map(|n| n.into_owned()))
        .collect();
    // What it really unpacks to, whatever its headers say.
    let mut left = MAX_UNPACKED;
    let excel = names
        .iter()
        .any(|n| n.starts_with("xl/workbook") && n.ends_with(".xml"));
    let mut out = Vec::new();
    for i in 0..zip.len() {
        let entry = zip.by_index(i).map_err(not)?;
        let name = entry.name().map(|n| n.into_owned()).unwrap_or_default();
        let low = name.to_lowercase();
        let csv = !excel && (low.ends_with(".csv") || low.ends_with(".tsv"));
        let nested = !excel && depth == 0 && low.ends_with(".zip");
        // Notion gives a view, and beside it the whole table: the whole is enough.
        let twice = csv
            && name
                .strip_suffix(".csv")
                .is_some_and(|s| names.contains(&format!("{s}_all.csv")));
        let mut content = Vec::new();
        let read = if (csv && !twice) || nested {
            entry.take(left + 1).read_to_end(&mut content).map(|n| n as u64)
        } else if excel {
            std::io::copy(&mut entry.take(left + 1), &mut std::io::sink())
        } else {
            continue;
        }
        .map_err(|_| refused("not_a_table"))?;
        left = left.checked_sub(read).ok_or_else(|| refused("too_large"))?;
        if nested {
            out.extend(archive(base, &content, depth + 1)?);
        } else if csv && !twice {
            out.extend(text(&stem(&name), &content)?);
        }
        if out.len() >= MAX_SHEETS {
            out.truncate(MAX_SHEETS);
            return Ok(out);
        }
    }
    if excel {
        return workbook(base, bytes);
    }
    if depth == 0 && out.is_empty() {
        return Err(refused("not_a_table"));
    }
    Ok(out)
}

fn workbook(base: &str, bytes: &[u8]) -> Result<Vec<Sheet>, Error> {
    let not = |_| refused("not_a_table");
    let mut book: Xlsx<_> = Xlsx::new(Cursor::new(bytes)).map_err(not)?;
    let names = book.sheet_names();
    let alone = names.len() == 1;
    let mut out = Vec::new();
    for name in names.into_iter().take(MAX_SHEETS) {
        let mut lines: Vec<Line> = Vec::new();
        // A sheet that is a drawing has no cells.
        let Ok(mut cells) = book.worksheet_cells_reader(&name) else {
            continue;
        };
        let mut last = None;
        while let Some(cell) = cells.next_cell().map_err(not)? {
            let (row, column) = cell.get_position();
            let said = shown(cell.get_value());
            if said.is_empty() || column as usize >= MAX_COLUMNS {
                continue;
            }
            // Empty lines are left out as they are met, however many a sheet has.
            if last != Some(row) {
                if lines.len() > MAX_LINES {
                    break;
                }
                lines.push((row as usize + 1, Vec::new()));
                last = Some(row);
            }
            if let Some((_, line)) = lines.last_mut() {
                let at = column as usize;
                if line.len() <= at {
                    line.resize(at + 1, String::new());
                }
                line[at] = said;
            }
        }
        let title = if alone { base } else { name.as_str() };
        out.extend(sheet(title, lines));
    }
    Ok(out)
}

fn shown(value: &DataRef<'_>) -> String {
    match value {
        DataRef::Int(n) => n.to_string(),
        DataRef::Float(n) => n.to_string(),
        DataRef::String(s) => s.trim().to_owned(),
        DataRef::SharedString(s) => s.trim().to_owned(),
        DataRef::Bool(b) => b.to_string(),
        DataRef::DateTime(d) if d.is_datetime() => {
            let (y, mo, d, h, mi, s, _) = d.to_ymd_hms_milli();
            if (h, mi, s) == (0, 0, 0) {
                format!("{y:04}-{mo:02}-{d:02}")
            } else {
                format!("{y:04}-{mo:02}-{d:02}T{h:02}:{mi:02}:{s:02}")
            }
        }
        DataRef::DateTime(d) => d.as_f64().to_string(),
        DataRef::DateTimeIso(s) | DataRef::DurationIso(s) => s.clone(),
        DataRef::Error(_) | DataRef::Empty => String::new(),
    }
}

fn text(name: &str, bytes: &[u8]) -> Result<Option<Sheet>, Error> {
    // The mark at the start of the file, UTF-8, or what older spreadsheets of the West write.
    let text = match encoding_rs::Encoding::for_bom(bytes) {
        Some((encoding, _)) => encoding.decode(bytes).0,
        None => match std::str::from_utf8(bytes) {
            Ok(s) => s.into(),
            Err(_) => encoding_rs::WINDOWS_1252.decode(bytes).0,
        },
    };
    if text.contains('\0') {
        return Err(refused("not_a_table"));
    }
    let mut reader = ::csv::ReaderBuilder::new()
        .has_headers(false)
        .flexible(true)
        .delimiter(separator(&text))
        .from_reader(text.as_bytes());
    let mut lines = Vec::new();
    for record in reader.records() {
        let record = record.map_err(|_| refused("not_a_table"))?;
        let line: Vec<String> = record
            .iter()
            .take(MAX_COLUMNS)
            .map(|v| v.trim().to_owned())
            .collect();
        if line.iter().any(|v| !v.is_empty()) {
            let at = record.position().map_or(0, |p| p.line());
            lines.push((usize::try_from(at).unwrap_or(0), line));
        }
        if lines.len() > MAX_LINES {
            break;
        }
    }
    Ok(sheet(name, lines))
}

/// What separates the values: the sign the first lines have most, outside quotes, as many times in each.
fn separator(text: &str) -> u8 {
    let mut lines: Vec<[usize; 4]> = vec![[0; 4]];
    let mut quoted = false;
    for c in text.chars().take(100_000) {
        match c {
            '"' => quoted = !quoted,
            '\n' if !quoted => {
                if lines.len() == 10 {
                    break;
                }
                lines.push([0; 4]);
            }
            _ if quoted => {}
            _ => {
                if let (Some(i), Some(line)) =
                    (SEPARATORS.iter().position(|s| *s as char == c), lines.last_mut())
                {
                    line[i] += 1;
                }
            }
        }
    }
    lines.retain(|l| l.iter().any(|n| *n > 0));
    let first = lines.first().copied().unwrap_or_default();
    let same = |i: usize| lines.iter().filter(|l| l[i] == first[i]).count();
    (0..SEPARATORS.len())
        .filter(|i| first[*i] > 0)
        .max_by_key(|i| (same(*i), first[*i]))
        .map_or(b',', |i| SEPARATORS[i])
}

const SEPARATORS: [u8; 4] = *b",;\t|";

/// The first line names the columns. One without a name gets the letter spreadsheets give it, and a name that comes twice
/// gets a number.
fn sheet(name: &str, mut lines: Vec<Line>) -> Option<Sheet> {
    if lines.is_empty() {
        return None;
    }
    let (_, mut columns) = lines.remove(0);
    let width = lines
        .iter()
        .map(|(_, l)| l.len())
        .max()
        .unwrap_or(0)
        .max(columns.len())
        .min(MAX_COLUMNS);
    columns.resize(width, String::new());
    for (_, line) in &mut lines {
        line.resize(width, String::new());
    }
    let mut named: Vec<String> = Vec::with_capacity(width);
    for (i, said) in columns.iter().enumerate() {
        let said: String = said
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .chars()
            .filter(|c| !c.is_control())
            .take(70)
            .collect();
        let said = if said.is_empty() { letter(i) } else { said };
        let mut one = said.clone();
        let mut n = 2;
        while named.iter().any(|k| k.to_lowercase() == one.to_lowercase()) {
            one = format!("{said} {n}");
            n += 1;
        }
        named.push(one);
    }
    let (lines, rows) = lines.into_iter().unzip();
    Some(Sheet {
        name: name.trim().chars().take(120).collect(),
        columns: named,
        rows,
        lines,
    })
}

fn letter(i: usize) -> String {
    let (first, last) = (i / 26, (b'A' + (i % 26) as u8) as char);
    if first == 0 {
        last.to_string()
    } else {
        format!("{}{last}", letter(first - 1))
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use std::io::Write;

    use super::*;

    fn zipped(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (name, content) in files {
            w.start_file(*name, zip::write::SimpleFileOptions::default())
                .unwrap();
            w.write_all(content).unwrap();
        }
        w.finish().unwrap().into_inner()
    }

    fn one(name: &str, bytes: &[u8]) -> Sheet {
        let all = read(name, bytes).unwrap();
        assert_eq!(all.len(), 1);
        all.into_iter().next().unwrap()
    }

    #[test]
    fn texts_are_read_whatever_wrote_them() {
        let s = one("Stock.csv", b"Name,Price\n\"Lamp, small\",12\n\n,\nChair,40\n");
        assert_eq!(
            (s.name.as_str(), s.columns.as_slice()),
            ("Stock", &["Name".to_owned(), "Price".to_owned()][..])
        );
        assert_eq!(s.rows, [["Lamp, small", "12"], ["Chair", "40"]]);
        assert_eq!(s.lines, [2, 5]);
        // A semicolon, with commas in the numbers.
        let s = one("a.csv", "Nom;Prix\nLampe;12,50\nChaise;40,00\n".as_bytes());
        assert_eq!(s.rows[0], ["Lampe", "12,50"]);
        assert_eq!(one("a.tsv", b"A\tB\n1\t2\n").rows, [["1", "2"]]);
        // Marked UTF-8, UTF-16, and Windows.
        assert_eq!(one("a.csv", b"\xef\xbb\xbfName,B\nx,y\n").columns[0], "Name");
        let wide: Vec<u8> = [0xFF, 0xFE]
            .into_iter()
            .chain("Name,B\nÉté,y\n".encode_utf16().flat_map(u16::to_le_bytes))
            .collect();
        assert_eq!(one("a.csv", &wide).rows[0][0], "Été");
        assert_eq!(one("a.csv", b"Name,B\n\xc9t\xe9 \x80,y\n").rows[0][0], "Été €");
        // One column, lines of several lengths, names missing or twice.
        assert_eq!(one("a.csv", b"Name\nx\n").rows, [["x"]]);
        let s = one("a.csv", b"Name,,name\nx,1\ny,1,2,3\n");
        assert_eq!(s.columns, ["Name", "B", "name 2", "D"]);
        assert_eq!(s.rows[0], ["x", "1", "", ""]);
        assert_eq!(letter(27), "AB");
    }

    #[test]
    fn what_is_not_a_table_is_refused_with_its_reason() {
        let code = |name: &str, bytes: &[u8]| read(name, bytes).unwrap_err().fields[0].code.clone();
        assert_eq!(code("a.xls", &[0xD0, 0xCF, 0x11, 0xE0, 0, 0]), "old_excel");
        assert_eq!(code("a.bin", b"\x01\x00\x02"), "not_a_table");
        assert_eq!(code("a.csv", b"  \n\n"), "empty");
        assert_eq!(code("a.zip", &zipped(&[("notes.md", b"x")])), "not_a_table");
        assert_eq!(code("a.zip", b"PK\x03\x04 broken"), "not_a_table");
        let heavy = vec![0u8; 201 * 1024 * 1024];
        assert_eq!(
            code("a.xlsx", &zipped(&[("xl/workbook.xml", b"x"), ("xl/a", &heavy)])),
            "too_large"
        );
    }

    #[test]
    fn the_archive_of_notion_gives_whole_tables() {
        let id = "0123456789abcdef0123456789abcdef";
        let inner = zipped(&[
            (&format!("Home/Jobs {id}.csv"), b"Name,Stage\nAcme,Sent\n"),
            (
                &format!("Home/Jobs {id}_all.csv"),
                b"Name,Stage\nAcme,Sent\nGlobex,Refused\n",
            ),
            (&format!("Home/Jobs {id}/Acme {id}.md"), b"# Acme"),
        ]);
        let s = one("Export-1.zip", &zipped(&[("ExportBlock-1-Part-1.zip", &inner)]));
        assert_eq!((s.name.as_str(), s.rows.len()), ("Jobs", 2));
    }

    #[test]
    fn a_workbook_gives_its_sheets_with_days_and_far_cells() {
        const NS: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
        const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
        const PKG: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
        let book = zipped(&[
            (
                "_rels/.rels",
                format!(
                    r#"<Relationships xmlns="{PKG}"><Relationship Id="rId1" Type="{REL}/officeDocument" Target="xl/workbook.xml"/></Relationships>"#
                )
                .as_bytes(),
            ),
            (
                "xl/workbook.xml",
                format!(
                    r#"<workbook xmlns="{NS}" xmlns:r="{REL}"><sheets><sheet name="Jobs" sheetId="1" r:id="rId1"/></sheets></workbook>"#
                )
                .as_bytes(),
            ),
            (
                "xl/_rels/workbook.xml.rels",
                format!(
                    r#"<Relationships xmlns="{PKG}"><Relationship Id="rId1" Type="{REL}/worksheet" Target="worksheets/sheet1.xml"/><Relationship Id="rId2" Type="{REL}/styles" Target="styles.xml"/></Relationships>"#
                )
                .as_bytes(),
            ),
            (
                "xl/styles.xml",
                format!(
                    r#"<styleSheet xmlns="{NS}"><cellXfs count="2"><xf numFmtId="0"/><xf numFmtId="14" applyNumberFormat="1"/></cellXfs></styleSheet>"#
                )
                .as_bytes(),
            ),
            (
                "xl/worksheets/sheet1.xml",
                format!(
                    r#"<worksheet xmlns="{NS}"><sheetData>
                    <row r="1"><c r="A1" t="inlineStr"><is><t>Company</t></is></c><c r="B1" t="inlineStr"><is><t>Sent on</t></is></c></row>
                    <row r="3"><c r="A3" t="inlineStr"><is><t>Acme</t></is></c><c r="B3" s="1"><v>46382</v></c></row>
                    <row r="1048576"><c r="B1048576"><v>1.5</v></c><c r="XFD1048576"><v>1</v></c></row>
                    </sheetData></worksheet>"#
                )
                .as_bytes(),
            ),
        ]);
        let s = one("Follow up.xlsx", &book);
        assert_eq!(s.name, "Follow up");
        assert_eq!(s.columns, ["Company", "Sent on"]);
        assert_eq!(s.rows, [["Acme", "2026-12-26"], ["", "1.5"]]);
        assert_eq!(s.lines, [3, 1_048_576]);
    }
}
