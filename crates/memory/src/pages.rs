// Pieces of a PDF. cspell:ignore nendobj nstartxref
//! Pages of a document as pictures, when their text is not in the file (ADR-0160): the pages of a scan are
//! photographs of paper. Here they are only drawn; a model that sees reads them (`bragnan_agent::scans`).
//!
//! Drawing parses an untrusted document, like [`crate::extract`]: the worker does it in the same kind of
//! process of its own, with limits (`bragnan-worker pages`), a few pages at a time.

use std::panic::{AssertUnwindSafe, catch_unwind};

use hayro::hayro_interpret::InterpreterSettings;
use hayro::hayro_syntax::Pdf;
use hayro::hayro_syntax::page::Page as PdfPage;
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::{PixmapSettings, RenderCache, RenderSettings};
use image::codecs::jpeg::JpegEncoder;
use image::{DynamicImage, RgbImage};
use pdf_extract::{Document, PlainTextOutput, output_doc_page};
use serde::{Deserialize, Serialize};

use crate::extract::{ExtractError, clean};

/// Pages of one document read as pictures at most: each one is a call to a model.
pub const MAX_PAGES: usize = 60;
/// Pages drawn by one process at most.
pub const AT_ONCE: usize = 6;
/// The longest side of a page as it is drawn: models make larger pictures smaller.
pub const SIDE: u32 = 1600;
/// Letters and digits under which a page is taken for one without its text: a page number, or the mark that
/// a scanning app leaves, is not the text of a page.
const FEW: usize = 40;
const JPEG_QUALITY: u8 = 80;

/// What is asked of a document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Look {
    /// The text that each page has in the file.
    Texts,
    /// These pages drawn (0 is the first), [`AT_ONCE`] at most.
    Pages(Vec<usize>),
}

/// What was asked, in the order of the pages asked for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Looked {
    Texts(Vec<String>),
    /// `None` for a page with nothing on it.
    Pages(Vec<Option<Drawn>>),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Drawn {
    pub mime: String,
    /// In base64, as models are sent it.
    pub data: String,
}

impl Drawn {
    pub fn new(mime: &str, bytes: &[u8]) -> Self {
        Self {
            mime: mime.into(),
            data: base64::Engine::encode(&base64::engine::general_purpose::STANDARD, bytes),
        }
    }
}

/// Whether the text of a page is too short to be all that it says.
pub fn sparse(text: &str) -> bool {
    text.chars().filter(|c| c.is_alphanumeric()).take(FEW).count() < FEW
}

/// The text of each page of a PDF, `None` for a page that could not be read. The parser gives up by
/// panicking on some files: one page is lost then, not the document.
pub fn texts(bytes: &[u8]) -> Result<Vec<Option<String>>, ExtractError> {
    let unreadable = |m: String| ExtractError::Unreadable(m);
    let mut doc = Document::load_mem(bytes).map_err(|e| unreadable(e.to_string()))?;
    if doc.is_encrypted() {
        doc.decrypt("").map_err(|e| unreadable(e.to_string()))?;
    }
    let numbers: Vec<u32> = doc.get_pages().into_keys().collect();
    Ok(numbers.into_iter().map(|n| text_of(&doc, n)).collect())
}

fn text_of(doc: &Document, page: u32) -> Option<String> {
    catch_unwind(AssertUnwindSafe(|| {
        let mut text = String::new();
        output_doc_page(doc, &mut PlainTextOutput::new(&mut text), page).ok()?;
        Some(text)
    }))
    .ok()
    .flatten()
}

