//! Small square pictures: the avatar of a person, the icon of a workspace (ADR-0067).
//!
//! What a person uploads is never served as it came. Its type is read from its bytes (PNG, JPEG
//! or WebP: never SVG, which can carry scripts), it is decoded within limits, turned upright,
//! cropped to a centred square, scaled down to at most [`SIDE`] pixels and encoded again: JPEG
//! when it is opaque, PNG when it has transparency. Whatever else the file held (metadata such
//! as the place a photo was taken, extra chunks, a second payload) is gone.

use std::io::Cursor;

use bragnan_core::error::Error;
use image::{
    DynamicImage, ImageDecoder, ImageError, ImageFormat, ImageReader, Limits,
    codecs::{jpeg::JpegEncoder, png::PngEncoder},
    imageops::FilterType,
    metadata::Orientation,
};

use crate::sniff;

/// The largest file accepted (a photo straight from a phone fits).
pub const MAX_UPLOAD_BYTES: usize = 10 * 1024 * 1024;
/// The side of the stored square, in pixels: sharp at 96 px on a screen of density 2.
pub const SIDE: u32 = 256;
/// Wider or taller pictures are refused before they are decoded.
const MAX_DIMENSION: u32 = 12_000;
/// What decoding may allocate.
const MAX_ALLOC: u64 = 256 * 1024 * 1024;
/// Pictures larger than this are first reduced quickly, then scaled finely.
const ROUGH_SIDE: u32 = 1024;
const JPEG_QUALITY: u8 = 88;

/// A picture ready to store and serve.
#[derive(Debug, Clone)]
pub struct Picture {
    /// `image/png` or `image/jpeg`.
    pub content_type: &'static str,
    pub bytes: Vec<u8>,
}

fn refused(code: &str) -> Error {
    Error::field("picture", code)
}

fn decode_error(e: &ImageError) -> Error {
    match e {
        ImageError::Limits(_) => refused("too_large"),
        _ => refused("unreadable"),
    }
}

/// Reads a picture within limits, upright.
fn decoded_from(raw: &[u8], most: usize) -> Result<DynamicImage, Error> {
    if raw.len() > most {
        return Err(refused("too_large"));
    }
    let format = match sniff::sniff(raw, "") {
        "image/png" => ImageFormat::Png,
        "image/jpeg" => ImageFormat::Jpeg,
        "image/webp" => ImageFormat::WebP,
        _ => return Err(refused("not_image")),
    };
    decoded_as(format, raw)
}

fn decoded_as(format: ImageFormat, raw: &[u8]) -> Result<DynamicImage, Error> {
    let mut reader = ImageReader::with_format(Cursor::new(raw), format);
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_DIMENSION);
    limits.max_image_height = Some(MAX_DIMENSION);
    limits.max_alloc = Some(MAX_ALLOC);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().map_err(|e| decode_error(&e))?;
    let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    let mut img = DynamicImage::from_decoder(decoder).map_err(|e| decode_error(&e))?;
    img.apply_orientation(orientation);
    if img.width() == 0 || img.height() == 0 {
        return Err(refused("unreadable"));
    }
    Ok(img)
}

/// A picture of a web page as it is kept for an answer: whole, at most `side` pixels wide and high,
/// encoded again like an uploaded one. CPU-bound: run it on a blocking thread.
pub fn fitted(raw: &[u8], side: u32) -> Result<Picture, Error> {
    Ok(fitted_from(raw, side, MAX_UPLOAD_BYTES)?.0)
}

/// [`fitted`], for a picture of a person's own files, which may weigh up to `most`; with its width and height.
pub fn fitted_from(raw: &[u8], side: u32, most: usize) -> Result<(Picture, (u32, u32)), Error> {
    let mut img = decoded_from(raw, most)?;
    if img.width() > side * 4 || img.height() > side * 4 {
        img = img.thumbnail(side * 4, side * 4);
    }
    if img.width() > side || img.height() > side {
        img = img.resize(side, side, FilterType::Lanczos3);
    }
    Ok((encoded(&img)?, (img.width(), img.height())))
}

/// The largest file a picture behind a page is made from.
pub const MAX_BEHIND_BYTES: usize = 40 * 1024 * 1024;
/// What such a picture weighs at most, so that a phone gets it quickly (`page_pictures`).
pub const BEHIND_BYTES: usize = 1536 * 1024;
/// Its longest side, then what it comes down to when it would still weigh too much.
const BEHIND_SIDES: [u32; 5] = [1920, 1440, 1080, 720, 480];

