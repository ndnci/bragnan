//! A Word file from a text in Markdown: headings, lists, tables, quotes, code, links and pictures become
//! what Word calls them (styles, numbering, a table of contents), so that the file is easy to go on with.

use std::fmt::Write as _;

use pulldown_cmark::{Alignment, CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd};
use serde::Deserialize;

use crate::look::{Look, Style};
use crate::package::{Links, Package, esc};
use crate::{About, Picture, Pictures, Refused, from_the_right, refused};

/// A line on its own that starts a new page.
const NEW_PAGE: &str = "<!-- page -->";
/// Pictures are 96 points an inch, and a file counts 914 400 units an inch.
const PIXEL: u64 = 9_525;
const MM: u64 = 36_000;
const MONO: &str = "Consolas";

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Document {
    /// The whole text, in Markdown. A first line in `#` is the title of the document.
    pub text: String,
    #[serde(default)]
    pub subtitle: Option<String>,
    /// The title on a page of its own.
    #[serde(default)]
    pub cover: bool,
    /// A table of contents before the text.
    #[serde(default)]
    pub contents: bool,
    #[serde(default)]
    pub landscape: bool,
}

fn options() -> Options {
    Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS
}

/// The pictures a text shows, as it names them.
pub(crate) fn pictures(text: &str) -> Vec<String> {
    Parser::new_ext(text, options())
        .filter_map(|e| match e {
            Event::Start(Tag::Image { dest_url, .. }) => Some(dest_url.into_string()),
            _ => None,
        })
        .collect()
}

#[derive(Default)]
struct Cell {
    runs: String,
    text: String,
}

#[derive(Default)]
struct TableOf {
    align: Vec<Alignment>,
    rows: Vec<Vec<Cell>>,
}

struct List {
    /// The numbering of an ordered list; none for points.
    number: Option<usize>,
    /// The next paragraph is the first of its item, which carries the mark.
    fresh: bool,
}

struct Heading {
    level: usize,
    text: String,
}

struct Writer<'a> {
    style: Style,
    pictures: &'a Pictures,
    package: &'a mut Package,
    links: Links,
    body: String,
    /// What the paragraph being written holds, and its words alone.
    runs: String,
    text: String,
    bold: usize,
    italic: usize,
    struck: usize,
    /// One for each link being written: whether it leads somewhere.
    linked: Vec<bool>,
    lists: Vec<List>,
    /// Where each ordered list starts, by its numbering.
    starts: Vec<(usize, u64)>,
    quoted: usize,
    /// The item being written is one to tick.
    ticked: bool,
    table: Option<TableOf>,
    code: Option<String>,
    /// The picture being read: its description is not text of the paragraph.
    picture: Option<(String, String)>,
    shown: usize,
    headings: Vec<Heading>,
    /// How much a level of heading goes up when the only `#` is the title.
    up: usize,
    /// The widest a picture and a table can be, in units and in twentieths of a point.
    widest: u64,
    tallest: u64,
    twips: usize,
}

/// `text` as one run, with the marks in `props`.
fn run(text: &str, props: &str) -> String {
    if text.is_empty() {
        return String::new();
    }
    let right = if from_the_right(text) { "<w:rtl/>" } else { "" };
    let props = if props.is_empty() && right.is_empty() {
        String::new()
    } else {
        format!("<w:rPr>{props}{right}</w:rPr>")
    };
    format!(
        "<w:r>{props}<w:t xml:space=\"preserve\">{}</w:t></w:r>",
        esc(text)
    )
}

/// A paragraph; `props` are its own, in the order of the format, without the direction.
fn paragraph(style: &str, before: &str, after: &str, runs: &str, text: &str) -> String {
    let direction = if from_the_right(text) { "<w:bidi/>" } else { "" };
    format!("<w:p><w:pPr><w:pStyle w:val=\"{style}\"/>{before}{direction}{after}</w:pPr>{runs}</w:p>")
}

fn leads(address: &str) -> bool {
    let lower = address.to_ascii_lowercase();
    ["https://", "http://", "mailto:"]
        .iter()
        .any(|s| lower.starts_with(s))
}

/// Whether what is in a cell is an amount, so that a column of them is aligned as numbers are.
fn is_amount(text: &str) -> bool {
    let t = text.trim();
    t.chars().any(|c| c.is_ascii_digit())
        && t.chars()
            .all(|c| c.is_ascii_digit() || " \u{a0}\u{202f}.,+-−%€$£¥".contains(c))
}

