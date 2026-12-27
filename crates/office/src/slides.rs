//! A PowerPoint file from slides. Each one says what it holds (points, columns, figures, a quote, a table,
//! a chart, a picture) and its place on the slide is decided here: the size of the text is the largest that
//! fits, and what fits at no readable size is sent back to be cut in two.

use std::fmt::Write as _;

use serde::Deserialize;

use crate::chart::Chart;
use crate::document::fit;
use crate::look::{Look, Style};
use crate::package::{Links, Package, esc};
use crate::{About, Pictures, Refused, from_the_right, refused};

const MOST: usize = 80;
const WIDTH: i64 = 12_192_000;
const HEIGHT: i64 = 6_858_000;
const SIDE: i64 = 700_000;
const INSIDE: i64 = WIDTH - 2 * SIDE;
const TITLE_TOP: i64 = 420_000;
const TITLE_HIGH: i64 = 900_000;
const TOP: i64 = 1_560_000;
const HIGH: i64 = 4_560_000;
const GAP: i64 = 320_000;
/// A point of text, in the units of the file.
const POINT: i64 = 12_700;
const NAMES: &str = "xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" \
     xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" \
     xmlns:p=\"http://schemas.openxmlformats.org/presentationml/2006/main\"";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SlideKind {
    /// The first slide: its title, large, on a dark background.
    Cover,
    /// The start of a part.
    Section,
    #[default]
    Content,
}

/// A line of a list, with what is under it.
#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum Point {
    Line(String),
    Under { text: String, under: Vec<String> },
}

#[derive(Debug, Clone, Deserialize)]
pub struct Group {
    pub title: String,
    #[serde(default)]
    pub points: Vec<Point>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Number {
    pub value: String,
    pub label: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Quote {
    pub text: String,
    #[serde(default)]
    pub author: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Table {
    pub head: Vec<String>,
    pub rows: Vec<Vec<String>>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Slide {
    #[serde(default)]
    pub kind: SlideKind,
    pub title: String,
    #[serde(default)]
    pub subtitle: Option<String>,
    #[serde(default)]
    pub points: Vec<Point>,
    #[serde(default)]
    pub columns: Vec<Group>,
    #[serde(default)]
    pub numbers: Vec<Number>,
    #[serde(default)]
    pub quote: Option<Quote>,
    #[serde(default)]
    pub table: Option<Table>,
    #[serde(default)]
    pub chart: Option<Chart>,
    #[serde(default)]
    pub picture: Option<String>,
    /// What the picture shows, for who does not see it.
    #[serde(default)]
    pub picture_shows: Option<String>,
    /// What the person says, seen by them alone.
    #[serde(default)]
    pub notes: Option<String>,
}

/// A place on a slide.
#[derive(Clone, Copy)]
struct Place {
    x: i64,
    y: i64,
    w: i64,
    h: i64,
}

impl Place {
    fn xfrm(self, tag: &str) -> String {
        format!(
            "<{tag}><a:off x=\"{}\" y=\"{}\"/><a:ext cx=\"{}\" cy=\"{}\"/></{tag}>",
            self.x, self.y, self.w, self.h
        )
    }

    /// `n` places side by side.
    fn split(self, n: usize) -> Vec<Place> {
        let n = n.max(1) as i64;
        let w = (self.w - GAP * (n - 1)) / n;
        (0..n)
            .map(|i| Place {
                x: self.x + i * (w + GAP),
                w,
                ..self
            })
            .collect()
    }

    fn inside(self, by: i64) -> Place {
        Place {
            x: self.x + by,
            y: self.y + by,
            w: self.w - 2 * by,
            h: self.h - 2 * by,
        }
    }
}

const BODY: Place = Place {
    x: SIDE,
    y: TOP,
    w: INSIDE,
    h: HIGH,
};

fn scheme(c: &str) -> String {
    format!("<a:solidFill><a:schemeClr val=\"{c}\"/></a:solidFill>")
}

fn rgb(c: &str) -> String {
    format!("<a:solidFill><a:srgbClr val=\"{c}\"/></a:solidFill>")
}

/// Black or white, whichever is read on `colour`.
fn on(colour: &str) -> &'static str {
    let part = |i: usize| u32::from_str_radix(colour.get(i..i + 2).unwrap_or("00"), 16).unwrap_or(0);
    if part(0) * 299 + part(2) * 587 + part(4) * 114 > 150_000 {
        "101828"
    } else {
        "FFFFFF"
    }
}

/// How many lines `text` takes at `size` points in a width. An estimate, on the safe side: the fonts of the
/// computer that opens the file are not known.
fn lines(text: &str, size: i64, width: i64) -> i64 {
    let wide: i64 = text
        .chars()
        .map(|c| match c {
            '\u{1100}'..='\u{11ff}'
            | '\u{2e80}'..='\u{9fff}'
            | '\u{ac00}'..='\u{d7ff}'
            | '\u{f900}'..='\u{faff}'
            | '\u{ff00}'..='\u{ff60}' => 100,
            'i' | 'j' | 'l' | 't' | 'f' | 'r' | ' ' | '.' | ',' | ':' | ';' | '\'' | '!' | '|' => 32,
            'm' | 'w' | 'M' | 'W' | '@' | '%' => 86,
            c if c.is_uppercase() => 66,
            _ => 54,
        })
        .sum();
    let line = (width / POINT * 100 / size).max(100);
    // Words are not cut: a line is never full.
    (wide * 108 / 100 + line - 1) / line.max(1)
}

/// One paragraph of a slide.
#[derive(Clone)]
struct Line {
    text: String,
    level: i64,
    bold: bool,
}

fn flat(points: &[Point]) -> Vec<Line> {
    let line = |text: &str, level| Line {
        text: text.trim().to_owned(),
        level,
        bold: false,
    };
    points
        .iter()
        .flat_map(|p| match p {
            Point::Line(t) => vec![line(t, 0)],
            Point::Under { text, under } => std::iter::once(line(text, 0))
                .chain(under.iter().map(|u| line(u, 1)))
                .collect(),
        })
        .filter(|l| !l.text.is_empty())
        .collect()
}

/// The size of a line that is under another is a little smaller.
fn size_at(size: i64, level: i64) -> i64 {
    if level == 0 { size } else { (size - 2).max(12) }
}

fn tall(all: &[Line], size: i64, width: i64) -> i64 {
    all.iter()
        .map(|l| {
            let s = size_at(size, l.level);
            let room = width - (l.level + 1) * 300_000;
            lines(&l.text.replace("**", ""), s, room) * s * POINT * 122 / 100 + s * POINT * 45 / 100
        })
        .sum()
}

/// The largest of `sizes` at which the lines fit in a place.
fn largest(all: &[Line], sizes: &[i64], place: Place) -> Option<i64> {
    sizes.iter().copied().find(|s| tall(all, *s, place.w) <= place.h)
}

/// The runs of a paragraph: `**words**` are bold.
fn runs(text: &str, props: &str, fill: &str, bold: bool, language: &str) -> String {
    let parts: Vec<&str> = text.split("**").collect();
    let marked = parts.len() % 2 == 1;
    let one = |t: &str, b: bool| {
        if t.is_empty() {
            return String::new();
        }
        format!(
            "<a:r><a:rPr lang=\"{language}\" {props}{} dirty=\"0\">{fill}</a:rPr><a:t>{}</a:t></a:r>",
            if b { " b=\"1\"" } else { "" },
            esc(t)
        )
    };
    if marked {
        parts
            .iter()
            .enumerate()
            .map(|(i, t)| one(t, bold || i % 2 == 1))
            .collect()
    } else {
        one(text, bold)
    }
}

struct Writer<'a> {
    style: Style,
    language: &'a str,
    pictures: &'a Pictures,
    /// The number of the slide, for what is said when it does not fit.
    n: usize,
    id: usize,
    shapes: String,
    links: Links,
}

/// How a text is written.
#[derive(Clone, Copy)]
struct Text<'a> {
    size: i64,
    fill: &'a str,
    bold: bool,
    italic: bool,
    align: &'a str,
    anchor: &'a str,
}

impl<'a> Writer<'a> {
    fn too_much<T>(&self, what: &str) -> Result<T, Refused> {
        refused(format!(
            "Slide {} holds too much to be read: {what}. Shorten it, or cut it in two slides.",
            self.n
        ))
    }

