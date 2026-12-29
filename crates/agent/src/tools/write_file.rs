//! Writing a text file in Files (ADR-0110): a new one, or a new version of one that is there, whole
//! or by replacing passages. The person does the same by hand in Files, Edit. Every version is kept,
//! so a change is undone in one press.

use std::sync::{Arc, LazyLock};
use std::time::Duration;

use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::db_err;
use bragnan_files::{self as files, Limits, MAX_EDIT_BYTES, Stores, Upload, links};
use bragnan_providers::BoxFuture;
use futures_util::StreamExt;
use serde_json::{Value, json};
use time::OffsetDateTime;
use uuid::Uuid;

use super::files::{is_text, size_text};
use super::{Effect, Risk, Subject, Tool, ToolCtx, ToolDef, ToolError, ToolOutput};

pub const WRITE_FILE: &str = "write_file";
/// Passages replaced by one call, at most.
const MAX_CHANGES: usize = 50;

static WRITE: LazyLock<ToolDef> = LazyLock::new(|| ToolDef {
    name: WRITE_FILE,
    title: "Write a text file in Files",
    description: "Writes a text file in the person's Files: notes, Markdown, code, CSV, JSON, settings... A \
                  new file: `name` (with its extension) and `text`. An existing one: its `file_id`, and \
                  either `text`, the whole new content, or `changes`, passages to replace, each `find` being \
                  copied exactly from the file and found once in it; read the file first with read_file. \
                  The previous version is kept: the person can go back to it. Not for PDF, office \
                  documents or pictures.",
    parameters: json!({
        "type": "object",
        "properties": {
            "file_id": { "type": "string", "maxLength": 40, "description": "The file to change, from find_files or the conversation" },
            "name": { "type": "string", "minLength": 1, "maxLength": 200, "description": "A new file: its name, such as notes.md" },
            "text": { "type": "string", "maxLength": 200_000, "description": "The whole content" },
            "changes": {
                "type": "array", "minItems": 1, "maxItems": MAX_CHANGES,
                "items": {
                    "type": "object",
                    "properties": {
                        "find": { "type": "string", "minLength": 1, "maxLength": 20_000 },
                        "replace": { "type": "string", "maxLength": 50_000 }
                    },
                    "required": ["find", "replace"],
                    "additionalProperties": false
                }
            }
        },
        "additionalProperties": false
    }),
    effect: Effect::Write,
    risk: Risk::Low,
    timeout: Duration::from_secs(60),
    internal: false,
    core: false,
});

pub struct WriteFile {
    pub stores: Arc<Stores>,
    pub limits: Limits,
}

fn invalid(message: impl Into<String>) -> ToolError {
    ToolError::Invalid(message.into())
}

fn explain(e: Error) -> ToolError {
    match e.kind {
        ErrorKind::NotFound => invalid("No file with this id in Files: use find_files."),
        ErrorKind::Validation | ErrorKind::Forbidden => ToolError::Invalid(e.message),
        ErrorKind::Conflict => {
            invalid("The file has changed since it was read. Read it again, then make the change.")
        }
        _ => ToolError::Failed(e.message),
    }
}

/// The text with every passage replaced, each looked for in what the ones before it left.
fn changed(text: &str, changes: &[Value]) -> Result<String, ToolError> {
    // What the model read has the line ends of any text; the file keeps its own.
    let windows = text.contains("\r\n");
    let mut now = text.replace("\r\n", "\n");
    for (i, c) in changes.iter().enumerate() {
        let find = c["find"].as_str().unwrap_or_default().replace("\r\n", "\n");
        let with = c["replace"].as_str().unwrap_or_default().replace("\r\n", "\n");
        match now.matches(&find).count() {
            1 => now = now.replacen(&find, &with, 1),
            0 => {
                return Err(invalid(format!(
                    "Change {}: this passage is not in the file. Copy it exactly from read_file. Nothing was saved.",
                    i + 1
                )));
            }
            n => {
                return Err(invalid(format!(
                    "Change {}: this passage is {n} times in the file. Add what is around it. Nothing was saved.",
                    i + 1
                )));
            }
        }
    }
    Ok(if windows { now.replace('\n', "\r\n") } else { now })
}