impl Writer<'_> {
    fn marks(&self) -> String {
        let mut p = String::new();
        if self.linked.last() == Some(&true) {
            p.push_str("<w:rStyle w:val=\"Hyperlink\"/>");
        }
        if self.bold > 0 {
            p.push_str("<w:b/><w:bCs/>");
        }
        if self.italic > 0 {
            p.push_str("<w:i/><w:iCs/>");
        }
        if self.struck > 0 {
            p.push_str("<w:strike/>");
        }
        p
    }

    fn write(&mut self, text: &str) {
        if let Some(code) = &mut self.code {
            code.push_str(text);
        } else if let Some((_, about)) = &mut self.picture {
            about.push_str(text);
        } else {
            self.runs.push_str(&run(text, &self.marks()));
            self.text.push_str(text);
        }
    }

    /// Ends the paragraph being written, if it holds something.
    fn end_paragraph(&mut self, style: &str) {
        if self.runs.is_empty() || self.table.is_some() {
            return;
        }
        let (runs, text) = (std::mem::take(&mut self.runs), std::mem::take(&mut self.text));
        let depth = self.lists.len();
        let quoted = self.quoted > 0;
        let ticked = std::mem::take(&mut self.ticked);
        let xml = match self.lists.last_mut() {
            Some(list) if style == "Normal" => {
                let level = depth.min(9) - 1;
                if list.fresh {
                    list.fresh = false;
                    // Its box is its mark: no other one before it.
                    if ticked {
                        let indent = format!("<w:ind w:left=\"{}\" w:hanging=\"300\"/>", 360 * (level + 1));
                        self.body
                            .push_str(&paragraph("ListParagraph", "", &indent, &runs, &text));
                        return;
                    }
                    let id = list.number.map_or(1, |n| n + 2);
                    let mark =
                        format!("<w:numPr><w:ilvl w:val=\"{level}\"/><w:numId w:val=\"{id}\"/></w:numPr>");
                    paragraph("ListParagraph", &mark, "", &runs, &text)
                } else {
                    let indent = format!("<w:ind w:left=\"{}\"/>", 360 * (level + 1));
                    paragraph("ListParagraph", "", &indent, &runs, &text)
                }
            }
            _ if quoted && style == "Normal" => paragraph("Quote", "", "", &runs, &text),
            _ => paragraph(style, "", "", &runs, &text),
        };
        self.body.push_str(&xml);
    }

    fn heading(&mut self, level: usize) {
        let level = level.saturating_sub(self.up).clamp(1, 4);
        if self.runs.is_empty() {
            return;
        }
        let at = self.headings.len();
        let runs = format!(
            "<w:bookmarkStart w:id=\"{at}\" w:name=\"_Toc{at:04}\"/>{}<w:bookmarkEnd w:id=\"{at}\"/>",
            std::mem::take(&mut self.runs)
        );
        let text = std::mem::take(&mut self.text);
        self.body
            .push_str(&paragraph(&format!("Heading{level}"), "", "", &runs, &text));
        self.headings.push(Heading { level, text });
    }

    fn show(&mut self, name: &str, about: &str) -> Result<(), Refused> {
        let Some(picture) = self.pictures.get(name) else {
            return refused(format!(
                "The picture “{name}” is not one of Files. Write ![what it shows](file:ID) with the id of a \
                 PNG or JPEG file from find_files."
            ));
        };
        let xml = self.drawing(picture, about)?;
        self.runs.push_str(&xml);
        Ok(())
    }

    fn drawing(&mut self, picture: &Picture, about: &str) -> Result<String, Refused> {
        let file = self.package.picture("word", picture)?;
        let id = self.links.part("image", &format!("media/{file}"));
        self.shown += 1;
        let (n, about) = (self.shown, esc(about));
        let (w, h) = fit(picture, self.widest, self.tallest);
        Ok(format!(
            "<w:r><w:drawing><wp:inline distT=\"0\" distB=\"0\" distL=\"0\" distR=\"0\"><wp:extent cx=\"{w}\" cy=\"{h}\"/>\
             <wp:docPr id=\"{n}\" name=\"Picture {n}\" descr=\"{about}\"/><a:graphic><a:graphicData \
             uri=\"http://schemas.openxmlformats.org/drawingml/2006/picture\"><pic:pic><pic:nvPicPr>\
             <pic:cNvPr id=\"{n}\" name=\"{file}\" descr=\"{about}\"/><pic:cNvPicPr/></pic:nvPicPr><pic:blipFill>\
             <a:blip r:embed=\"{id}\"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill><pic:spPr><a:xfrm>\
             <a:off x=\"0\" y=\"0\"/><a:ext cx=\"{w}\" cy=\"{h}\"/></a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/>\
             </a:prstGeom></pic:spPr></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r>"
        ))
    }

    fn end_table(&mut self) {
        let Some(table) = self.table.take() else { return };
        let columns = table.rows.iter().map(Vec::len).max().unwrap_or(0);
        if columns == 0 {
            return;
        }
        let weight = |i: usize| {
            table
                .rows
                .iter()
                .filter_map(|r| r.get(i))
                .map(|c| c.text.chars().count())
                .max()
                .unwrap_or(0)
                .clamp(6, 45)
        };
        let weights: Vec<usize> = (0..columns).map(weight).collect();
        let total: usize = weights.iter().sum();
        let widths: Vec<usize> = weights.iter().map(|w| self.twips * w / total).collect();
        let amounts: Vec<bool> = (0..columns)
            .map(|i| {
                let mut cells = table
                    .rows
                    .iter()
                    .skip(1)
                    .filter_map(|r| r.get(i))
                    .filter(|c| !c.text.trim().is_empty())
                    .peekable();
                cells.peek().is_some() && cells.all(|c| is_amount(&c.text))
            })
            .collect();
        let from_right = table.rows.iter().flatten().any(|c| from_the_right(&c.text));
        let mut xml = format!(
            "<w:tbl><w:tblPr><w:tblStyle w:val=\"TableGrid\"/>{}<w:tblW w:w=\"{}\" w:type=\"dxa\"/>\
             <w:tblLayout w:type=\"fixed\"/><w:tblLook w:val=\"0420\" w:firstRow=\"1\" w:lastRow=\"0\" \
             w:firstColumn=\"0\" w:lastColumn=\"0\" w:noHBand=\"0\" w:noVBand=\"1\"/></w:tblPr><w:tblGrid>",
            if from_right { "<w:bidiVisual/>" } else { "" },
            widths.iter().sum::<usize>()
        );
        for w in &widths {
            let _ = write!(xml, "<w:gridCol w:w=\"{w}\"/>");
        }
        xml.push_str("</w:tblGrid>");
        for (r, row) in table.rows.iter().enumerate() {
            let head = r == 0;
            xml.push_str("<w:tr><w:trPr><w:cantSplit/>");
            if head {
                xml.push_str("<w:tblHeader/>");
            }
            xml.push_str("</w:trPr>");
            let fill = match (head, r % 2) {
                (true, _) => self.style.accents[0],
                (false, 0) => self.style.soft,
                _ => self.style.paper,
            };
            for i in 0..columns {
                let nothing = Cell::default();
                let cell = row.get(i).unwrap_or(&nothing);
                let align = match table.align.get(i) {
                    Some(Alignment::Center) => "center",
                    Some(Alignment::Right) => "right",
                    Some(Alignment::Left) => "left",
                    _ if amounts[i] => "right",
                    _ => "left",
                };
                let _ = write!(
                    xml,
                    "<w:tc><w:tcPr><w:tcW w:w=\"{}\" w:type=\"dxa\"/><w:shd w:val=\"clear\" w:color=\"auto\" \
                     w:fill=\"{fill}\"/><w:vAlign w:val=\"center\"/></w:tcPr>{}</w:tc>",
                    widths[i],
                    paragraph(
                        if head { "TableHead" } else { "TableText" },
                        "",
                        &format!("<w:jc w:val=\"{align}\"/>"),
                        &cell.runs,
                        &cell.text
                    )
                );
            }
            xml.push_str("</w:tr>");
        }
        xml.push_str("</w:tbl>");
        // Two tables in a row would become one, and a page cannot end with one.
        xml.push_str("<w:p><w:pPr><w:pStyle w:val=\"AfterTable\"/></w:pPr></w:p>");
        self.body.push_str(&xml);
    }

    fn end_code(&mut self) {
        let Some(code) = self.code.take() else { return };
        let mut runs = String::new();
        for (i, line) in code.trim_end_matches('\n').split('\n').enumerate() {
            if i > 0 {
                runs.push_str("<w:r><w:br/></w:r>");
            }
            runs.push_str(&run(line, ""));
        }
        self.body.push_str(&paragraph("Code", "", "", &runs, ""));
    }

    fn event(&mut self, event: Event<'_>) -> Result<(), Refused> {
        match event {
            Event::Start(tag) => match tag {
                Tag::List(start) => {
                    self.end_paragraph("Normal");
                    let number = start.map(|from| {
                        self.starts.push((self.lists.len().min(8), from));
                        self.starts.len() - 1
                    });
                    self.lists.push(List { number, fresh: false });
                }
                Tag::Item => {
                    if let Some(l) = self.lists.last_mut() {
                        l.fresh = true;
                    }
                }
                Tag::BlockQuote(_) => self.quoted += 1,
                Tag::CodeBlock(CodeBlockKind::Fenced(_) | CodeBlockKind::Indented) => {
                    self.end_paragraph("Normal");
                    self.code = Some(String::new());
                }
                Tag::Table(align) => {
                    self.table = Some(TableOf {
                        align,
                        rows: Vec::new(),
                    });
                }
                Tag::TableHead | Tag::TableRow => {
                    if let Some(t) = &mut self.table {
                        t.rows.push(Vec::new());
                    }
                }
                Tag::Strong => self.bold += 1,
                Tag::Emphasis => self.italic += 1,
                Tag::Strikethrough => self.struck += 1,
                Tag::Link { dest_url, .. } => {
                    let good = leads(&dest_url);
                    if good {
                        let id = self.links.web(&dest_url);
                        let _ = write!(self.runs, "<w:hyperlink r:id=\"{id}\" w:history=\"1\">");
                    }
                    self.linked.push(good);
                }
                Tag::Image { dest_url, .. } => self.picture = Some((dest_url.into_string(), String::new())),
                _ => {}
            },
            Event::End(tag) => match tag {
                TagEnd::Paragraph => self.end_paragraph("Normal"),
                TagEnd::Heading(level) => self.heading(level as usize),
                TagEnd::Item => {
                    self.end_paragraph("Normal");
                    // An item that held nothing of its own.
                    if let Some(l) = self.lists.last_mut() {
                        l.fresh = false;
                    }
                }
                TagEnd::List(_) => {
                    self.lists.pop();
                }
                TagEnd::BlockQuote(_) => self.quoted = self.quoted.saturating_sub(1),
                TagEnd::CodeBlock => self.end_code(),
                TagEnd::TableCell => {
                    let cell = Cell {
                        runs: std::mem::take(&mut self.runs),
                        text: std::mem::take(&mut self.text),
                    };
                    if let Some(row) = self.table.as_mut().and_then(|t| t.rows.last_mut()) {
                        row.push(cell);
                    }
                }
                TagEnd::Table => self.end_table(),
                TagEnd::Strong => self.bold = self.bold.saturating_sub(1),
                TagEnd::Emphasis => self.italic = self.italic.saturating_sub(1),
                TagEnd::Strikethrough => self.struck = self.struck.saturating_sub(1),
                TagEnd::Link => {
                    if self.linked.pop() == Some(true) {
                        self.runs.push_str("</w:hyperlink>");
                    }
                }
                TagEnd::Image => {
                    if let Some((name, about)) = self.picture.take() {
                        self.show(&name, &about)?;
                    }
                }
                _ => {}
            },
            Event::Text(t) => self.write(&t),
            // What looks like HTML in a text is text, but for the line that starts a page.
            Event::InlineHtml(t) if t.trim() != NEW_PAGE => self.write(&t),
            Event::Html(t) | Event::InlineHtml(t) => {
                if t.trim() == NEW_PAGE {
                    self.end_paragraph("Normal");
                    self.body
                        .push_str("<w:p><w:r><w:br w:type=\"page\"/></w:r></w:p>");
                } else {
                    self.write(t.trim_end_matches('\n'));
                    if self.lists.is_empty() && self.table.is_none() {
                        self.end_paragraph("Normal");
                    }
                }
            }
            Event::Code(t) => {
                // One style at most in a run: a link keeps its own.
                let props = match self.linked.last() {
                    Some(true) => self.marks(),
                    _ => format!("<w:rStyle w:val=\"CodeInText\"/>{}", self.marks()),
                };
                self.runs.push_str(&run(&t, &props));
                self.text.push_str(&t);
            }
            Event::SoftBreak => self.write(" "),
            Event::HardBreak => {
                self.runs.push_str("<w:r><w:br/></w:r>");
                self.text.push(' ');
            }
            Event::Rule => self
                .body
                .push_str("<w:p><w:pPr><w:pStyle w:val=\"Rule\"/></w:pPr></w:p>"),
            Event::TaskListMarker(done) => {
                self.ticked = true;
                self.write(if done { "☑ " } else { "☐ " });
            }
            _ => {}
        }
        Ok(())
    }
}