    fn new_id(&mut self) -> usize {
        self.id += 1;
        self.id
    }

    fn paragraph(&self, text: &str, t: Text<'_>) -> String {
        let right = from_the_right(text);
        let align = match (t.align, right) {
            ("l", true) => "r",
            (a, _) => a,
        };
        let props = format!(
            "sz=\"{}\"{}",
            t.size * 100,
            if t.italic { " i=\"1\"" } else { "" }
        );
        format!(
            "<a:p><a:pPr algn=\"{align}\"{}><a:buNone/></a:pPr>{}</a:p>",
            if right { " rtl=\"1\"" } else { "" },
            runs(text, &props, t.fill, t.bold, self.language)
        )
    }

    /// A box of text; `holder` when it is one of those of the layout.
    fn text(&mut self, name: &str, holder: &str, place: Place, anchor: &str, paragraphs: &str) {
        let id = self.new_id();
        let _ = write!(
            self.shapes,
            "<p:sp><p:nvSpPr><p:cNvPr id=\"{id}\" name=\"{name} {id}\"/><p:cNvSpPr{}/><p:nvPr>{holder}</p:nvPr></p:nvSpPr>\
             <p:spPr>{}{}</p:spPr><p:txBody><a:bodyPr wrap=\"square\" lIns=\"0\" tIns=\"0\" rIns=\"0\" bIns=\"0\" \
             anchor=\"{anchor}\"><a:noAutofit/></a:bodyPr><a:lstStyle/>{paragraphs}</p:txBody></p:sp>",
            if holder.is_empty() { " txBox=\"1\"" } else { "" },
            place.xfrm("a:xfrm"),
            if holder.is_empty() {
                "<a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom><a:noFill/>"
            } else {
                ""
            },
        );
    }

    fn plain(&mut self, name: &str, holder: &str, place: Place, text: &str, t: Text<'_>) {
        let p = self.paragraph(text, t);
        self.text(name, holder, place, t.anchor, &p);
    }

    /// A shape that says nothing: a card, a bar.
    fn shape(&mut self, kind: &str, place: Place, fill: &str) {
        let id = self.new_id();
        let round = if kind == "roundRect" {
            "<a:avLst><a:gd name=\"adj\" fmla=\"val 5000\"/></a:avLst>"
        } else {
            "<a:avLst/>"
        };
        let _ = write!(
            self.shapes,
            "<p:sp><p:nvSpPr><p:cNvPr id=\"{id}\" name=\"Shape {id}\"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr>{}\
             <a:prstGeom prst=\"{kind}\">{round}</a:prstGeom>{fill}<a:ln><a:noFill/></a:ln></p:spPr><p:txBody><a:bodyPr/>\
             <a:lstStyle/><a:p><a:endParaRPr lang=\"{}\"/></a:p></p:txBody></p:sp>",
            place.xfrm("a:xfrm"),
            self.language
        );
    }

    fn points(&self, all: &[Line], size: i64, accent: &str) -> String {
        all.iter()
            .map(|l| {
                let right = from_the_right(&l.text);
                let indent = 260_000;
                let margin = indent * (l.level + 1);
                let s = size_at(size, l.level);
                let fill = scheme("tx1");
                format!(
                    "<a:p><a:pPr {0}=\"{margin}\" indent=\"-{indent}\" lvl=\"{1}\" algn=\"{2}\"{3}><a:spcAft><a:spcPts val=\"{4}\"/>\
                     </a:spcAft><a:buClr>{accent}</a:buClr><a:buFont typeface=\"Arial\"/><a:buChar char=\"{5}\"/></a:pPr>{6}</a:p>",
                    if right { "marR" } else { "marL" },
                    l.level,
                    if right { "r" } else { "l" },
                    if right { " rtl=\"1\"" } else { "" },
                    s * 45,
                    if l.level == 0 { "•" } else { "–" },
                    runs(&l.text, &format!("sz=\"{}\"", s * 100), &fill, l.bold, self.language)
                )
            })
            .collect()
    }

    fn list(&mut self, points: &[Point], place: Place, sizes: &[i64], holder: &str) -> Result<(), Refused> {
        let all = flat(points);
        if all.is_empty() {
            return Ok(());
        }
        let Some(size) = largest(&all, sizes, place) else {
            return self.too_much("its points do not fit, even in a small size");
        };
        let xml = self.points(&all, size, "<a:schemeClr val=\"accent1\"/>");
        self.text("Points", holder, place, "t", &xml);
        Ok(())
    }

