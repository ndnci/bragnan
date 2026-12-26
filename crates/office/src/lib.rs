// The end of a range of Unicode. cspell:ignore fdff
//! Word, Excel and PowerPoint files (ADR-0162), written from what is in them: a text in Markdown, slides,
//! or sheets. The files are Office Open XML, written here and by `rust_xlsxwriter`: no program is run and
//! no office suite is needed, so that every instance can do it, whatever its server.
//!
//! What is written opens nothing by itself: no macro, no picture or data fetched from an address, and no
//! formula that reaches outside of the workbook ([`formula::refused`]).

mod chart;
mod document;
mod formula;
mod look;
mod package;
mod sheets;
mod slides;

use std::collections::HashMap;

use serde::Deserialize;

pub use chart::{Chart, ChartKind, Series};
pub use document::Document;
pub use look::Look;
pub use sheets::{Column, Format, Sheet, SheetChart};
pub use slides::{Group, Number, Point, Quote, Slide, SlideKind, Table};

/// Why a file is not written, in words for the assistant, which corrects what it gave.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
#[error("{0}")]
pub struct Refused(pub String);

pub(crate) fn refused<T>(why: impl Into<String>) -> Result<T, Refused> {
    Err(Refused(why.into()))
}

/// A picture to put in a file: a PNG or a JPEG, with its size in pixels.
#[derive(Debug, Clone)]
pub struct Picture {
    pub bytes: Vec<u8>,
    pub jpeg: bool,
    pub width: u32,
    pub height: u32,
}

/// The pictures of a file, by the name its content calls them.
pub type Pictures = HashMap<String, Picture>;

/// What a file is about, kept in its properties.
#[derive(Debug, Clone, Default)]
pub struct About {
    pub title: String,
    pub author: String,
    /// The language of the text (`fr`, `pt-BR`), so that the spelling is checked in it.
    pub language: String,
}

/// What a file holds: exactly one of the three.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Content {
    Document(Document),
    Slides(Vec<Slide>),
    Sheets(Vec<Sheet>),
}

impl Content {
    pub fn extension(&self) -> &'static str {
        match self {
            Content::Document(_) => "docx",
            Content::Slides(_) => "pptx",
            Content::Sheets(_) => "xlsx",
        }
    }

    /// The names of the pictures the content asks for.
    pub fn pictures(&self) -> Vec<String> {
        match self {
            Content::Document(d) => document::pictures(&d.text),
            Content::Slides(all) => all.iter().filter_map(|s| s.picture.clone()).collect(),
            Content::Sheets(_) => Vec::new(),
        }
    }

    /// The bytes of the file.
    pub fn write(&self, look: Look, about: &About, pictures: &Pictures) -> Result<Vec<u8>, Refused> {
        match self {
            Content::Document(d) => document::write(d, look, about, pictures),
            Content::Slides(s) => slides::write(s, look, about, pictures),
            Content::Sheets(s) => sheets::write(s, look, about),
        }
    }
}

/// Whether a text is read from right to left: by its first letter that says so.
pub(crate) fn from_the_right(text: &str) -> bool {
    text.chars().find(|c| c.is_alphabetic()).is_some_and(
        |c| matches!(c, '\u{590}'..='\u{8ff}' | '\u{fb1d}'..='\u{fdff}' | '\u{fe70}'..='\u{feff}'),
    )
}

#[cfg(test)]
mod tests;
