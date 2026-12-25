// Not a character. cspell:ignore fffe
//! The archive of an Office file: its parts, their types and the relationships between them.

use std::fmt::Write as _;
use std::io::{Cursor, Write as _};

use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use zip::write::SimpleFileOptions;

use crate::{About, Picture, Refused};

pub(crate) const HEAD: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";
const OFFICE: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const PACKAGE: &str = "http://schemas.openxmlformats.org/package/2006";

/// A text inside XML. The characters XML has no way to write are left out.
pub(crate) fn esc(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 8);
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\t' | '\n' | '\r' => out.push(c),
            c if c < ' ' || matches!(c, '\u{fffe}' | '\u{ffff}') => {}
            c => out.push(c),
        }
    }
    out
}

/// The relationships of one part, numbered `rId1`, `rId2`…
#[derive(Default)]
pub(crate) struct Links(String, usize);

impl Links {
    fn push(&mut self, kind: &str, target: &str, outside: bool) -> String {
        self.1 += 1;
        let _ = write!(
            self.0,
            "<Relationship Id=\"rId{}\" Type=\"{kind}\" Target=\"{}\"{}/>",
            self.1,
            esc(target),
            if outside { " TargetMode=\"External\"" } else { "" }
        );
        format!("rId{}", self.1)
    }

    /// Another part of the file: `kind` is the last word of its type.
    pub fn part(&mut self, kind: &str, target: &str) -> String {
        self.push(&format!("{OFFICE}/{kind}"), target, false)
    }

    /// An address of the web, opened when somebody presses it.
    pub fn web(&mut self, address: &str) -> String {
        self.push(&format!("{OFFICE}/hyperlink"), address, true)
    }

    fn xml(&self) -> String {
        format!(
            "{HEAD}<Relationships xmlns=\"{PACKAGE}/relationships\">{}</Relationships>",
            self.0
        )
    }
}

pub(crate) struct Package {
    zip: zip::ZipWriter<Cursor<Vec<u8>>>,
    types: String,
    media: usize,
}

fn broken<E>(_: E) -> Refused {
    Refused("The file could not be put together.".into())
}

impl Package {
    pub fn new() -> Self {
        Self {
            zip: zip::ZipWriter::new(Cursor::new(Vec::new())),
            types: String::new(),
            media: 0,
        }
    }

    pub fn bytes(&mut self, path: &str, bytes: &[u8]) -> Result<(), Refused> {
        self.zip
            .start_file(path, SimpleFileOptions::default())
            .map_err(broken)?;
        self.zip.write_all(bytes).map_err(broken)
    }

    /// A part in XML, with its type.
    pub fn part(&mut self, path: &str, kind: &str, xml: &str) -> Result<(), Refused> {
        let _ = write!(
            self.types,
            "<Override PartName=\"/{path}\" ContentType=\"application/vnd.openxmlformats-{kind}+xml\"/>"
        );
        self.bytes(path, format!("{HEAD}{xml}").as_bytes())
    }

    /// What the part at `path` leads to.
    pub fn links(&mut self, path: &str, links: &Links) -> Result<(), Refused> {
        if links.1 == 0 {
            return Ok(());
        }
        let (folder, name) = path.rsplit_once('/').unwrap_or(("", path));
        self.bytes(&format!("{folder}/_rels/{name}.rels"), links.xml().as_bytes())
    }

    /// A picture, in the folder `media` of `folder`; gives its name there.
    pub fn picture(&mut self, folder: &str, picture: &Picture) -> Result<String, Refused> {
        self.media += 1;
        let name = format!(
            "image{}.{}",
            self.media,
            if picture.jpeg { "jpeg" } else { "png" }
        );
        self.bytes(&format!("{folder}/media/{name}"), &picture.bytes)?;
        Ok(name)
    }

    /// The whole file, whose first part is `main`.
    pub fn finish(mut self, main: &str, about: &About) -> Result<Vec<u8>, Refused> {
        let now = OffsetDateTime::now_utc()
            .replace_nanosecond(0)
            .ok()
            .and_then(|t| t.format(&Rfc3339).ok())
            .unwrap_or_default();
        let core = format!(
            "<cp:coreProperties xmlns:cp=\"{PACKAGE}/metadata/core-properties\" \
             xmlns:dc=\"http://purl.org/dc/elements/1.1/\" xmlns:dcterms=\"http://purl.org/dc/terms/\" \
             xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\"><dc:title>{}</dc:title>\
             <dc:creator>{}</dc:creator><dc:language>{}</dc:language>\
             <dcterms:created xsi:type=\"dcterms:W3CDTF\">{now}</dcterms:created>\
             <dcterms:modified xsi:type=\"dcterms:W3CDTF\">{now}</dcterms:modified></cp:coreProperties>",
            esc(&about.title),
            esc(&about.author),
            esc(&about.language),
        );
        self.bytes("docProps/core.xml", format!("{HEAD}{core}").as_bytes())?;
        self.bytes(
            "docProps/app.xml",
            format!(
                "{HEAD}<Properties xmlns=\"http://schemas.openxmlformats.org/officeDocument/2006/extended-properties\">\
                 <Application>Bragnan</Application></Properties>"
            )
            .as_bytes(),
        )?;
        let mut root = Links::default();
        root.part("officeDocument", main);
        root.push(
            &format!("{PACKAGE}/relationships/metadata/core-properties"),
            "docProps/core.xml",
            false,
        );
        root.part("extended-properties", "docProps/app.xml");
        self.bytes("_rels/.rels", root.xml().as_bytes())?;
        let types = format!(
            "{HEAD}<Types xmlns=\"{PACKAGE}/content-types\">\
             <Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\
             <Default Extension=\"xml\" ContentType=\"application/xml\"/>\
             <Default Extension=\"png\" ContentType=\"image/png\"/>\
             <Default Extension=\"jpeg\" ContentType=\"image/jpeg\"/>\
             <Default Extension=\"xlsx\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.sheet\"/>\
             {}<Override PartName=\"/docProps/core.xml\" ContentType=\"application/vnd.openxmlformats-package.core-properties+xml\"/>\
             <Override PartName=\"/docProps/app.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.extended-properties+xml\"/>\
             </Types>",
            self.types
        );
        self.bytes("[Content_Types].xml", types.as_bytes())?;
        Ok(self.zip.finish().map_err(broken)?.into_inner())
    }
}