/// The light picture that is shown behind a page, made from one of Files. CPU-bound: run it on a blocking thread.
pub fn behind(raw: &[u8]) -> Result<Picture, Error> {
    let mut img = decoded_from(raw, MAX_BEHIND_BYTES)?;
    for side in BEHIND_SIDES {
        if img.width() > side * 4 || img.height() > side * 4 {
            img = img.thumbnail(side * 4, side * 4);
        }
        if img.width() > side || img.height() > side {
            img = img.resize(side, side, FilterType::Lanczos3);
        }
        let made = encoded(&img)?;
        if made.bytes.len() <= BEHIND_BYTES {
            return Ok(made);
        }
    }
    Err(refused("too_large"))
}

/// How the icon of a website starts when it is in the format of Windows, which only they still use.
const ICO: [u8; 4] = [0, 0, 1, 0];
/// The largest file read for such an icon.
const MAX_ICON_BYTES: usize = 512 * 1024;

/// [`fitted`], for a picture that may also be the icon of a website. CPU-bound: run it on a blocking thread.
pub fn fitted_or_icon(raw: &[u8], side: u32) -> Result<Picture, Error> {
    if raw.starts_with(&ICO) {
        if raw.len() > MAX_ICON_BYTES {
            return Err(refused("too_large"));
        }
        return encoded(&decoded_as(ImageFormat::Ico, raw)?);
    }
    fitted(raw, side)
}

/// Checks an uploaded picture and makes the version that is stored. CPU-bound: run it on a
/// blocking thread.
pub fn normalize(raw: &[u8]) -> Result<Picture, Error> {
    let img = decoded_from(raw, MAX_UPLOAD_BYTES)?;
    let side = img.width().min(img.height());
    let mut square = img.crop_imm((img.width() - side) / 2, (img.height() - side) / 2, side, side);
    if side > ROUGH_SIDE {
        square = square.thumbnail_exact(ROUGH_SIDE, ROUGH_SIDE);
    }
    let target = side.min(SIDE);
    encoded(&square.resize_exact(target, target, FilterType::Lanczos3))
}