/// Looks at a PDF.
pub fn of_pdf(bytes: Vec<u8>, look: &Look) -> Result<Looked, ExtractError> {
    match look {
        Look::Texts => {
            if let Ok(texts) = texts(&bytes) {
                let text = |t: Option<String>| t.map(|t| clean(&t).0).unwrap_or_default();
                return Ok(Looked::Texts(texts.into_iter().map(text).collect()));
            }
            // A file whose text cannot be reached may still be drawn.
            let pdf = Pdf::new(bytes).map_err(|e| ExtractError::Unreadable(e.to_string()))?;
            Ok(Looked::Texts(vec![String::new(); pdf.pages().len()]))
        }
        Look::Pages(wanted) => {
            let pdf = Pdf::new(bytes).map_err(|e| ExtractError::Unreadable(e.to_string()))?;
            let cache = RenderCache::new();
            let settings = InterpreterSettings::default();
            let pages = pdf.pages();
            let drawn = wanted.iter().take(AT_ONCE).map(|i| {
                let page = pages.get(*i)?;
                catch_unwind(AssertUnwindSafe(|| draw(page, &cache, &settings)))
                    .ok()
                    .flatten()
            });
            Ok(Looked::Pages(drawn.collect()))
        }
    }
}

fn draw<'a>(page: &'a PdfPage<'a>, cache: &RenderCache<'a>, settings: &InterpreterSettings) -> Option<Drawn> {
    let (width, height) = page.render_dimensions();
    let longest = width.max(height);
    // A page of no size, or of an absurd one, has nothing to show.
    if !longest.is_finite() || longest < 1.0 {
        return None;
    }
    let scale = SIDE as f32 / longest;
    let size = PixmapSettings {
        x_scale: scale,
        y_scale: scale,
        bg_color: WHITE,
    };
    let drawn = hayro::render(page, cache, settings, &RenderSettings::default(), &size);
    let (width, height) = (u32::from(drawn.width()), u32::from(drawn.height()));
    // Drawn on white: there is no transparency left.
    let rgb: Vec<u8> = drawn
        .data_as_u8_slice()
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|[r, g, b, _]| [*r, *g, *b])
        .collect();
    let page = RgbImage::from_raw(width, height, rgb).filter(|p| !blank(p))?;
    let mut bytes = Vec::new();
    DynamicImage::ImageRgb8(page)
        .write_with_encoder(JpegEncoder::new_with_quality(&mut bytes, JPEG_QUALITY))
        .ok()?;
    Some(Drawn::new("image/jpeg", &bytes))
}

/// Whether nothing is on a page: nobody pays to have the back of a sheet read.
fn blank(page: &RgbImage) -> bool {
    let dark = page
        .pixels()
        .filter(|p| p.0.iter().map(|c| u32::from(*c)).sum::<u32>() < 3 * 170)
        .count();
    dark * 5_000 < page.pixels().len()
}