/// The size a picture is shown at: its own, or what fits.
pub(crate) fn fit(picture: &Picture, widest: u64, tallest: u64) -> (u64, u64) {
    let (w, h) = (
        u64::from(picture.width.max(1)) * PIXEL,
        u64::from(picture.height.max(1)) * PIXEL,
    );
    let (mut fw, mut fh) = (w, h);
    if fw > widest {
        (fw, fh) = (widest, h * widest / w);
    }
    if fh > tallest {
        (fw, fh) = (w * tallest / h, tallest);
    }
    (fw.max(1), fh.max(1))
}

/// The title a text starts with, and what comes after it.
fn titled(text: &str) -> (Option<String>, &str) {
    let mut parser = Parser::new_ext(text, options()).into_offset_iter();
    let Some((
        Event::Start(Tag::Heading {
            level: HeadingLevel::H1,
            ..
        }),
        range,
    )) = parser.next()
    else {
        return (None, text);
    };
    let title: String = parser
        .take_while(|(e, _)| !matches!(e, Event::End(TagEnd::Heading(_))))
        .filter_map(|(e, _)| match e {
            Event::Text(t) | Event::Code(t) => Some(t.into_string()),
            _ => None,
        })
        .collect();
    (Some(title), &text[range.end..])
}

pub(crate) fn write(
    document: &Document,
    look: Look,
    about: &About,
    pictures: &Pictures,
) -> Result<Vec<u8>, Refused> {
    let style = look.on_paper();
    let (title, text) = titled(&document.text);
    if text.trim().is_empty() && title.is_none() {
        return refused("The document has no text.");
    }
    let mut package = Package::new();
    let has_h1 = Parser::new_ext(text, options()).any(|e| {
        matches!(
            e,
            Event::Start(Tag::Heading {
                level: HeadingLevel::H1,
                ..
            })
        )
    });
    let (widest, tallest, twips) = if document.landscape {
        (247 * MM, 130 * MM, 14_004)
    } else {
        (160 * MM, 200 * MM, 9_072)
    };
    let mut w = Writer {
        style,
        pictures,
        package: &mut package,
        links: Links::default(),
        body: String::new(),
        runs: String::new(),
        text: String::new(),
        bold: 0,
        italic: 0,
        struck: 0,
        linked: Vec::new(),
        lists: Vec::new(),
        starts: Vec::new(),
        quoted: 0,
        ticked: false,
        table: None,
        code: None,
        picture: None,
        shown: 0,
        headings: Vec::new(),
        up: usize::from(title.is_some() && !has_h1),
        widest,
        tallest,
        twips,
    };
    let styles = w.links.part("styles", "styles.xml");
    let numbering = w.links.part("numbering", "numbering.xml");
    let settings = w.links.part("settings", "settings.xml");
    let footer = w.links.part("footer", "footer1.xml");
    debug_assert!([styles, numbering, settings].iter().all(|id| !id.is_empty()));
    for event in Parser::new_ext(text, options()) {
        w.event(event)?;
    }
    w.end_paragraph("Normal");

    let subtitle = document
        .subtitle
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let mut front = String::new();
    if document.cover {
        front.push_str("<w:p><w:pPr><w:pStyle w:val=\"CoverSpace\"/></w:pPr></w:p>");
    }
    let shown_title = title
        .as_deref()
        .or(document.cover.then_some(about.title.as_str()));
    if let Some(t) = shown_title {
        front.push_str(&paragraph("Title", "", "", &run(t, ""), t));
    }
    if let Some(s) = subtitle {
        front.push_str(&paragraph("Subtitle", "", "", &run(s, ""), s));
    }
    let new_page = "<w:p><w:r><w:br w:type=\"page\"/></w:r></w:p>";
    if document.cover {
        front.push_str(new_page);
    }
    let listed: Vec<(usize, &Heading)> = w
        .headings
        .iter()
        .enumerate()
        .filter(|(_, h)| h.level <= 3)
        .collect();
    if document.contents && !listed.is_empty() {
        // Filled in already, so that it is there in every program; Word adds the pages when asked to update it.
        let last = listed.len() - 1;
        for (i, (at, h)) in listed.iter().enumerate() {
            let mut runs = String::new();
            if i == 0 {
                runs.push_str(
                    "<w:r><w:fldChar w:fldCharType=\"begin\"/></w:r><w:r><w:instrText xml:space=\"preserve\"> \
                     TOC \\o \"1-3\" \\h \\z \\u </w:instrText></w:r><w:r><w:fldChar w:fldCharType=\"separate\"/></w:r>",
                );
            }
            let _ = write!(
                runs,
                "<w:hyperlink w:anchor=\"_Toc{at:04}\" w:history=\"1\">{}</w:hyperlink>",
                run(&h.text, "")
            );
            if i == last {
                runs.push_str("<w:r><w:fldChar w:fldCharType=\"end\"/></w:r>");
            }
            front.push_str(&paragraph(&format!("TOC{}", h.level), "", "", &runs, &h.text));
        }
        front.push_str(new_page);
    }
    let (page_w, page_h, orient) = if document.landscape {
        (16_838, 11_906, " w:orient=\"landscape\"")
    } else {
        (11_906, 16_838, "")
    };
    let xml = format!(
        "<w:document xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\" \
         xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" \
         xmlns:wp=\"http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing\" \
         xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" \
         xmlns:pic=\"http://schemas.openxmlformats.org/drawingml/2006/picture\"><w:body>{front}{}<w:sectPr>\
         <w:footerReference w:type=\"default\" r:id=\"{footer}\"/><w:pgSz w:w=\"{page_w}\" w:h=\"{page_h}\"{orient}/>\
         <w:pgMar w:top=\"1417\" w:right=\"1417\" w:bottom=\"1417\" w:left=\"1417\" w:header=\"708\" w:footer=\"708\" \
         w:gutter=\"0\"/>{}</w:sectPr></w:body></w:document>",
        w.body,
        if document.cover { "<w:titlePg/>" } else { "" }
    );
    let (links, starts) = (w.links, w.starts);
    let main = "word/document.xml";
    package.part(main, "officedocument.wordprocessingml.document.main", &xml)?;
    package.links(main, &links)?;
    package.part(
        "word/styles.xml",
        "officedocument.wordprocessingml.styles",
        &styles_xml(&style, &about.language),
    )?;
    package.part(
        "word/numbering.xml",
        "officedocument.wordprocessingml.numbering",
        &numbering_xml(&starts, &style),
    )?;
    package.part(
        "word/settings.xml",
        "officedocument.wordprocessingml.settings",
        "<w:settings xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\">\
         <w:defaultTabStop w:val=\"708\"/><w:compat><w:compatSetting w:name=\"compatibilityMode\" \
         w:uri=\"http://schemas.microsoft.com/office/word\" w:val=\"15\"/></w:compat></w:settings>",
    )?;
    package.part(
        "word/footer1.xml",
        "officedocument.wordprocessingml.footer",
        "<w:ftr xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"><w:p><w:pPr>\
         <w:pStyle w:val=\"Footer\"/></w:pPr><w:r><w:fldChar w:fldCharType=\"begin\"/></w:r><w:r>\
         <w:instrText xml:space=\"preserve\"> PAGE </w:instrText></w:r><w:r><w:fldChar w:fldCharType=\"separate\"/>\
         </w:r><w:r><w:t>1</w:t></w:r><w:r><w:fldChar w:fldCharType=\"end\"/></w:r></w:p></w:ftr>",
    )?;
    package.finish(main, about)
}

