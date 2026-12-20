//! The text of documents that are not plain text: PDF, Word, Excel, PowerPoint, web pages and
//! emails (ADR-0099). Parsers of untrusted documents can crash or blow up, so the text is never
//! extracted here: the worker hands in [`Extract`], which runs the extractor in a process of its own
//! with limits (`bragnan-worker extract`). Read in parts, a document is extracted once: its text is
//! kept for a while, for the parts that follow.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use bragnan_memory::extract::{ExtractError, Extracted, Kind};
use bragnan_providers::BoxFuture;

use super::ToolError;

/// Extracts the text of a document, in a process of its own.
pub type Extract =
    Arc<dyn Fn(Kind, Vec<u8>) -> BoxFuture<'static, Result<Extracted, ExtractError>> + Send + Sync>;

/// Characters of one part: with its framing, a part stays under what a tool may return
/// ([`crate::executor::MAX_TOOL_OUTPUT_CHARS`]), like the parts of a text file.
pub const PART_CHARS: usize = 15_000;
/// Documents whose text is kept, the last ones read.
const KEPT: usize = 8;
/// How long a text is kept after it was extracted.
const KEEP_FOR: Duration = Duration::from_secs(15 * 60);

/// The kinds of documents whose text can be read, besides plain text.
pub fn readable(kind: Kind) -> bool {
    !matches!(kind, Kind::Text | Kind::Markdown)
}

/// Extracts documents and keeps their text for the parts that follow.
pub struct Documents {
    extract: Extract,
    kept: Mutex<VecDeque<(String, Instant, Arc<Extracted>)>>,
}

impl Documents {
    pub fn new(extract: Extract) -> Arc<Self> {
        Arc::new(Self {
            extract,
            kept: Mutex::new(VecDeque::new()),
        })
    }

    /// For a registry that only lists the tools (the API's): nothing is read there.
    pub fn listed_only() -> Arc<Self> {
        Self::new(Arc::new(|_, _| {
            Box::pin(async {
                Err(ExtractError::Unreadable(
                    "documents are read by the worker".into(),
                ))
            })
        }))
    }

    /// The text kept under `key`, if it is still fresh.
    pub fn kept(&self, key: &str) -> Option<Arc<Extracted>> {
        let mut kept = self.kept.lock().unwrap_or_else(|e| e.into_inner());
        kept.retain(|(_, at, _)| at.elapsed() < KEEP_FOR);
        kept.iter().find(|(k, _, _)| k == key).map(|(_, _, t)| t.clone())
    }

    /// The text of `bytes`, extracted once and kept under `key` (what identifies the document and
    /// its version: a file's digest, an address).
    pub async fn text(&self, key: &str, kind: Kind, bytes: Vec<u8>) -> Result<Arc<Extracted>, ToolError> {
        if let Some(t) = self.kept(key) {
            return Ok(t);
        }
        let text = self.extract(kind, bytes).await?;
        Ok(self.keep(key, text))
    }

    /// The text of `bytes`, in the extractor's own process.
    pub async fn extract(&self, kind: Kind, bytes: Vec<u8>) -> Result<Extracted, ToolError> {
        (self.extract)(kind, bytes).await.map_err(|e| match e {
            ExtractError::TooLarge => ToolError::Failed("The document is too large to be read.".into()),
            ExtractError::Empty => ToolError::Failed(
                "The document has no text to read: it may be scanned pages or pictures only.".into(),
            ),
            ExtractError::Unreadable(why) => {
                ToolError::Failed(format!("The document could not be read: {why}."))
            }
        })
    }

    /// Keeps `text` under `key` for the parts that follow.
    pub fn keep(&self, key: &str, text: Extracted) -> Arc<Extracted> {
        let text = Arc::new(text);
        let mut kept = self.kept.lock().unwrap_or_else(|e| e.into_inner());
        kept.retain(|(k, _, _)| k != key);
        kept.push_front((key.to_owned(), Instant::now(), text.clone()));
        kept.truncate(KEPT);
        text
    }
}

/// How many parts a text is read in (at least one).
pub fn part_count(text: &str) -> usize {
    text.len().div_ceil(PART_CHARS).max(1)
}

/// Part `part` (from 1) of `text`, cut between characters, never inside one: together the parts
/// miss and repeat nothing.
pub fn part(text: &str, part: usize) -> &str {
    let from = text.floor_char_boundary(part.saturating_sub(1) * PART_CHARS);
    let to = text.floor_char_boundary(part * PART_CHARS);
    &text[from..to]
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    use serde_json::json;

    fn extracted(text: &str) -> Extracted {
        Extracted {
            text: text.into(),
            markdown: false,
            title: None,
            metadata: json!({}),
        }
    }

    #[test]
    fn parts_cover_a_text_and_never_cut_a_character() {
        let text = "é".repeat(PART_CHARS); // two bytes each
        let parts = part_count(&text);
        assert_eq!(parts, 2);
        let joined: String = (1..=parts).map(|p| part(&text, p)).collect();
        assert_eq!(joined, text);
        assert_eq!(part_count(""), 1);
        assert_eq!(part("", 1), "");
    }

    #[tokio::test]
    async fn a_document_is_extracted_once_for_all_its_parts() {
        let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let counted = calls.clone();
        let docs = Documents::new(Arc::new(move |_, bytes| {
            counted.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Box::pin(async move { Ok(extracted(&String::from_utf8_lossy(&bytes))) })
        }));
        let a = docs.text("file:1", Kind::Pdf, b"first".to_vec()).await.unwrap();
        let b = docs.text("file:1", Kind::Pdf, b"other".to_vec()).await.unwrap();
        assert_eq!((a.text.as_str(), b.text.as_str()), ("first", "first"));
        assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 1);
        for n in 0..KEPT {
            docs.text(&format!("file:{}", n + 2), Kind::Pdf, vec![b'x'])
                .await
                .unwrap();
        }
        assert!(docs.kept("file:1").is_none(), "the oldest is let go");
    }

    #[tokio::test]
    async fn what_cannot_be_read_says_why() {
        let docs = Documents::new(Arc::new(|_, _| Box::pin(async { Err(ExtractError::Empty) })));
        let e = docs.text("k", Kind::Pdf, vec![]).await.err().unwrap();
        assert!(matches!(e, ToolError::Failed(m) if m.contains("scanned")));
        assert!(readable(Kind::Pdf) && readable(Kind::Docx) && !readable(Kind::Text));
    }
}