impl WriteFile {
    /// The file to change, with its content when passages of it are replaced.
    async fn current(&self, ctx: &ToolCtx, id: Uuid, read: bool) -> Result<(files::File, String), ToolError> {
        let mut tx = ctx.db.scoped(ctx.scope).await?;
        let file = files::get(&mut tx, id).await.map_err(explain)?;
        if file.deleted_at.is_some() {
            return Err(invalid("This file is in the trash."));
        }
        if !is_text(&file.mime) {
            return Err(invalid(format!(
                "“{}” is not a text file ({}): it cannot be changed with this tool.",
                file.name, file.mime
            )));
        }
        // Whoever has the link would read what is written, and the person did not decide that.
        let now = OffsetDateTime::now_utc();
        if links::list(&mut tx, id)
            .await?
            .iter()
            .any(|l| l.revoked_at.is_none() && l.expires_at > now)
        {
            return Err(invalid(format!(
                "“{}” is shared by a link: whoever has it would read the change. Write a new file instead, \
                 and tell the person, who can edit this one in Files.",
                file.name
            )));
        }
        if !read {
            tx.commit().await.map_err(db_err)?;
            return Ok((file, String::new()));
        }
        if file.size > MAX_EDIT_BYTES {
            return Err(invalid(format!(
                "“{}” is too large to be changed here ({}, at most {}).",
                file.name,
                size_text(file.size),
                size_text(MAX_EDIT_BYTES)
            )));
        }
        let d = files::download(&mut tx, id, Some(file.current_version))
            .await
            .map_err(explain)?;
        tx.commit().await.map_err(db_err)?;
        let unreadable = || ToolError::Failed("The file could not be read from Files.".into());
        let mut stream = files::open(&self.stores, ctx.db.system(), &d)
            .await
            .map_err(|_| unreadable())?;
        let mut bytes = Vec::with_capacity(d.size.max(0) as usize);
        while let Some(chunk) = stream.next().await {
            bytes.extend_from_slice(&chunk.map_err(|_| unreadable())?);
        }
        // Another encoding would be lost by writing the text back.
        let text = String::from_utf8(bytes)
            .map_err(|_| invalid(format!("“{}” is not written in UTF-8.", file.name)))?;
        Ok((file, text))
    }
}

impl Tool for WriteFile {
    fn def(&self) -> &ToolDef {
        &WRITE
    }

    fn call(&self, ctx: ToolCtx, args: Value) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let id = args["file_id"].as_str().map(str::trim).filter(|s| !s.is_empty());
            let name = args["name"].as_str().map(str::trim).filter(|s| !s.is_empty());
            let text = args["text"].as_str();
            let changes = args["changes"].as_array();
            let (replace, name, text) = match (id, name, text, changes) {
                (Some(id), _, text, changes) if text.is_some() != changes.is_some() => {
                    let id = Uuid::parse_str(id)
                        .map_err(|_| invalid("file_id is the id of a file: use find_files."))?;
                    let (file, now) = self.current(&ctx, id, changes.is_some()).await?;
                    let text = match (text, changes) {
                        (Some(t), _) => t.to_owned(),
                        (None, Some(c)) => changed(&now, c)?,
                        (None, None) => return Err(invalid("Give text or changes.")),
                    };
                    (Some((id, file.current_version)), file.name, text)
                }
                (Some(_), ..) => return Err(invalid("Give either text, the whole content, or changes.")),
                (None, Some(name), Some(text), None) => (None, name.to_owned(), text.to_owned()),
                (None, ..) => return Err(invalid("A new file needs name and text.")),
            };
            let staged = bragnan_storage::stage::stage_bytes(&self.stores.staging_dir(), text.as_bytes())
                .await
                .map_err(|_| ToolError::Failed("The file could not be written.".into()))?;
            let up = Upload {
                name,
                replace: replace.map(|(id, _)| id),
                base: replace.map(|(_, version)| version),
                provenance: Some(json!({ "source": "agent", "run_id": ctx.run_id, "step_id": ctx.step_id })),
                ..Default::default()
            };
            let stored =
                files::store_upload(&ctx.db, &self.stores, ctx.scope, &up, &staged, self.limits).await;
            staged.discard().await;
            let mut f = stored.map_err(explain)?;
            let (content, summary) = if replace.is_some() {
                (
                    format!(
                        "Saved version {} of “{}” ({}). The one before is kept.",
                        f.current_version,
                        f.name,
                        size_text(f.size)
                    ),
                    said!("Changed “{name}” in Files.", name = f.name),
                )
            } else {
                let folder = crate::habits::file_made(&ctx.db, ctx.scope, &mut f).await;
                (
                    format!(
                        "Saved “{}” in Files ({}), file id {}.{}",
                        f.name,
                        size_text(f.size),
                        f.id,
                        crate::habits::filed(folder.as_ref())
                    ),
                    said!("Wrote “{name}” in Files.", name = f.name),
                )
            };
            Ok(ToolOutput {
                content,
                summary,
                subject: Subject::new("file", f.id),
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with(text: &str, pairs: &[(&str, &str)]) -> Result<String, String> {
        let changes: Vec<Value> = pairs
            .iter()
            .map(|(f, r)| json!({ "find": f, "replace": r }))
            .collect();
        changed(text, &changes).map_err(|e| match e {
            ToolError::Invalid(m) => m,
            _ => "another error".into(),
        })
    }

    #[test]
    fn passages_are_replaced_in_order() {
        assert_eq!(
            with("a = 1\nb = 2\n", &[("a = 1", "a = 3"), ("a = 3\nb", "c")]).as_deref(),
            Ok("c = 2\n")
        );
    }

    #[test]
    fn a_passage_is_found_once_or_nothing_changes() {
        assert!(with("one two", &[("three", "")]).is_err_and(|m| m.contains("not in the file")));
        assert!(with("a a", &[("a", "b")]).is_err_and(|m| m.contains("2 times")));
    }

    #[test]
    fn the_line_ends_of_the_file_stay() {
        assert_eq!(
            with("a\r\nb\r\n", &[("a\nb", "a\nc\nb")]).as_deref(),
            Ok("a\r\nc\r\nb\r\n")
        );
    }
}