    fn columns(&mut self, groups: &[Group], place: Place) -> Result<(), Refused> {
        if !(2..=4).contains(&groups.len()) {
            return refused(format!("Slide {}: columns are two to four.", self.n));
        }
        let places = place.split(groups.len());
        let pad = 230_000;
        let all: Vec<Vec<Line>> = groups.iter().map(|g| flat(&g.points)).collect();
        // The same size in every column.
        let body = |p: Place| {
            let i = p.inside(pad);
            Place {
                y: i.y + 560_000,
                h: i.h - 560_000,
                ..i
            }
        };
        let size = all
            .iter()
            .zip(&places)
            .map(|(l, p)| largest(l, &[20, 18, 16, 14, 13, 12], body(*p)))
            .collect::<Option<Vec<_>>>()
            .and_then(|s| s.into_iter().min());
        let Some(size) = size else {
            return self.too_much("the points of a column do not fit, even in a small size");
        };
        for (i, ((g, l), p)) in groups.iter().zip(&all).zip(places).enumerate() {
            let accent = format!("accent{}", i % 6 + 1);
            self.shape("roundRect", p, &scheme("bg2"));
            self.shape("rect", Place { h: 60_000, ..p }, &scheme(&accent));
            let inner = p.inside(pad);
            let head = [22, 20, 18, 16, 14]
                .into_iter()
                .find(|s| lines(&g.title, *s, inner.w) == 1)
                .unwrap_or(14);
            let fill = scheme(&accent);
            self.plain(
                "Column",
                "",
                Place { h: 460_000, ..inner },
                &g.title,
                Text {
                    size: head,
                    fill: &fill,
                    bold: true,
                    italic: false,
                    align: "l",
                    anchor: "ctr",
                },
            );
            if !l.is_empty() {
                let xml = self.points(l, size, &format!("<a:schemeClr val=\"{accent}\"/>"));
                self.text("Points", "", body(p), "t", &xml);
            }
        }
        Ok(())
    }

    fn numbers(&mut self, all: &[Number], place: Place) -> Result<(), Refused> {
        if all.len() > 6 {
            return self.too_much("six numbers at most");
        }
        let a_row = if all.len() == 4 { 4 } else { 3.min(all.len()) };
        let rows = all.len().div_ceil(a_row) as i64;
        let h = ((place.h - GAP * (rows - 1)) / rows).min(2_300_000);
        let muted = rgb(self.style.muted);
        for (r, row) in all.chunks(a_row).enumerate() {
            let line = Place {
                y: place.y + r as i64 * (h + GAP),
                h,
                ..place
            };
            for (i, (n, p)) in row.iter().zip(line.split(a_row)).enumerate() {
                let accent = scheme(&format!("accent{}", (r * a_row + i) % 6 + 1));
                self.shape("roundRect", p, &scheme("bg2"));
                let inner = p.inside(200_000);
                let size = [54, 48, 40, 34, 28, 24, 20, 16]
                    .into_iter()
                    .find(|s| lines(&n.value, *s, inner.w) == 1)
                    .unwrap_or(16);
                let half = inner.h * 55 / 100;
                self.plain(
                    "Number",
                    "",
                    Place { h: half, ..inner },
                    &n.value,
                    Text {
                        size,
                        fill: &accent,
                        bold: true,
                        italic: false,
                        align: "ctr",
                        anchor: "b",
                    },
                );
                let label = Place {
                    y: inner.y + half + 60_000,
                    h: inner.h - half - 60_000,
                    ..inner
                };
                let Some(size) = [18, 16, 14, 12]
                    .into_iter()
                    .find(|s| lines(&n.label, *s, label.w) * s * POINT * 122 / 100 <= label.h)
                else {
                    return self.too_much("the words under a number are too long");
                };
                self.plain(
                    "Label",
                    "",
                    label,
                    &n.label,
                    Text {
                        size,
                        fill: &muted,
                        bold: false,
                        italic: false,
                        align: "ctr",
                        anchor: "t",
                    },
                );
            }
        }
        Ok(())
    }

    fn quote(&mut self, q: &Quote, place: Place) -> Result<(), Refused> {
        let inner = Place {
            x: place.x + 900_000,
            w: place.w - 1_800_000,
            h: place.h - 900_000,
            y: place.y + 200_000,
        };
        let Some(size) = [34, 30, 26, 22, 20]
            .into_iter()
            .find(|s| lines(&q.text, *s, inner.w) * s * POINT * 122 / 100 <= inner.h)
        else {
            return self.too_much("the quote is too long");
        };
        self.shape(
            "rect",
            Place {
                x: place.x + 500_000,
                y: inner.y,
                w: 70_000,
                h: inner.h,
            },
            &scheme("accent1"),
        );
        let (ink, muted) = (scheme("tx1"), rgb(self.style.muted));
        self.plain(
            "Quote",
            "",
            inner,
            &q.text,
            Text {
                size,
                fill: &ink,
                bold: false,
                italic: true,
                align: "l",
                anchor: "ctr",
            },
        );
        if let Some(author) = q.author.as_deref().map(str::trim).filter(|a| !a.is_empty()) {
            self.plain(
                "Author",
                "",
                Place {
                    y: inner.y + inner.h + 150_000,
                    h: 450_000,
                    ..inner
                },
                author,
                Text {
                    size: 18,
                    fill: &muted,
                    bold: true,
                    italic: false,
                    align: "l",
                    anchor: "t",
                },
            );
        }
        Ok(())
    }

