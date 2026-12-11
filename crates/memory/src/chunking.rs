// Sample text in other languages, on purpose. cspell:ignore Bouchon
//! Structural chunking with offsets.
//!
//! Text is split into blocks (headings, paragraphs, list runs, fenced code), then blocks are packed
//! into chunks of about [`TARGET_CHARS`] without crossing a top-level section. A block that is too
//! long on its own is split on sentence boundaries, then on characters as a last resort. Every chunk
//! keeps the byte offsets of its text in the extracted document and its heading path, so a citation
//! can point to the exact place.

use unicode_segmentation::UnicodeSegmentation;

/// About 375 tokens: long enough to carry a fact with its context, short enough to cite precisely.
pub const TARGET_CHARS: usize = 1500;
/// Hard maximum for one chunk (the database allows 8000).
pub const MAX_CHARS: usize = 2400;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chunk {
    /// UTF-8 byte offsets into the source text; `content == &text[start..end]`.
    pub start: usize,
    pub end: usize,
    /// "Title > Section".
    pub heading: Option<String>,
    pub content: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Plain,
    Markdown,
}

#[derive(Debug)]
struct Block {
    start: usize,
    end: usize,
    /// Heading level when the block is a heading.
    heading: Option<(usize, String)>,
}

fn heading_of(line: &str) -> Option<(usize, String)> {
    let t = line.trim_start();
    let level = t.chars().take_while(|c| *c == '#').count();
    if (1..=6).contains(&level) && t[level..].starts_with(' ') {
        let title = t[level..].trim().trim_end_matches('#').trim();
        (!title.is_empty()).then(|| (level, title.to_string()))
    } else {
        None
    }
}

/// Splits into blocks separated by blank lines; markdown headings and fenced code are blocks.
fn blocks(text: &str, format: Format) -> Vec<Block> {
    let mut out = Vec::new();
    let mut cur: Option<(usize, usize)> = None;
    let mut in_fence = false;
    let mut offset = 0;
    for line in text.split_inclusive('\n') {
        let start = offset;
        offset += line.len();
        let content_end = start + line.trim_end_matches(['\n', '\r']).len();
        let trimmed = line.trim();
        if format == Format::Markdown && trimmed.starts_with("```") {
            if in_fence {
                let (s, _) = cur.take().unwrap_or((start, content_end));
                out.push(Block {
                    start: s,
                    end: content_end,
                    heading: None,
                });
                in_fence = false;
            } else {
                if let Some((s, e)) = cur.take() {
                    out.push(Block {
                        start: s,
                        end: e,
                        heading: None,
                    });
                }
                cur = Some((start, content_end));
                in_fence = true;
            }
            continue;
        }
        if in_fence {
            if let Some(c) = cur.as_mut() {
                c.1 = content_end;
            }
            continue;
        }
        if trimmed.is_empty() {
            if let Some((s, e)) = cur.take() {
                out.push(Block {
                    start: s,
                    end: e,
                    heading: None,
                });
            }
            continue;
        }
        if format == Format::Markdown
            && let Some(h) = heading_of(line)
        {
            if let Some((s, e)) = cur.take() {
                out.push(Block {
                    start: s,
                    end: e,
                    heading: None,
                });
            }
            let lead = line.len() - line.trim_start().len();
            out.push(Block {
                start: start + lead,
                end: content_end,
                heading: Some(h),
            });
            continue;
        }
        match cur.as_mut() {
            Some(c) => c.1 = content_end,
            None => {
                let lead = line.len() - line.trim_start().len();
                cur = Some((start + lead, content_end));
            }
        }
    }
    if let Some((s, e)) = cur {
        out.push(Block {
            start: s,
            end: e,
            heading: None,
        });
    }
    out.retain(|b| b.end > b.start);
    out
}

/// Byte ranges of at most `max` characters, cut at sentence ends when possible.
fn split_long(text: &str, base: usize, max: usize) -> Vec<(usize, usize)> {
    // Sentences, with sentences longer than `max` pre-cut on characters.
    let mut pieces = Vec::new();
    for (i, s) in text.split_sentence_bound_indices() {
        if s.chars().count() <= max {
            pieces.push((i, i + s.len()));
            continue;
        }
        let mut from = i;
        for (n, (j, _)) in s.char_indices().enumerate() {
            if n > 0 && n % max == 0 {
                pieces.push((from, i + j));
                from = i + j;
            }
        }
        pieces.push((from, i + s.len()));
    }
    let mut out = Vec::new();
    let mut cur: Option<(usize, usize, usize)> = None;
    for (s, e) in pieces {
        let n = text[s..e].chars().count();
        cur = match cur {
            Some((cs, _, c)) if c + n <= max => Some((cs, e, c + n)),
            Some((cs, ce, _)) => {
                out.push((cs, ce));
                Some((s, e, n))
            }
            None => Some((s, e, n)),
        };
    }
    if let Some((cs, ce, _)) = cur {
        out.push((cs, ce));
    }
    out.into_iter()
        .filter_map(|(s, e)| {
            let piece = &text[s..e];
            let lead = piece.len() - piece.trim_start().len();
            let trail = piece.len() - piece.trim_end().len();
            (e - trail > s + lead).then(|| (base + s + lead, base + e - trail))
        })
        .collect()
}

