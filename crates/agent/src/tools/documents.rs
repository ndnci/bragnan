//! The text of documents that are not plain text: PDF, Word, Excel, PowerPoint, web pages and
//! emails (ADR-0099). Parsers of untrusted documents can crash or blow up, so the text is never
//! extracted here: the worker hands in [`Extract`], which runs the extractor in a process of its own
//! with limits (`bragnan-worker extract`). Read in parts, a document is extracted once: its text is
//! kept for a while, for the parts that follow.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use bragnan_db::db_err;
use bragnan_memory::extract::{ExtractError, Extracted, Kind};
use bragnan_providers::BoxFuture;

use super::{ToolCtx, ToolError};
use crate::recordings::Ears;
use crate::runs;
use crate::scans::{self, Eyes, Reader};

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
    /// Reads scans and photos (ADR-0160), where the instance allows it.
    eyes: Option<Eyes>,
    /// Writes down recordings (ADR-0167), where the instance allows it.
    ears: Option<Ears>,
    kept: Mutex<VecDeque<(String, Instant, Arc<Extracted>)>>,
}

impl Documents {
    pub fn new(extract: Extract, eyes: Option<Eyes>, ears: Option<Ears>) -> Arc<Self> {
        Arc::new(Self {
            extract,
            eyes,
            ears,
            kept: Mutex::new(VecDeque::new()),
        })
    }

    /// For a registry that only lists the tools (the API's): nothing is read there.
    pub fn listed_only() -> Arc<Self> {
        let nothing: Extract = Arc::new(|_, _| {
            Box::pin(async {
                Err(ExtractError::Unreadable(
                    "documents are read by the worker".into(),
                ))
            })
        });
        Self::new(nothing, None, None)
    }

    pub fn ears(&self) -> Option<&Ears> {
        self.ears.as_ref()
    }

    /// The text kept under `key`, if it is still fresh.
    pub fn kept(&self, key: &str) -> Option<Arc<Extracted>> {
        let mut kept = self.kept.lock().unwrap_or_else(|e| e.into_inner());
        kept.retain(|(_, at, _)| at.elapsed() < KEEP_FOR);
        kept.iter().find(|(k, _, _)| k == key).map(|(_, _, t)| t.clone())
    }

    /// What kind of document a file is, when its text can be read here: photos too, if scans are read.
    pub fn kind(&self, mime: &str, name: &str) -> Option<Kind> {
        let kind = match self.eyes {
            Some(_) => Kind::detect_seen(mime, Some(name)),
            None => Kind::detect(mime, Some(name)),
        };
        kind.filter(|k| readable(*k))
    }

    /// The text of `bytes`, extracted once and kept under `key` (what identifies the document and
    /// its version: a file's digest, an address).
    pub async fn text(
        &self,
        ctx: &ToolCtx,
        key: &str,
        kind: Kind,
        bytes: Vec<u8>,
    ) -> Result<Arc<Extracted>, ToolError> {
        if let Some(t) = self.kept(key) {
            return Ok(t);
        }
        let text = self.extract(ctx, kind, bytes).await?;
        Ok(self.keep(key, text))
    }

    /// The text of `bytes`, in the extractor's own process; the pages that have none are read from their
    /// picture, for the request of `ctx`.
    pub async fn extract(&self, ctx: &ToolCtx, kind: Kind, bytes: Vec<u8>) -> Result<Extracted, ToolError> {
        let Some(eyes) = self.eyes.as_ref().filter(|_| kind.may_be_scanned()) else {
            return (self.extract)(kind, bytes).await.map_err(|e| match e {
                ExtractError::Empty if kind.may_be_scanned() => ToolError::Failed(
                    "The document has no text to read: it may be scanned pages or pictures only, and \
                     reading those is turned off on this instance (Administration → Features)."
                        .into(),
                ),
                e => refused(&e),
            });
        };
        let bytes = Arc::new(bytes);
        let found = match kind {
            Kind::Picture => Err(ExtractError::Empty),
            _ => (self.extract)(kind, bytes.to_vec()).await,
        };
        if !scans::to_be_seen(kind, &found) {
            return found.map_err(|e| refused(&e));
        }
        let mut tx = ctx.db.scoped(ctx.scope).await?;
        let run = runs::get(&mut tx, ctx.run_id).await?;
        tx.commit().await.map_err(db_err)?;
        let reader = Reader {
            db: &ctx.db,
            envelope: &ctx.envelope,
            scope: ctx.scope,
            run: &run,
            step_id: Some(ctx.step_id),
            cancel: &ctx.cancel,
        };
        match (eyes.read(reader, kind, bytes).await, found) {
            (Ok(text), _) => Ok(text),
            // What the file says as text is still true.
            (Err(_), Ok(found)) => Ok(found),
            (Err(why), Err(_)) => Err(ToolError::Failed(format!(
                "The document could not be read: {why}."
            ))),
        }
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

fn refused(e: &ExtractError) -> ToolError {
    ToolError::Failed(match e {
        ExtractError::TooLarge => "The document is too large to be read.".into(),
        ExtractError::Empty => "The document has no text to read.".into(),
        ExtractError::Unreadable(why) => format!("The document could not be read: {why}."),
    })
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

    #[test]
    fn the_last_texts_are_kept_for_their_parts() {
        let docs = Documents::listed_only();
        docs.keep("file:1", extracted("first"));
        assert_eq!(docs.kept("file:1").unwrap().text, "first");
        for n in 0..KEPT {
            docs.keep(&format!("file:{}", n + 2), extracted("other"));
        }
        assert!(docs.kept("file:1").is_none(), "the oldest is let go");
    }

    #[test]
    fn photos_are_documents_only_where_scans_are_read() {
        let docs = Documents::listed_only();
        assert_eq!(docs.kind("image/png", "receipt.png"), None);
        assert_eq!(docs.kind("application/pdf", "rent.pdf"), Some(Kind::Pdf));
        assert_eq!(docs.kind("text/plain", "notes.txt"), None);
        let draw: scans::Draw = Arc::new(|_, _, _| Box::pin(async { Err(ExtractError::Empty) }));
        let eyes = Eyes::new(draw, bragnan_core::config::Mode::Production);
        let nothing: Extract = Arc::new(|_, _| Box::pin(async { Err(ExtractError::Empty) }));
        let docs = Documents::new(nothing, Some(eyes), None);
        assert_eq!(docs.kind("image/png", "receipt.png"), Some(Kind::Picture));
    }
}