    fn table(&mut self, t: &Table, place: Place) -> Result<(), Refused> {
        let columns = t.head.len();
        if columns == 0 || t.rows.is_empty() {
            return refused(format!("Slide {}: a table needs a head and rows.", self.n));
        }
        if let Some(r) = t.rows.iter().find(|r| r.len() != columns) {
            return refused(format!(
                "Slide {}: a row of the table has {} cells and its head {columns}.",
                self.n,
                r.len()
            ));
        }
        if columns > 8 {
            return self.too_much("a table of a slide has eight columns at most");
        }
        let all: Vec<&Vec<String>> = std::iter::once(&t.head).chain(&t.rows).collect();
        let weights: Vec<i64> = (0..columns)
            .map(|i| {
                all.iter()
                    .map(|r| r[i].chars().count())
                    .max()
                    .unwrap_or(1)
                    .clamp(6, 40) as i64
            })
            .collect();
        let total: i64 = weights.iter().sum();
        let widths: Vec<i64> = weights.iter().map(|w| place.w * w / total).collect();
        let (across, down) = (100_000, 60_000);
        let high = |size: i64| -> Vec<i64> {
            all.iter()
                .map(|r| {
                    let most = r
                        .iter()
                        .zip(&widths)
                        .map(|(c, w)| lines(c, size, w - 2 * across).max(1))
                        .max()
                        .unwrap_or(1);
                    most * size * POINT * 122 / 100 + 2 * down
                })
                .collect()
        };
        let Some((size, mut heights)) = [18, 16, 14, 12, 11]
            .into_iter()
            .map(|s| (s, high(s)))
            .find(|(_, h)| h.iter().sum::<i64>() <= place.h)
        else {
            return self.too_much("the table does not fit, even in a small size");
        };
        // A short table breathes.
        let spare = (place.h - heights.iter().sum::<i64>()) / heights.len() as i64;
        for h in &mut heights {
            *h += spare.min(150_000);
        }
        let id = self.new_id();
        let mut xml = String::new();
        for w in &widths {
            let _ = write!(xml, "<a:gridCol w=\"{w}\"/>");
        }
        xml.push_str("</a:tblGrid>");
        let head_ink = rgb(on(self.style.accents[0]));
        let ink = scheme("tx1");
        let amounts: Vec<bool> = (0..columns)
            .map(|i| {
                t.rows.iter().all(|r| {
                    r[i].trim()
                        .chars()
                        .next()
                        .is_none_or(|c| c.is_ascii_digit() || "+-−€$£".contains(c))
                })
            })
            .collect();
        for (r, (row, h)) in all.iter().zip(&heights).enumerate() {
            let _ = write!(xml, "<a:tr h=\"{h}\">");
            for (i, cell) in row.iter().enumerate() {
                let p = self.paragraph(
                    cell,
                    Text {
                        size,
                        fill: if r == 0 { &head_ink } else { &ink },
                        bold: r == 0,
                        italic: false,
                        align: if amounts[i] { "r" } else { "l" },
                        anchor: "ctr",
                    },
                );
                let fill = scheme(match r {
                    0 => "accent1",
                    r if r % 2 == 0 => "bg2",
                    _ => "bg1",
                });
                let edge = |side: &str| format!("<a:{side} w=\"0\"><a:noFill/></a:{side}>");
                let _ = write!(
                    xml,
                    "<a:tc><a:txBody><a:bodyPr/><a:lstStyle/>{p}</a:txBody><a:tcPr marL=\"{across}\" marR=\"{across}\" \
                     marT=\"{down}\" marB=\"{down}\" anchor=\"ctr\">{}{}{}<a:lnB w=\"9525\">{}</a:lnB>{fill}</a:tcPr></a:tc>",
                    edge("lnL"),
                    edge("lnR"),
                    edge("lnT"),
                    rgb(self.style.line)
                );
            }
            xml.push_str("</a:tr>");
        }
        let right = if from_the_right(&t.head.concat()) {
            " rtl=\"1\""
        } else {
            ""
        };
        let place = Place {
            h: heights.iter().sum(),
            ..place
        };
        let _ = write!(
            self.shapes,
            "<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id=\"{id}\" name=\"Table {id}\"/><p:cNvGraphicFramePr>\
             <a:graphicFrameLocks noGrp=\"1\"/></p:cNvGraphicFramePr><p:nvPr/></p:nvGraphicFramePr>{}<a:graphic>\
             <a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/table\"><a:tbl>\
             <a:tblPr firstRow=\"1\" bandRow=\"1\"{right}/><a:tblGrid>{xml}</a:tbl></a:graphicData></a:graphic></p:graphicFrame>",
            place.xfrm("p:xfrm")
        );
        Ok(())
    }

    fn picture(
        &mut self,
        name: &str,
        shows: &str,
        place: Place,
        package: &mut Package,
    ) -> Result<(), Refused> {
        let Some(picture) = self.pictures.get(name) else {
            return refused(format!(
                "Slide {}: the picture “{name}” is not one of Files. Give file:ID, with the id of a PNG or JPEG \
                 file from find_files.",
                self.n
            ));
        };
        let file = package.picture("ppt", picture)?;
        let rid = self.links.part("image", &format!("../media/{file}"));
        let (w, h) = fit(picture, place.w as u64, place.h as u64);
        // A small picture grows to its place: a slide is seen from afar.
        let grow = (place.w as u64 * 100 / w)
            .min(place.h as u64 * 100 / h)
            .clamp(100, 300);
        let (w, h) = ((w * grow / 100) as i64, (h * grow / 100) as i64);
        let at = Place {
            x: place.x + (place.w - w) / 2,
            y: place.y + (place.h - h) / 2,
            w,
            h,
        };
        let id = self.new_id();
        let _ = write!(
            self.shapes,
            "<p:pic><p:nvPicPr><p:cNvPr id=\"{id}\" name=\"Picture {id}\" descr=\"{}\"/><p:cNvPicPr>\
             <a:picLocks noChangeAspect=\"1\"/></p:cNvPicPr><p:nvPr/></p:nvPicPr><p:blipFill><a:blip r:embed=\"{rid}\"/>\
             <a:stretch><a:fillRect/></a:stretch></p:blipFill><p:spPr>{}<a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom>\
             </p:spPr></p:pic>",
            esc(shows),
            at.xfrm("a:xfrm")
        );
        Ok(())
    }

    fn chart(
        &mut self,
        chart: &Chart,
        title: &str,
        place: Place,
        package: &mut Package,
    ) -> Result<(), Refused> {
        chart
            .check()
            .map_err(|e| Refused(format!("Slide {}: {e}", self.n)))?;
        let n = self.n;
        let path = format!("ppt/charts/chart{n}.xml");
        package.part(
            &path,
            "officedocument.drawingml.chart",
            &chart.xml(&self.style, self.language),
        )?;
        let mut links = Links::default();
        links.part("package", &format!("../embeddings/numbers{n}.xlsx"));
        package.links(&path, &links)?;
        package.bytes(&format!("ppt/embeddings/numbers{n}.xlsx"), &chart.workbook()?)?;
        let rid = self.links.part("chart", &format!("../charts/chart{n}.xml"));
        let id = self.new_id();
        let _ = write!(
            self.shapes,
            "<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id=\"{id}\" name=\"Chart {id}\" descr=\"{}\"/><p:cNvGraphicFramePr/>\
             <p:nvPr/></p:nvGraphicFramePr>{}<a:graphic><a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/chart\">\
             <c:chart xmlns:c=\"http://schemas.openxmlformats.org/drawingml/2006/chart\" r:id=\"{rid}\"/></a:graphicData>\
             </a:graphic></p:graphicFrame>",
            esc(title),
            place.xfrm("p:xfrm")
        );
        Ok(())
    }