/// JPEG when it is opaque, PNG when it has transparency.
fn encoded(img: &DynamicImage) -> Result<Picture, Error> {
    let rgba = img.to_rgba8();
    let opaque = rgba.pixels().all(|p| p[3] == u8::MAX);
    let mut bytes = Vec::new();
    let content_type = if opaque {
        DynamicImage::ImageRgb8(img.to_rgb8())
            .write_with_encoder(JpegEncoder::new_with_quality(&mut bytes, JPEG_QUALITY))
            .map_err(|_| refused("unreadable"))?;
        "image/jpeg"
    } else {
        DynamicImage::ImageRgba8(rgba)
            .write_with_encoder(PngEncoder::new(&mut bytes))
            .map_err(|_| refused("unreadable"))?;
        "image/png"
    };
    Ok(Picture { content_type, bytes })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use image::{Rgb, RgbImage, Rgba, RgbaImage};

    #[test]
    fn the_icon_of_a_website_is_read_where_it_is_expected_only() {
        let icon = encode(
            DynamicImage::ImageRgba8(RgbaImage::from_pixel(32, 32, Rgba([10, 20, 30, 0]))),
            ImageFormat::Ico,
        );
        assert_eq!(fitted_or_icon(&icon, 720).unwrap().content_type, "image/png");
        assert!(fitted(&icon, 720).is_err());
        assert!(normalize(&icon).is_err());
        assert!(fitted_or_icon(&icon[..icon.len() / 2], 720).is_err());
        assert!(fitted_or_icon(&ICO, 720).is_err());
    }

    fn encode(img: DynamicImage, format: ImageFormat) -> Vec<u8> {
        let mut out = Cursor::new(Vec::new());
        img.write_to(&mut out, format).unwrap();
        out.into_inner()
    }

    fn code(e: &Error) -> String {
        e.fields.first().map(|f| f.code.clone()).unwrap_or_default()
    }

    fn decoded(p: &Picture) -> DynamicImage {
        image::load_from_memory(&p.bytes).unwrap()
    }

    #[test]
    fn a_photo_becomes_a_small_upright_square_jpeg() {
        let photo = RgbImage::from_fn(900, 600, |x, _| Rgb([(x % 256) as u8, 120, 40]));
        for format in [ImageFormat::Png, ImageFormat::Jpeg, ImageFormat::WebP] {
            let p = normalize(&encode(DynamicImage::ImageRgb8(photo.clone()), format)).unwrap();
            assert_eq!(p.content_type, "image/jpeg", "{format:?}");
            assert!(p.bytes.starts_with(b"\xff\xd8\xff"));
            let img = decoded(&p);
            assert_eq!((img.width(), img.height()), (SIDE, SIDE));
        }
    }

    #[test]
    fn a_picture_of_a_page_keeps_its_shape() {
        let photo =
            DynamicImage::ImageRgb8(RgbImage::from_fn(1200, 600, |x, _| Rgb([(x % 256) as u8, 9, 9])));
        let p = fitted(&encode(photo, ImageFormat::Png), 640).unwrap();
        let img = decoded(&p);
        assert_eq!(
            (p.content_type, img.width(), img.height()),
            ("image/jpeg", 640, 320)
        );
        assert_eq!(code(&fitted(b"<svg xmlns='x'/>", 640).unwrap_err()), "not_image");
    }

    #[test]
    fn a_picture_behind_a_page_is_light_and_keeps_its_shape() {
        // Noise is what weighs the most: it comes down in size until it is light enough.
        let mut seed = 7u32;
        let mut noise = || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 24) as u8
        };
        let photo = RgbImage::from_fn(2600, 1300, |_, _| Rgb([noise(), noise(), noise()]));
        let p = behind(&encode(DynamicImage::ImageRgb8(photo), ImageFormat::Png)).unwrap();
        assert!(p.bytes.len() <= BEHIND_BYTES);
        let img = decoded(&p);
        assert!(img.width() <= 1920);
        assert_eq!(img.width(), img.height() * 2);
        assert_eq!(code(&behind(b"<svg xmlns='x'/>").unwrap_err()), "not_image");
    }

    #[test]
    fn transparency_is_kept_in_a_png_and_small_pictures_are_not_enlarged() {
        let logo = RgbaImage::from_fn(64, 80, |x, _| Rgba([200, 30, 90, if x < 32 { 0 } else { 255 }]));
        let p = normalize(&encode(DynamicImage::ImageRgba8(logo), ImageFormat::Png)).unwrap();
        assert_eq!(p.content_type, "image/png");
        let img = decoded(&p);
        assert_eq!((img.width(), img.height()), (64, 64));
        assert!(img.to_rgba8().pixels().any(|px| px[3] == 0));
    }

    #[test]
    fn only_png_jpeg_and_webp_are_accepted() {
        let svg = br#"<svg xmlns="http://www.w3.org/2000/svg"><script>alert(1)</script></svg>"#;
        assert_eq!(code(&normalize(svg).unwrap_err()), "not_image");
        assert_eq!(
            code(&normalize(b"GIF89a\x01\x00\x01\x00").unwrap_err()),
            "not_image"
        );
        assert_eq!(code(&normalize(b"").unwrap_err()), "not_image");
        // A PNG signature in front of something else.
        let mut fake = b"\x89PNG\r\n\x1a\n".to_vec();
        fake.extend_from_slice(b"<script>alert(1)</script>");
        assert_eq!(code(&normalize(&fake).unwrap_err()), "unreadable");
    }

    #[test]
    fn a_cut_file_and_a_huge_picture_are_refused() {
        let photo = RgbImage::from_pixel(300, 300, Rgb([10, 20, 30]));
        let png = encode(DynamicImage::ImageRgb8(photo), ImageFormat::Png);
        assert_eq!(code(&normalize(&png[..png.len() / 2]).unwrap_err()), "unreadable");
        // Small on disk, far too wide once decoded.
        let wide = RgbImage::from_pixel(MAX_DIMENSION + 1, 1, Rgb([0, 0, 0]));
        let png = encode(DynamicImage::ImageRgb8(wide), ImageFormat::Png);
        assert_eq!(code(&normalize(&png).unwrap_err()), "too_large");
        let big = vec![0u8; MAX_UPLOAD_BYTES + 1];
        assert_eq!(code(&normalize(&big).unwrap_err()), "too_large");
    }

    #[test]
    fn what_the_file_carried_besides_the_picture_is_dropped() {
        let photo = RgbImage::from_pixel(40, 40, Rgb([10, 20, 30]));
        let mut png = encode(DynamicImage::ImageRgb8(photo), ImageFormat::Png);
        // Bytes after the end of the PNG (a classic way to smuggle a second file).
        png.extend_from_slice(b"PK\x03\x04 hidden archive");
        let p = normalize(&png).unwrap();
        assert!(!p.bytes.windows(6).any(|w| w == b"hidden"));
    }
}
