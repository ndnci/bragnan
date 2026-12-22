//! File and folder names: what people type, cleaned so it is safe everywhere it is shown or sent
//! (paths, `Content-Disposition`, zip archives).

/// Cleans a name: no path, no control or reserved characters, one leading dot at most (`.env`,
/// `.gitignore`), no trailing spaces and dots, at most 255 bytes (cut on a character boundary, keeping the extension).
/// Returns `None` when nothing usable is left.
pub fn clean(raw: &str) -> Option<String> {
    let base = raw.rsplit(['/', '\\']).next().unwrap_or_default();
    let mut s: String = base
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*') {
                '_'
            } else {
                c
            }
        })
        .collect();
    let trimmed = s.trim();
    let bare = trimmed
        .trim_start_matches(['.', ' '])
        .trim_end_matches(['.', ' ']);
    if bare.is_empty() {
        return None;
    }
    let dot = if trimmed.starts_with('.') { "." } else { "" };
    s = format!("{dot}{bare}");
    if s.len() > 255 {
        let (stem, ext) = split_ext(&s);
        let ext = if ext.len() <= 16 { ext } else { "" };
        let mut stem = stem.to_owned();
        while stem.len() + ext.len() + usize::from(!ext.is_empty()) > 255 {
            stem.pop();
        }
        s = if ext.is_empty() {
            stem
        } else {
            format!("{stem}.{ext}")
        };
    }
    Some(s)
}

fn split_ext(name: &str) -> (&str, &str) {
    match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => (stem, ext),
        _ => (name, ""),
    }
}

/// The n-th alternative of a taken name: `report (2).pdf`, `report (3).pdf`, …
pub fn numbered(name: &str, n: u32) -> String {
    let (stem, ext) = split_ext(name);
    let suffix = format!(" ({n})");
    let mut stem = stem.to_owned();
    while stem.len() + suffix.len() + ext.len() + 1 > 255 {
        stem.pop();
    }
    if ext.is_empty() {
        format!("{stem}{suffix}")
    } else {
        format!("{stem}{suffix}.{ext}")
    }
}

/// `Content-Disposition` value with an ASCII fallback and the UTF-8 name (RFC 6266 / 5987).
pub fn content_disposition(kind: &str, name: &str) -> String {
    let ascii: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_graphic() && c != '"' && c != '\\' || c == ' ' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let encoded: String = name
        .bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"!#$&+-.^_`|~".contains(&b) {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect();
    format!("{kind}; filename=\"{ascii}\"; filename*=UTF-8''{encoded}")
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn names_are_cleaned() {
        assert_eq!(clean("../../etc/passwd").as_deref(), Some("passwd"));
        assert_eq!(clean("C:\\Users\\a\\b.txt").as_deref(), Some("b.txt"));
        assert_eq!(clean("  .env.demo  ").as_deref(), Some(".env.demo"));
        assert_eq!(clean("..secret").as_deref(), Some(".secret"));
        assert_eq!(clean("a/.. /x").as_deref(), Some("x"));
        assert_eq!(clean(".. "), None);
        assert_eq!(clean(". ."), None);
        assert_eq!(clean("a\u{0}b\nc?.txt").as_deref(), Some("a_b_c_.txt"));
        assert_eq!(clean("..."), None);
        assert_eq!(clean("Résumé été.pdf").as_deref(), Some("Résumé été.pdf"));
        let long = format!("{}.pdf", "é".repeat(200));
        let c = clean(&long).unwrap();
        assert!(c.len() <= 255 && c.ends_with(".pdf"), "{c}");
    }

    #[test]
    fn numbering_and_disposition() {
        assert_eq!(numbered("report.pdf", 2), "report (2).pdf");
        assert_eq!(numbered("README", 3), "README (3)");
        assert_eq!(numbered(".env", 2), ".env (2)");
        assert_eq!(
            content_disposition("attachment", "été \"x\".pdf"),
            "attachment; filename=\"_t_ _x_.pdf\"; filename*=UTF-8''%C3%A9t%C3%A9%20%22x%22.pdf"
        );
    }
}