pub fn chunk(text: &str, format: Format) -> Vec<Chunk> {
    let mut out = Vec::new();
    let mut path: Vec<(usize, String)> = Vec::new();
    // (start, end, chars) of the chunk being built.
    let mut cur: Option<(usize, usize, usize)> = None;
    let mut cur_heading: Option<String> = None;
    // Whether the chunk being built has text besides headings.
    let mut has_body = false;

    let heading_text = |path: &[(usize, String)]| {
        (!path.is_empty()).then(|| {
            path.iter()
                .map(|(_, t)| t.as_str())
                .collect::<Vec<_>>()
                .join(" > ")
        })
    };
    let flush = |cur: &mut Option<(usize, usize, usize)>, heading: &Option<String>, out: &mut Vec<Chunk>| {
        if let Some((s, e, _)) = cur.take() {
            out.push(Chunk {
                start: s,
                end: e,
                heading: heading.clone(),
                content: text[s..e].to_string(),
            });
        }
    };

    for b in blocks(text, format) {
        if let Some((level, title)) = &b.heading {
            // A new top-level section always starts a new chunk; deeper headings start one when
            // the current chunk is already substantial.
            // A chunk holding only headings so far is never cut (no heading-only chunks).
            let substantial = cur.is_some_and(|(_, _, c)| c >= TARGET_CHARS / 3);
            if has_body && (*level <= 2 || substantial) {
                flush(&mut cur, &cur_heading, &mut out);
                has_body = false;
            }
            path.retain(|(l, _)| l < level);
            path.push((*level, title.clone()));
            if cur.is_none() || !has_body {
                cur_heading = heading_text(&path);
            }
            // The heading line itself is part of the next chunk.
            let chars = text[b.start..b.end].chars().count();
            cur = Some(match cur {
                Some((s, _, c)) => (s, b.end, c + chars),
                None => (b.start, b.end, chars),
            });
            continue;
        }
        let chars = text[b.start..b.end].chars().count();
        if chars > MAX_CHARS {
            flush(&mut cur, &cur_heading, &mut out);
            has_body = false;
            cur_heading = heading_text(&path);
            for (s, e) in split_long(&text[b.start..b.end], b.start, TARGET_CHARS) {
                out.push(Chunk {
                    start: s,
                    end: e,
                    heading: cur_heading.clone(),
                    content: text[s..e].to_string(),
                });
            }
            continue;
        }
        match cur {
            Some((s, _, c)) if c + chars <= TARGET_CHARS || !has_body => cur = Some((s, b.end, c + chars)),
            Some(_) => {
                flush(&mut cur, &cur_heading, &mut out);
                cur_heading = heading_text(&path);
                cur = Some((b.start, b.end, chars));
            }
            None => {
                cur_heading = heading_text(&path);
                cur = Some((b.start, b.end, chars));
            }
        }
        has_body = true;
    }
    flush(&mut cur, &cur_heading, &mut out);
    out
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;

    fn check_offsets(text: &str, chunks: &[Chunk]) {
        for c in chunks {
            assert_eq!(&text[c.start..c.end], c.content);
            assert!(c.content.chars().count() <= MAX_CHARS);
            assert!(!c.content.trim().is_empty());
        }
        for w in chunks.windows(2) {
            assert!(w[0].end <= w[1].start, "chunks must not overlap");
        }
    }

    #[test]
    fn markdown_sections_become_chunks_with_heading_paths() {
        let text = "# Trip\n\nIntro line.\n\n## Day 1\n\nWe visit Lyon.\n\n### Food\n\nBouchon.\n\n## Day 2\n\nAnnecy.\n";
        let chunks = chunk(text, Format::Markdown);
        check_offsets(text, &chunks);
        assert_eq!(chunks.len(), 3);
        assert_eq!(chunks[0].heading.as_deref(), Some("Trip"));
        assert_eq!(chunks[1].heading.as_deref(), Some("Trip > Day 1"));
        assert!(chunks[1].content.contains("Bouchon"));
        assert_eq!(chunks[2].heading.as_deref(), Some("Trip > Day 2"));
    }

    #[test]
    fn headings_stay_with_their_text() {
        let text = "# Garden plan\n\n## Tomatoes\n\nPlant in April.\n\n## Roses\n\nPrune in February.\n";
        let chunks = chunk(text, Format::Markdown);
        check_offsets(text, &chunks);
        assert_eq!(chunks.len(), 2);
        assert!(chunks[0].content.starts_with("# Garden plan"));
        assert_eq!(chunks[0].heading.as_deref(), Some("Garden plan > Tomatoes"));
        assert_eq!(chunks[1].heading.as_deref(), Some("Garden plan > Roses"));
    }

    #[test]
    fn long_paragraphs_split_on_sentences() {
        let sentence = "This sentence is about the weather in a small town. ";
        let text = sentence.repeat(120);
        let chunks = chunk(&text, Format::Plain);
        check_offsets(&text, &chunks);
        assert!(chunks.len() >= 4);
        assert!(chunks.iter().all(|c| c.content.ends_with('.')));
    }

    #[test]
    fn huge_words_are_cut_on_characters() {
        let text = "é".repeat(5000);
        let chunks = chunk(&text, Format::Plain);
        check_offsets(&text, &chunks);
        assert_eq!(
            chunks.iter().map(|c| c.content.chars().count()).sum::<usize>(),
            5000
        );
    }

    #[test]
    fn code_fences_are_kept_whole() {
        let text = "Before.\n\n```\nfn main() {\n\n    x();\n}\n```\n\nAfter.";
        let chunks = chunk(text, Format::Markdown);
        check_offsets(text, &chunks);
        assert_eq!(chunks.len(), 1);
        assert!(chunks[0].content.contains("x();"));
    }

    #[test]
    fn empty_text_has_no_chunks() {
        assert!(chunk("\n\n  \n", Format::Plain).is_empty());
    }
}
