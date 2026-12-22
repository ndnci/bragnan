// Sample text in other languages, on purpose. cspell:ignore héllo
//! Content type from the bytes, not from the client: the type a browser is told decides how it
//! treats a download, so it must not be chosen by whoever uploaded the file.

/// Detects the MIME type from the first bytes, using the extension only to tell apart text
/// formats (which have no signature) and zip-based office documents.
pub fn sniff(head: &[u8], name: &str) -> &'static str {
    let ext = name
        .rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase())
        .unwrap_or_default();
    let starts = |sig: &[u8]| head.starts_with(sig);
    let at = |off: usize, sig: &[u8]| head.len() >= off + sig.len() && &head[off..off + sig.len()] == sig;
    if starts(b"\x89PNG\r\n\x1a\n") {
        return "image/png";
    }
    if starts(b"\xff\xd8\xff") {
        return "image/jpeg";
    }
    if starts(b"GIF87a") || starts(b"GIF89a") {
        return "image/gif";
    }
    if starts(b"RIFF") && at(8, b"WEBP") {
        return "image/webp";
    }
    if starts(b"RIFF") && at(8, b"WAVE") {
        return "audio/wav";
    }
    if at(4, b"ftyp") {
        let brand = head.get(8..12).unwrap_or_default();
        return match brand {
            b"avif" | b"avis" => "image/avif",
            b"heic" | b"heix" | b"mif1" => "image/heic",
            b"M4A " => "audio/mp4",
            b"qt  " => "video/quicktime",
            _ => "video/mp4",
        };
    }
    // 3D models: the binary form of glTF, and STL, which has a name but no signature (ADR-0112).
    if starts(b"glTF") {
        return "model/gltf-binary";
    }
    if ext == "stl" && (looks_like_stl(head) || head.trim_ascii_start().starts_with(b"solid")) {
        return "model/stl";
    }
    if starts(b"%PDF-") {
        return "application/pdf";
    }
    if starts(b"PK\x03\x04") {
        return match ext.as_str() {
            "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
            "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
            "pptx" => "application/vnd.openxmlformats-officedocument.presentationml.presentation",
            "odt" => "application/vnd.oasis.opendocument.text",
            "ods" => "application/vnd.oasis.opendocument.spreadsheet",
            "epub" => "application/epub+zip",
            _ => "application/zip",
        };
    }
    if starts(b"\x1f\x8b") {
        return "application/gzip";
    }
    if starts(b"7z\xbc\xaf\x27\x1c") {
        return "application/x-7z-compressed";
    }
    // ID3 tags, or an MPEG-1 or -2 layer III frame, with or without its checksum.
    if starts(b"ID3")
        || [b"\xff\xfb", b"\xff\xfa", b"\xff\xf3", b"\xff\xf2"]
            .iter()
            .any(|sig| starts(*sig))
    {
        return "audio/mpeg";
    }
    if starts(b"OggS") {
        return "audio/ogg";
    }
    if starts(b"fLaC") {
        return "audio/flac";
    }
    if starts(b"\x1a\x45\xdf\xa3") {
        return "video/webm";
    }
    if starts(b"MZ") || starts(b"\x7fELF") || starts(b"\xcf\xfa\xed\xfe") || starts(b"\xca\xfe\xba\xbe") {
        return "application/x-executable";
    }
    if looks_like_text(head) {
        let trimmed = head
            .iter()
            .skip_while(|b| b.is_ascii_whitespace())
            .take(256)
            .copied()
            .collect::<Vec<u8>>();
        let lower = String::from_utf8_lossy(&trimmed).to_ascii_lowercase();
        if lower.starts_with("<svg") || (lower.starts_with("<?xml") && lower.contains("<svg")) {
            return "image/svg+xml";
        }
        if lower.starts_with("<!doctype html") || lower.starts_with("<html") {
            return "text/html";
        }
        return match ext.as_str() {
            "md" | "markdown" => "text/markdown",
            "csv" => "text/csv",
            "json" => "application/json",
            "html" | "htm" => "text/html",
            "xml" => "application/xml",
            "svg" => "image/svg+xml",
            "js" | "mjs" => "text/javascript",
            "css" => "text/css",
            "ics" => "text/calendar",
            "vcf" => "text/vcard",
            _ => "text/plain",
        };
    }
    "application/octet-stream"
}