/// PDF files for the tests: what a scanner makes, and what a word processor does.
#[cfg(any(test, feature = "testing"))]
pub mod testing {
    /// A PDF with one page per item: a text, or a photograph of paper with dark lines on it (`None`).
    #[allow(clippy::unwrap_used)]
    pub fn pdf(pages: &[Option<&str>]) -> Vec<u8> {
        let mut sheet = image::RgbImage::from_pixel(620, 877, image::Rgb([250, 249, 246]));
        for line in 0..12 {
            for y in 0..10 {
                for x in 60..(560 - line * 17) {
                    sheet.put_pixel(x, 80 + line * 40 + y, image::Rgb([30, 30, 34]));
                }
            }
        }
        let mut photo = std::io::Cursor::new(Vec::new());
        sheet.write_to(&mut photo, image::ImageFormat::Jpeg).unwrap();
        let photo = photo.into_inner();

        let mut objects: Vec<Vec<u8>> = Vec::new();
        let kids: Vec<String> = (0..pages.len()).map(|i| format!("{} 0 R", 5 + i * 2)).collect();
        objects.push(b"<< /Type /Catalog /Pages 2 0 R >>".to_vec());
        objects.push(
            format!(
                "<< /Type /Pages /Count {} /Kids [{}] >>",
                pages.len(),
                kids.join(" ")
            )
            .into_bytes(),
        );
        objects.push(b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_vec());
        let mut picture = format!(
            "<< /Type /XObject /Subtype /Image /Width 620 /Height 877 /ColorSpace /DeviceRGB \
             /BitsPerComponent 8 /Filter /DCTDecode /Length {} >>\nstream\n",
            photo.len()
        )
        .into_bytes();
        picture.extend_from_slice(&photo);
        picture.extend_from_slice(b"\nendstream");
        objects.push(picture);
        for (i, page) in pages.iter().enumerate() {
            objects.push(
                format!(
                    "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Contents {} 0 R \
                     /Resources << /Font << /F1 3 0 R >> /XObject << /P 4 0 R >> >> >>",
                    6 + i * 2
                )
                .into_bytes(),
            );
            let drawn = match page {
                Some(text) => format!("BT /F1 12 Tf 60 760 Td ({text}) Tj ET"),
                None => "q 595 0 0 842 0 0 cm /P Do Q".to_owned(),
            };
            objects.push(format!("<< /Length {} >>\nstream\n{drawn}\nendstream", drawn.len()).into_bytes());
        }
        let mut out = b"%PDF-1.4\n".to_vec();
        let mut at = Vec::new();
        for (i, object) in objects.iter().enumerate() {
            at.push(out.len());
            out.extend_from_slice(format!("{} 0 obj\n", i + 1).as_bytes());
            out.extend_from_slice(object);
            out.extend_from_slice(b"\nendobj\n");
        }
        let table = out.len();
        out.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).as_bytes());
        for place in at {
            out.extend_from_slice(format!("{place:010} 00000 n \n").as_bytes());
        }
        out.extend_from_slice(
            format!(
                "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{table}\n%%EOF\n",
                objects.len() + 1
            )
            .as_bytes(),
        );
        out
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::testing::pdf;
    use super::*;

    const LETTER: &str = "The boat leaves the harbour on the third of May, at nine in the morning.";

    #[test]
    fn the_pages_of_a_scan_are_drawn() {
        let file = pdf(&[Some(LETTER), None, Some("")]);
        let Looked::Texts(texts) = of_pdf(file.clone(), &Look::Texts).unwrap() else {
            panic!("texts were asked");
        };
        assert_eq!(texts.len(), 3);
        assert!(texts[0].contains("third of May") && !sparse(&texts[0]));
        assert!(texts[1].is_empty() && texts[2].is_empty());
        let Looked::Pages(pages) = of_pdf(file, &Look::Pages(vec![1, 2, 9])).unwrap() else {
            panic!("pages were asked");
        };
        assert_eq!(pages.len(), 3);
        let scan = pages[0].as_ref().unwrap();
        assert_eq!(scan.mime, "image/jpeg");
        let bytes = base64::Engine::decode(&base64::engine::general_purpose::STANDARD, &scan.data).unwrap();
        let seen = image::load_from_memory(&bytes).unwrap().to_rgb8();
        assert_eq!(seen.width().max(seen.height()), SIDE);
        assert!(
            seen.pixels().any(|p| p[0] < 60),
            "the lines of the sheet are there"
        );
        assert_eq!(pages[1], None, "nobody pays to have a blank page read");
        assert_eq!(pages[2], None, "there is no such page");
    }

    #[test]
    fn a_few_pages_are_drawn_at_a_time() {
        let file = pdf(&[None; AT_ONCE + 2]);
        let all = Look::Pages((0..AT_ONCE + 2).collect());
        assert!(matches!(of_pdf(file, &all).unwrap(), Looked::Pages(p) if p.len() == AT_ONCE));
    }

    #[test]
    fn a_page_number_is_not_the_text_of_a_page() {
        assert!(sparse("") && sparse("- 12 -") && sparse("Scanned with a phone, page 3"));
        assert!(!sparse(LETTER));
    }

    #[test]
    fn what_is_not_a_pdf_is_refused() {
        for look in [Look::Texts, Look::Pages(vec![0])] {
            assert!(matches!(
                of_pdf(b"not a pdf".to_vec(), &look),
                Err(ExtractError::Unreadable(_))
            ));
        }
    }
}