fn numbering_xml(starts: &[(usize, u64)], style: &Style) -> String {
    let mut levels = [String::new(), String::new()];
    for level in 0..9 {
        let indent = 360 * (level + 1);
        let mark = ["•", "◦", "▪"][level % 3];
        let count = ["decimal", "lowerLetter", "lowerRoman"][level % 3];
        let place = format!(
            "<w:lvlJc w:val=\"left\"/><w:pPr><w:ind w:left=\"{indent}\" w:hanging=\"360\"/></w:pPr>\
             <w:rPr><w:color w:val=\"{}\"/></w:rPr></w:lvl>",
            style.accents[0]
        );
        let open = format!("<w:lvl w:ilvl=\"{level}\"><w:start w:val=\"1\"/>");
        let _ = write!(
            levels[0],
            "{open}<w:numFmt w:val=\"bullet\"/><w:lvlText w:val=\"{mark}\"/>{place}"
        );
        let _ = write!(
            levels[1],
            "{open}<w:numFmt w:val=\"{count}\"/><w:lvlText w:val=\"%{}.\"/>{place}",
            level + 1
        );
    }
    let mut out = format!(
        "<w:numbering xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\">\
         <w:abstractNum w:abstractNumId=\"0\"><w:multiLevelType w:val=\"hybridMultilevel\"/>{}</w:abstractNum>\
         <w:abstractNum w:abstractNumId=\"1\"><w:multiLevelType w:val=\"multilevel\"/>{}</w:abstractNum>\
         <w:num w:numId=\"1\"><w:abstractNumId w:val=\"0\"/></w:num>",
        levels[0], levels[1]
    );
    // Each numbered list counts on its own, from the number it says.
    for (i, (level, from)) in starts.iter().enumerate() {
        let _ = write!(
            out,
            "<w:num w:numId=\"{}\"><w:abstractNumId w:val=\"1\"/><w:lvlOverride w:ilvl=\"{level}\">\
             <w:startOverride w:val=\"{}\"/></w:lvlOverride></w:num>",
            i + 2,
            (*from).min(30_000)
        );
    }
    out.push_str("</w:numbering>");
    out
}