    fn slide(&mut self, s: &Slide, package: &mut Package) -> Result<(), Refused> {
        let title = s.title.trim();
        if title.is_empty() {
            return refused(format!("Slide {} has no title.", self.n));
        }
        let subtitle = s.subtitle.as_deref().map(str::trim).filter(|t| !t.is_empty());
        if s.kind != SlideKind::Content {
            let cover = s.kind == SlideKind::Cover;
            let place = holder_place(s.kind, true);
            let Some(size) = [48, 44, 40, 36, 32, 28]
                .into_iter()
                .find(|z| lines(title, *z, place.w) * z * POINT * 110 / 100 <= place.h)
            else {
                return self.too_much("its title is too long");
            };
            let white = rgb("FFFFFF");
            self.plain(
                "Title",
                if cover {
                    "<p:ph type=\"ctrTitle\"/>"
                } else {
                    "<p:ph type=\"title\"/>"
                },
                place,
                title,
                Text {
                    size,
                    fill: &white,
                    bold: true,
                    italic: false,
                    align: "l",
                    anchor: "b",
                },
            );
            if let Some(t) = subtitle {
                let place = holder_place(s.kind, false);
                let Some(size) = [24, 22, 20, 18, 16]
                    .into_iter()
                    .find(|z| lines(t, *z, place.w) * z * POINT * 122 / 100 <= place.h)
                else {
                    return self.too_much("its subtitle is too long");
                };
                let pale = rgb("D5DDEA");
                self.plain(
                    "Subtitle",
                    if cover {
                        "<p:ph type=\"subTitle\" idx=\"1\"/>"
                    } else {
                        "<p:ph type=\"body\" idx=\"1\"/>"
                    },
                    place,
                    t,
                    Text {
                        size,
                        fill: &pale,
                        bold: false,
                        italic: false,
                        align: "l",
                        anchor: "t",
                    },
                );
            }
            return Ok(());
        }
        let ink = scheme("tx1");
        let place = Place {
            x: SIDE,
            y: TITLE_TOP,
            w: INSIDE,
            h: TITLE_HIGH,
        };
        let Some(size) = [32, 28, 26, 24, 22, 20]
            .into_iter()
            .find(|z| lines(title, *z, place.w) * z * POINT * 115 / 100 <= place.h)
        else {
            return self.too_much("its title is too long");
        };
        self.plain(
            "Title",
            "<p:ph type=\"title\"/>",
            place,
            title,
            Text {
                size,
                fill: &ink,
                bold: true,
                italic: false,
                align: "l",
                anchor: "ctr",
            },
        );
        let mut body = BODY;
        if let Some(t) = subtitle {
            let muted = rgb(self.style.muted);
            if lines(t, 18, body.w) > 1 {
                return self.too_much("its subtitle is longer than a line");
            }
            self.plain(
                "Subtitle",
                "",
                Place {
                    h: 380_000,
                    y: body.y - 160_000,
                    ..body
                },
                t,
                Text {
                    size: 18,
                    fill: &muted,
                    bold: false,
                    italic: false,
                    align: "l",
                    anchor: "t",
                },
            );
            body = Place {
                y: body.y + 340_000,
                h: body.h - 340_000,
                ..body
            };
        }
        let held = [
            !s.columns.is_empty(),
            !s.numbers.is_empty(),
            s.quote.is_some(),
            s.table.is_some(),
            s.chart.is_some(),
            s.picture.is_some(),
        ];
        let held = held.iter().filter(|h| **h).count();
        if held > 1 {
            return refused(format!(
                "Slide {}: one of columns, numbers, quote, table, chart and picture, with points beside if needed.",
                self.n
            ));
        }
        if held == 0 {
            if s.points.is_empty() {
                return refused(format!(
                    "Slide {} holds nothing but its title: give it points, or make it a section.",
                    self.n
                ));
            }
            return self.list(&s.points, body, &[24, 22, 20, 18, 16, 14], "<p:ph idx=\"1\"/>");
        }
        let sizes = [22, 20, 18, 16, 14];
        let under = !s.numbers.is_empty() || !s.columns.is_empty() || s.quote.is_some();
        let place = if s.points.is_empty() {
            body
        } else if under {
            let h = body.h * 56 / 100;
            let rest = Place {
                y: body.y + h + GAP,
                h: body.h - h - GAP,
                ..body
            };
            self.list(&s.points, rest, &sizes, "<p:ph idx=\"1\"/>")?;
            Place { h, ..body }
        } else {
            // What is shown gets a little more room than what is said of it.
            let w = body.w * 42 / 100;
            self.list(&s.points, Place { w, ..body }, &sizes, "<p:ph idx=\"1\"/>")?;
            Place {
                x: body.x + w + GAP,
                w: body.w - w - GAP,
                ..body
            }
        };
        if !s.columns.is_empty() {
            self.columns(&s.columns, place)?;
        } else if !s.numbers.is_empty() {
            self.numbers(&s.numbers, place)?;
        } else if let Some(q) = &s.quote {
            self.quote(q, place)?;
        } else if let Some(t) = &s.table {
            self.table(t, place)?;
        } else if let Some(c) = &s.chart {
            self.chart(c, title, place, package)?;
        } else if let Some(p) = &s.picture {
            self.picture(p, s.picture_shows.as_deref().unwrap_or(title), place, package)?;
        }
        Ok(())
    }
}

/// Where the title of a dark slide is, and what is under it.
fn holder_place(kind: SlideKind, title: bool) -> Place {
    let x = if kind == SlideKind::Cover {
        1_000_000
    } else {
        1_200_000
    };
    let w = 8_800_000;
    if title {
        Place {
            x,
            y: 1_500_000,
            w,
            h: 2_100_000,
        }
    } else {
        Place {
            x,
            y: 3_900_000,
            w,
            h: 1_100_000,
        }
    }
}

const EMPTY_TREE: &str = "<p:nvGrpSpPr><p:cNvPr id=\"1\" name=\"\"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm>\
     <a:off x=\"0\" y=\"0\"/><a:ext cx=\"0\" cy=\"0\"/><a:chOff x=\"0\" y=\"0\"/><a:chExt cx=\"0\" cy=\"0\"/></a:xfrm></p:grpSpPr>";

fn number_of_slide(id: usize, muted: &str, language: &str, n: &str) -> String {
    format!(
        "<p:sp><p:nvSpPr><p:cNvPr id=\"{id}\" name=\"Slide number {id}\"/><p:cNvSpPr><a:spLocks noGrp=\"1\"/></p:cNvSpPr>\
         <p:nvPr><p:ph type=\"sldNum\" sz=\"quarter\" idx=\"12\"/></p:nvPr></p:nvSpPr><p:spPr>{}</p:spPr><p:txBody>\
         <a:bodyPr lIns=\"0\" rIns=\"0\" anchor=\"ctr\"/><a:lstStyle/><a:p><a:pPr algn=\"r\"/>\
         <a:fld id=\"{{B6F15528-21DE-4FAA-801E-634DDDAF4B2B}}\" type=\"slidenum\"><a:rPr lang=\"{language}\" sz=\"1200\">{}</a:rPr>\
         <a:t>{n}</a:t></a:fld></a:p></p:txBody></p:sp>",
        Place {
            x: WIDTH - SIDE - 900_000,
            y: 6_330_000,
            w: 900_000,
            h: 300_000
        }
        .xfrm("a:xfrm"),
        rgb(muted)
    )
}

/// A place of a layout, which a new slide made from it offers.
fn holder(
    (id, name): (usize, &str),
    ph: &str,
    place: Place,
    size: i64,
    fill: &str,
    anchor: &str,
    bold: bool,
) -> String {
    format!(
        "<p:sp><p:nvSpPr><p:cNvPr id=\"{id}\" name=\"{name}\"/><p:cNvSpPr><a:spLocks noGrp=\"1\"/></p:cNvSpPr><p:nvPr>\
         <p:ph {ph}/></p:nvPr></p:nvSpPr><p:spPr>{}</p:spPr><p:txBody><a:bodyPr lIns=\"0\" tIns=\"0\" rIns=\"0\" bIns=\"0\" \
         anchor=\"{anchor}\"><a:normAutofit/></a:bodyPr><a:lstStyle><a:lvl1pPr><a:defRPr sz=\"{}\" b=\"{}\">{fill}</a:defRPr>\
         </a:lvl1pPr></a:lstStyle><a:p><a:r><a:rPr lang=\"en\"/><a:t>{name}</a:t></a:r></a:p></p:txBody></p:sp>",
        place.xfrm("a:xfrm"),
        size * 100,
        u8::from(bold)
    )
}

fn drawn(id: usize, kind: &str, place: Place, fill: &str) -> String {
    format!(
        "<p:sp><p:nvSpPr><p:cNvPr id=\"{id}\" name=\"Shape {id}\"/><p:cNvSpPr/><p:nvPr userDrawn=\"1\"/></p:nvSpPr><p:spPr>{}\
         <a:prstGeom prst=\"{kind}\"><a:avLst/></a:prstGeom>{fill}<a:ln><a:noFill/></a:ln></p:spPr></p:sp>",
        place.xfrm("a:xfrm")
    )
}

fn layout(kind: SlideKind) -> String {
    let veil = |c: &str, alpha: u32| {
        format!(
            "<a:solidFill><a:schemeClr val=\"{c}\"><a:alpha val=\"{alpha}\"/></a:schemeClr></a:solidFill>"
        )
    };
    let dark = format!("<p:bg><p:bgPr>{}<a:effectLst/></p:bgPr></p:bg>", scheme("tx2"));
    let white = rgb("FFFFFF");
    let pale = rgb("D5DDEA");
    let (kind_name, name, back, shapes) = match kind {
        SlideKind::Cover => (
            "title",
            "Title slide",
            dark.as_str(),
            [
                drawn(
                    2,
                    "ellipse",
                    Place {
                        x: 8_900_000,
                        y: 3_300_000,
                        w: 5_200_000,
                        h: 5_200_000,
                    },
                    &veil("accent1", 55_000),
                ),
                drawn(
                    3,
                    "ellipse",
                    Place {
                        x: 10_300_000,
                        y: -1_500_000,
                        w: 3_400_000,
                        h: 3_400_000,
                    },
                    &veil("accent2", 40_000),
                ),
                drawn(
                    4,
                    "rect",
                    Place {
                        x: 1_000_000,
                        y: 3_710_000,
                        w: 900_000,
                        h: 55_000,
                    },
                    &scheme("accent1"),
                ),
                holder(
                    (5, "Title"),
                    "type=\"ctrTitle\"",
                    holder_place(kind, true),
                    44,
                    &white,
                    "b",
                    true,
                ),
                holder(
                    (6, "Subtitle"),
                    "type=\"subTitle\" idx=\"1\"",
                    holder_place(kind, false),
                    22,
                    &pale,
                    "t",
                    false,
                ),
            ]
            .concat(),
        ),
        SlideKind::Section => (
            "secHead",
            "Section",
            dark.as_str(),
            [
                drawn(
                    2,
                    "rect",
                    Place {
                        x: 0,
                        y: 0,
                        w: 360_000,
                        h: HEIGHT,
                    },
                    &scheme("accent1"),
                ),
                holder(
                    (3, "Title"),
                    "type=\"title\"",
                    holder_place(kind, true),
                    40,
                    &white,
                    "b",
                    true,
                ),
                holder(
                    (4, "Text"),
                    "type=\"body\" idx=\"1\"",
                    holder_place(kind, false),
                    22,
                    &pale,
                    "t",
                    false,
                ),
            ]
            .concat(),
        ),
        SlideKind::Content => (
            "obj",
            "Title and content",
            "",
            [
                drawn(
                    2,
                    "rect",
                    Place {
                        x: 0,
                        y: TITLE_TOP + 150_000,
                        w: 200_000,
                        h: TITLE_HIGH - 300_000,
                    },
                    &scheme("accent1"),
                ),
                holder(
                    (3, "Title"),
                    "type=\"title\"",
                    Place {
                        x: SIDE,
                        y: TITLE_TOP,
                        w: INSIDE,
                        h: TITLE_HIGH,
                    },
                    32,
                    &scheme("tx1"),
                    "ctr",
                    true,
                ),
                holder((4, "Content"), "idx=\"1\"", BODY, 22, &scheme("tx1"), "t", false),
            ]
            .concat(),
        ),
    };
    format!(
        "<p:sldLayout {NAMES} type=\"{kind_name}\" preserve=\"1\"><p:cSld name=\"{name}\">{back}<p:spTree>{EMPTY_TREE}{shapes}\
         </p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sldLayout>"
    )
}

const COLOUR_MAP: &str = "<p:clrMap bg1=\"lt1\" tx1=\"dk1\" bg2=\"lt2\" tx2=\"dk2\" accent1=\"accent1\" accent2=\"accent2\" \
     accent3=\"accent3\" accent4=\"accent4\" accent5=\"accent5\" accent6=\"accent6\" hlink=\"hlink\" folHlink=\"folHlink\"/>";

fn master(s: &Style) -> String {
    let mut body = String::new();
    for level in 1..=5i64 {
        let _ = write!(
            body,
            "<a:lvl{level}pPr marL=\"{}\" indent=\"-260000\" algn=\"l\"><a:spcAft><a:spcPts val=\"800\"/></a:spcAft><a:buClr>\
             <a:schemeClr val=\"accent1\"/></a:buClr><a:buFont typeface=\"Arial\"/><a:buChar char=\"{}\"/><a:defRPr sz=\"{}\">{}\
             <a:latin typeface=\"+mn-lt\"/></a:defRPr></a:lvl{level}pPr>",
            260_000 * level,
            if level == 1 { "•" } else { "–" },
            2_200 - 200 * (level - 1),
            scheme("tx1")
        );
    }
    let ink = scheme("tx1");
    format!(
        "<p:sldMaster {NAMES}><p:cSld><p:bg><p:bgPr>{}<a:effectLst/></p:bgPr></p:bg><p:spTree>{EMPTY_TREE}{}{}{}</p:spTree></p:cSld>\
         {COLOUR_MAP}<p:sldLayoutIdLst><p:sldLayoutId id=\"2147483649\" r:id=\"rId1\"/><p:sldLayoutId id=\"2147483650\" r:id=\"rId2\"/>\
         <p:sldLayoutId id=\"2147483651\" r:id=\"rId3\"/></p:sldLayoutIdLst><p:txStyles><p:titleStyle><a:lvl1pPr algn=\"l\"><a:buNone/>\
         <a:defRPr sz=\"3200\" b=\"1\">{ink}<a:latin typeface=\"+mj-lt\"/></a:defRPr></a:lvl1pPr></p:titleStyle><p:bodyStyle>{body}\
         </p:bodyStyle><p:otherStyle><a:lvl1pPr><a:defRPr sz=\"1800\">{ink}<a:latin typeface=\"+mn-lt\"/></a:defRPr></a:lvl1pPr>\
         </p:otherStyle></p:txStyles></p:sldMaster>",
        scheme("bg1"),
        holder(
            (2, "Title"),
            "type=\"title\"",
            Place {
                x: SIDE,
                y: TITLE_TOP,
                w: INSIDE,
                h: TITLE_HIGH
            },
            32,
            &ink,
            "ctr",
            true
        ),
        holder((3, "Text"), "type=\"body\" idx=\"1\"", BODY, 22, &ink, "t", false),
        number_of_slide(4, s.muted, "en", "‹#›"),
    )
}

fn theme(s: &Style) -> String {
    let colour = |name: &str, c: &str| format!("<a:{name}><a:srgbClr val=\"{c}\"/></a:{name}>");
    let mut colours = [("dk1", s.ink), ("lt1", s.paper), ("dk2", s.deep), ("lt2", s.soft)]
        .map(|(n, c)| colour(n, c))
        .concat();
    for (i, c) in s.accents.iter().enumerate() {
        colours.push_str(&colour(&format!("accent{}", i + 1), c));
    }
    colours.push_str(&colour("hlink", s.accents[0]));
    colours.push_str(&colour("folHlink", s.accents[3]));
    let font = |tag: &str, f: &str| {
        format!("<a:{tag}><a:latin typeface=\"{f}\"/><a:ea typeface=\"\"/><a:cs typeface=\"\"/></a:{tag}>")
    };
    let fill = "<a:solidFill><a:schemeClr val=\"phClr\"/></a:solidFill>";
    let line = format!("<a:ln w=\"9525\">{fill}</a:ln>");
    let effect = "<a:effectStyle><a:effectLst/></a:effectStyle>";
    format!(
        "<a:theme xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" name=\"Bragnan\"><a:themeElements>\
         <a:clrScheme name=\"Bragnan\">{colours}</a:clrScheme><a:fontScheme name=\"Bragnan\">{}{}</a:fontScheme>\
         <a:fmtScheme name=\"Bragnan\"><a:fillStyleLst>{fill}{fill}{fill}</a:fillStyleLst><a:lnStyleLst>{line}{line}{line}</a:lnStyleLst>\
         <a:effectStyleLst>{effect}{effect}{effect}</a:effectStyleLst><a:bgFillStyleLst>{fill}{fill}{fill}</a:bgFillStyleLst>\
         </a:fmtScheme></a:themeElements></a:theme>",
        font("majorFont", s.headings),
        font("minorFont", s.body)
    )
}

/// What the person says, under a small view of the slide.
fn notes(text: &str, language: &str) -> String {
    let paragraphs: String = text
        .lines()
        .map(|l| {
            let right = if from_the_right(l) {
                "<a:pPr algn=\"r\" rtl=\"1\"/>"
            } else {
                ""
            };
            if l.trim().is_empty() {
                format!("<a:p><a:endParaRPr lang=\"{language}\"/></a:p>")
            } else {
                format!(
                    "<a:p>{right}<a:r><a:rPr lang=\"{language}\"/><a:t>{}</a:t></a:r></a:p>",
                    esc(l)
                )
            }
        })
        .collect();
    format!(
        "<p:notes {NAMES}><p:cSld><p:spTree>{EMPTY_TREE}<p:sp><p:nvSpPr><p:cNvPr id=\"2\" name=\"Slide\"/><p:cNvSpPr>\
         <a:spLocks noGrp=\"1\" noRot=\"1\" noChangeAspect=\"1\"/></p:cNvSpPr><p:nvPr><p:ph type=\"sldImg\"/></p:nvPr></p:nvSpPr>\
         <p:spPr/></p:sp><p:sp><p:nvSpPr><p:cNvPr id=\"3\" name=\"Notes\"/><p:cNvSpPr><a:spLocks noGrp=\"1\"/></p:cNvSpPr><p:nvPr>\
         <p:ph type=\"body\" idx=\"1\"/></p:nvPr></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:lstStyle/>{paragraphs}</p:txBody></p:sp>\
         </p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:notes>"
    )
}

fn notes_master() -> String {
    format!(
        "<p:notesMaster {NAMES}><p:cSld><p:bg><p:bgPr><a:solidFill><a:srgbClr val=\"FFFFFF\"/></a:solidFill><a:effectLst/></p:bgPr></p:bg>\
         <p:spTree>{EMPTY_TREE}<p:sp><p:nvSpPr><p:cNvPr id=\"2\" name=\"Slide\"/><p:cNvSpPr><a:spLocks noGrp=\"1\" noRot=\"1\" \
         noChangeAspect=\"1\"/></p:cNvSpPr><p:nvPr><p:ph type=\"sldImg\" idx=\"2\"/></p:nvPr></p:nvSpPr><p:spPr>{}\
         <a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom><a:noFill/></p:spPr></p:sp><p:sp><p:nvSpPr><p:cNvPr id=\"3\" name=\"Notes\"/>\
         <p:cNvSpPr><a:spLocks noGrp=\"1\"/></p:cNvSpPr><p:nvPr><p:ph type=\"body\" sz=\"quarter\" idx=\"3\"/></p:nvPr></p:nvSpPr>\
         <p:spPr>{}<a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></p:spPr><p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r>\
         <a:rPr lang=\"en\"/><a:t>Notes</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld>{COLOUR_MAP}<p:notesStyle><a:lvl1pPr>\
         <a:defRPr sz=\"1200\"><a:solidFill><a:srgbClr val=\"1F2937\"/></a:solidFill></a:defRPr></a:lvl1pPr></p:notesStyle></p:notesMaster>",
        Place {
            x: 685_800,
            y: 1_143_000,
            w: 5_486_400,
            h: 3_086_100
        }
        .xfrm("a:xfrm"),
        Place {
            x: 685_800,
            y: 4_400_550,
            w: 5_486_400,
            h: 3_600_450
        }
        .xfrm("a:xfrm")
    )
}

pub(crate) fn write(
    slides: &[Slide],
    look: Look,
    about: &About,
    pictures: &Pictures,
) -> Result<Vec<u8>, Refused> {
    if slides.is_empty() || slides.len() > MOST {
        return refused(format!("A presentation has 1 to {MOST} slides."));
    }
    let style = look.style();
    let language = if about.language.is_empty() {
        "en".to_owned()
    } else {
        esc(&about.language)
    };
    let mut package = Package::new();
    let kind = |s: &str| format!("officedocument.presentationml.{s}");
    let theme_type = "officedocument.theme";

    let layouts = [SlideKind::Cover, SlideKind::Section, SlideKind::Content];
    let mut of_master = Links::default();
    for (i, l) in layouts.iter().enumerate() {
        let path = format!("ppt/slideLayouts/slideLayout{}.xml", i + 1);
        package.part(&path, &kind("slideLayout"), &layout(*l))?;
        let mut links = Links::default();
        links.part("slideMaster", "../slideMasters/slideMaster1.xml");
        package.links(&path, &links)?;
        of_master.part(
            "slideLayout",
            &format!("../slideLayouts/slideLayout{}.xml", i + 1),
        );
    }
    of_master.part("theme", "../theme/theme1.xml");
    let path = "ppt/slideMasters/slideMaster1.xml";
    package.part(path, &kind("slideMaster"), &master(&style))?;
    package.links(path, &of_master)?;
    package.part("ppt/theme/theme1.xml", theme_type, &theme(&style))?;

    let mut main = Links::default();
    let master_id = main.part("slideMaster", "slideMasters/slideMaster1.xml");
    let noted = |s: &Slide| {
        s.notes
            .as_deref()
            .map(str::trim)
            .filter(|n| !n.is_empty())
            .map(str::to_owned)
    };
    let mut notes_list = String::new();
    if slides.iter().any(|s| noted(s).is_some()) {
        let path = "ppt/notesMasters/notesMaster1.xml";
        package.part(path, &kind("notesMaster"), &notes_master())?;
        let mut links = Links::default();
        links.part("theme", "../theme/theme2.xml");
        package.links(path, &links)?;
        package.part("ppt/theme/theme2.xml", theme_type, &theme(&Look::Plain.style()))?;
        let id = main.part("notesMaster", "notesMasters/notesMaster1.xml");
        notes_list = format!("<p:notesMasterIdLst><p:notesMasterId r:id=\"{id}\"/></p:notesMasterIdLst>");
    }
    let mut list = String::new();
    for (i, s) in slides.iter().enumerate() {
        let n = i + 1;
        let mut w = Writer {
            style,
            language: &language,
            pictures,
            n,
            id: 1,
            shapes: String::new(),
            links: Links::default(),
        };
        let l = layouts.iter().position(|l| *l == s.kind).unwrap_or(2) + 1;
        w.links
            .part("slideLayout", &format!("../slideLayouts/slideLayout{l}.xml"));
        w.slide(s, &mut package)?;
        if s.kind == SlideKind::Content {
            let id = w.new_id();
            w.shapes
                .push_str(&number_of_slide(id, style.muted, &language, &n.to_string()));
        }
        let path = format!("ppt/slides/slide{n}.xml");
        if let Some(text) = noted(s) {
            let at = format!("ppt/notesSlides/notesSlide{n}.xml");
            package.part(&at, &kind("notesSlide"), &notes(&text, &language))?;
            let mut links = Links::default();
            links.part("notesMaster", "../notesMasters/notesMaster1.xml");
            links.part("slide", &format!("../slides/slide{n}.xml"));
            package.links(&at, &links)?;
            w.links
                .part("notesSlide", &format!("../notesSlides/notesSlide{n}.xml"));
        }
        package.part(
            &path,
            &kind("slide"),
            &format!(
                "<p:sld {NAMES}><p:cSld><p:spTree>{EMPTY_TREE}{}</p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sld>",
                w.shapes
            ),
        )?;
        package.links(&path, &w.links)?;
        let id = main.part("slide", &format!("slides/slide{n}.xml"));
        let _ = write!(list, "<p:sldId id=\"{}\" r:id=\"{id}\"/>", 255 + n);
    }
    let path = "ppt/presentation.xml";
    package.part(
        path,
        &kind("presentation.main"),
        &format!(
            "<p:presentation {NAMES} saveSubsetFonts=\"1\"><p:sldMasterIdLst><p:sldMasterId id=\"2147483648\" r:id=\"{master_id}\"/>\
             </p:sldMasterIdLst>{notes_list}<p:sldIdLst>{list}</p:sldIdLst><p:sldSz cx=\"{WIDTH}\" cy=\"{HEIGHT}\"/>\
             <p:notesSz cx=\"6858000\" cy=\"9144000\"/><p:defaultTextStyle><a:lvl1pPr><a:defRPr sz=\"1800\">\
             <a:latin typeface=\"+mn-lt\"/></a:defRPr></a:lvl1pPr></p:defaultTextStyle></p:presentation>"
        ),
    )?;
    main.part("theme", "theme/theme1.xml");
    package.links(path, &main)?;
    package.finish(path, about)
}