/// A binary STL: a free text of 80 bytes, how many triangles there are, then 50 bytes for each,
/// the last two at zero.
fn looks_like_stl(head: &[u8]) -> bool {
    let Some(count) = head.get(80..84) else {
        return false;
    };
    count != [0; 4] && head.get(132..134).is_none_or(|end| end == [0, 0])
}

/// UTF-8 (or empty) without control characters other than whitespace.
fn looks_like_text(head: &[u8]) -> bool {
    // A multi-byte character may be cut at the end of the sample.
    let valid = match std::str::from_utf8(head) {
        Ok(_) => true,
        Err(e) => e.error_len().is_none() && e.valid_up_to() + 4 > head.len(),
    };
    valid
        && !head
            .iter()
            .any(|&b| b < 0x20 && !matches!(b, b'\n' | b'\r' | b'\t' | 0x0c))
}

/// Types a browser could run or render with our origin's privileges: always served as a
/// download, never inline.
pub fn must_download(mime: &str) -> bool {
    !matches!(
        mime,
        "image/png"
            | "image/jpeg"
            | "image/gif"
            | "image/webp"
            | "image/avif"
            | "application/pdf"
            | "audio/mpeg"
            | "audio/ogg"
            | "audio/wav"
            | "audio/flac"
            | "audio/mp4"
            | "video/mp4"
            | "video/webm"
            | "text/plain"
            | "text/markdown"
            | "text/csv"
    )
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn content_wins_over_the_name() {
        assert_eq!(sniff(b"\x89PNG\r\n\x1a\n....", "photo.jpg"), "image/png");
        assert_eq!(sniff(b"%PDF-1.7", "x.txt"), "application/pdf");
        assert_eq!(sniff(b"<html><script>", "notes.txt"), "text/html");
        assert_eq!(sniff(b"  <svg xmlns=", "a.png"), "image/svg+xml");
        assert_eq!(sniff(b"MZ\x90\x00", "invoice.pdf"), "application/x-executable");
        assert_eq!(
            sniff(b"PK\x03\x04", "report.docx"),
            "application/vnd.openxmlformats-officedocument.wordprocessingml.document"
        );
        assert_eq!(sniff(b"a,b\n1,2\n", "t.csv"), "text/csv");
        assert_eq!(sniff("héllo".as_bytes(), "t"), "text/plain");
        assert_eq!(sniff(b"\x00\x01\x02", "t.txt"), "application/octet-stream");
        assert_eq!(sniff(b"", "empty.txt"), "text/plain");
        assert_eq!(sniff(b"glTF\x02\x00\x00\x00", "chair.bin"), "model/gltf-binary");
        assert_eq!(sniff(b"solid part\nfacet normal 0 0 1", "part.stl"), "model/stl");
        let mut part = vec![0u8; 134];
        part[80] = 1;
        assert_eq!(sniff(&part, "part.STL"), "model/stl");
        assert_eq!(sniff(b"a photo", "part.stl"), "text/plain");
        // A cut multi-byte character at the end of the sample is still text.
        assert_eq!(sniff(&"é".as_bytes()[..1], "t.txt"), "text/plain");
    }

    #[test]
    fn active_content_is_never_inline() {
        for m in [
            "text/html",
            "image/svg+xml",
            "application/xml",
            "text/javascript",
            "application/octet-stream",
        ] {
            assert!(must_download(m), "{m}");
        }
        assert!(!must_download("image/png"));
        assert!(!must_download("application/pdf"));
    }
}