fn styles_xml(s: &Style, language: &str) -> String {
    let accent = s.accents[0];
    let fonts = |f: &str| format!("<w:rFonts w:ascii=\"{f}\" w:hAnsi=\"{f}\" w:cs=\"{f}\"/>");
    let size = |half: u32| format!("<w:sz w:val=\"{half}\"/><w:szCs w:val=\"{half}\"/>");
    let color = |c: &str| format!("<w:color w:val=\"{c}\"/>");
    let of = |id: &str, name: &str, para: &str, text: &str| {
        format!(
            "<w:style w:type=\"paragraph\" w:styleId=\"{id}\"><w:name w:val=\"{name}\"/><w:basedOn w:val=\"Normal\"/>\
             <w:next w:val=\"Normal\"/><w:qFormat/><w:pPr>{para}</w:pPr><w:rPr>{text}</w:rPr></w:style>"
        )
    };
    let bold = "<w:b/><w:bCs/>";
    let head = |level: u32, half: u32, before: u32| {
        of(
            &format!("Heading{level}"),
            &format!("heading {level}"),
            &format!(
                "<w:keepNext/><w:keepLines/><w:spacing w:before=\"{before}\" w:after=\"100\"/><w:outlineLvl w:val=\"{}\"/>",
                level - 1
            ),
            &format!(
                "{}{bold}{}{}",
                fonts(s.headings),
                color(if level < 3 { accent } else { s.ink }),
                size(half)
            ),
        )
    };
    let side = |name: &str, width: u32, space: u32, c: &str| {
        format!("<w:{name} w:val=\"single\" w:sz=\"{width}\" w:space=\"{space}\" w:color=\"{c}\"/>")
    };
    let mut out = format!(
        "<w:styles xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"><w:docDefaults>\
         <w:rPrDefault><w:rPr>{}{}{}<w:lang w:val=\"{}\"/></w:rPr></w:rPrDefault><w:pPrDefault><w:pPr>\
         <w:spacing w:after=\"140\" w:line=\"276\" w:lineRule=\"auto\"/></w:pPr></w:pPrDefault></w:docDefaults>\
         <w:style w:type=\"paragraph\" w:default=\"1\" w:styleId=\"Normal\"><w:name w:val=\"Normal\"/><w:qFormat/></w:style>",
        fonts(s.body),
        color(s.ink),
        size(22),
        esc(if language.is_empty() { "en" } else { language }),
    );
    out.push_str(&of(
        "Title",
        "Title",
        "<w:spacing w:before=\"0\" w:after=\"80\" w:line=\"240\" w:lineRule=\"auto\"/>",
        &format!("{}{bold}{}{}", fonts(s.headings), color(s.deep), size(56)),
    ));
    out.push_str(&of(
        "Subtitle",
        "Subtitle",
        "<w:spacing w:before=\"0\" w:after=\"320\"/>",
        &format!("{}{}", color(s.muted), size(28)),
    ));
    out.push_str(&of(
        "CoverSpace",
        "Cover space",
        "<w:spacing w:before=\"4200\" w:after=\"0\"/>",
        "",
    ));
    for (level, half, before) in [(1, 34, 400), (2, 27, 300), (3, 24, 240), (4, 22, 200)] {
        out.push_str(&head(level, half, before));
    }
    out.push_str(&of(
        "ListParagraph",
        "List Paragraph",
        "<w:spacing w:after=\"60\"/>",
        "",
    ));
    out.push_str(&of(
        "Quote",
        "Quote",
        &format!(
            "<w:pBdr>{}</w:pBdr><w:ind w:left=\"360\"/>",
            side("left", 18, 12, accent)
        ),
        &format!("<w:i/><w:iCs/>{}", color(s.muted)),
    ));
    out.push_str(&of(
        "Code",
        "Code",
        &format!(
            "<w:shd w:val=\"clear\" w:color=\"auto\" w:fill=\"{}\"/><w:spacing w:before=\"200\" w:after=\"200\" \
             w:line=\"252\" w:lineRule=\"auto\"/><w:ind w:left=\"120\" w:right=\"120\"/>",
            s.soft
        ),
        &format!("{}{}", fonts(MONO), size(19)),
    ));
    out.push_str(&of(
        "Rule",
        "Rule",
        &format!(
            "<w:pBdr>{}</w:pBdr><w:spacing w:after=\"200\"/>",
            side("bottom", 6, 1, s.line)
        ),
        "",
    ));
    out.push_str(&of(
        "TableText",
        "Table text",
        "<w:spacing w:before=\"50\" w:after=\"50\" w:line=\"240\" w:lineRule=\"auto\"/>",
        &size(20),
    ));
    out.push_str(&of(
        "TableHead",
        "Table head",
        "<w:keepNext/><w:spacing w:before=\"70\" w:after=\"70\" w:line=\"240\" w:lineRule=\"auto\"/>",
        &format!("{bold}{}{}", color("FFFFFF"), size(20)),
    ));
    out.push_str(&of(
        "AfterTable",
        "After table",
        "<w:spacing w:after=\"60\" w:line=\"200\" w:lineRule=\"auto\"/>",
        &size(12),
    ));
    out.push_str(&of(
        "Footer",
        "footer",
        "<w:jc w:val=\"center\"/>",
        &format!("{}{}", color(s.muted), size(18)),
    ));
    for level in 1..=3u32 {
        out.push_str(&of(
            &format!("TOC{level}"),
            &format!("toc {level}"),
            &format!(
                "<w:spacing w:after=\"80\"/><w:ind w:left=\"{}\"/>",
                280 * (level - 1)
            ),
            if level == 1 { bold } else { "" },
        ));
    }
    let _ = write!(
        out,
        "<w:style w:type=\"character\" w:styleId=\"Hyperlink\"><w:name w:val=\"Hyperlink\"/><w:rPr>{}<w:u w:val=\"single\"/>\
         </w:rPr></w:style><w:style w:type=\"character\" w:customStyle=\"1\" w:styleId=\"CodeInText\"><w:name w:val=\"Code in text\"/>\
         <w:rPr>{}<w:shd w:val=\"clear\" w:color=\"auto\" w:fill=\"{}\"/></w:rPr></w:style>\
         <w:style w:type=\"table\" w:default=\"1\" w:styleId=\"TableNormal\"><w:name w:val=\"Normal Table\"/><w:tblPr>\
         <w:tblInd w:w=\"0\" w:type=\"dxa\"/><w:tblCellMar><w:top w:w=\"0\" w:type=\"dxa\"/><w:left w:w=\"108\" w:type=\"dxa\"/>\
         <w:bottom w:w=\"0\" w:type=\"dxa\"/><w:right w:w=\"108\" w:type=\"dxa\"/></w:tblCellMar></w:tblPr></w:style>\
         <w:style w:type=\"table\" w:styleId=\"TableGrid\"><w:name w:val=\"Table Grid\"/><w:basedOn w:val=\"TableNormal\"/>\
         <w:tblPr><w:tblBorders>{}{}{}</w:tblBorders></w:tblPr></w:style></w:styles>",
        color(accent),
        fonts(MONO),
        s.soft,
        side("top", 4, 0, s.line),
        side("bottom", 4, 0, s.line),
        side("insideH", 4, 0, s.line),
    );
    out
}
