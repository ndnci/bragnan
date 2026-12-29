//! Word, Excel and PowerPoint files written in Files (ADR-0162), from what the model says is in them. They
//! are put together by this program (`bragnan-office`): no sandbox, no office suite, nothing sent anywhere.

use std::ops::Range;
use std::sync::{Arc, LazyLock};
use std::time::Duration;

use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::db_err;
use bragnan_files::{self as files, Limits, Stores, Upload, links, picture};
use bragnan_office::{About, Content, Look, Picture, Pictures};
use bragnan_providers::BoxFuture;
use futures_util::StreamExt;
use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag};
use serde_json::{Value, json};
use time::OffsetDateTime;
use uuid::Uuid;

use super::files::size_text;
use super::{Effect, Risk, Subject, Tool, ToolCtx, ToolDef, ToolError, ToolOutput};

pub const WRITE_OFFICE_FILE: &str = "write_office_file";
/// What a file written here says of itself, so that it can be written again and one of the person never is.
const MADE: &str = "office";
/// The widest or highest a picture is kept at: sharp on a wall, and light.
const PICTURE_SIDE: u32 = 1_920;
/// The largest picture taken from Files.
const PICTURE_BYTES: i64 = 30 * 1024 * 1024;
const MOST_PICTURES: usize = 30;

static WRITE: LazyLock<ToolDef> = LazyLock::new(|| {
    let points = json!({
        "type": "array", "maxItems": 14,
        "description": "Short lines; **bold** is allowed. A line with others under it is {text, under}",
        "items": { "anyOf": [
            { "type": "string", "maxLength": 600 },
            {
                "type": "object",
                "properties": {
                    "text": { "type": "string", "maxLength": 600 },
                    "under": { "type": "array", "maxItems": 8, "items": { "type": "string", "maxLength": 400 } }
                },
                "required": ["text", "under"],
                "additionalProperties": false
            }
        ] }
    });
    let kinds = json!({ "type": "string", "enum": ["columns", "bars", "line", "pie"] });
    // In pieces: whole, it goes past what the compiler unfolds of one `json!`.
    let side_by_side = json!({
        "type": "array", "minItems": 2, "maxItems": 4,
        "items": {
            "type": "object",
            "properties": { "title": { "type": "string", "maxLength": 100 }, "points": points },
            "required": ["title", "points"],
            "additionalProperties": false
        }
    });
    let numbers = json!({
        "type": "array", "minItems": 1, "maxItems": 6,
        "items": {
            "type": "object",
            "properties": {
                "value": { "type": "string", "maxLength": 30, "description": "As it is read: 42%, 1.2 M€" },
                "label": { "type": "string", "maxLength": 150 }
            },
            "required": ["value", "label"],
            "additionalProperties": false
        }
    });
    let table = json!({
        "type": "object",
        "properties": {
            "head": { "type": "array", "minItems": 1, "maxItems": 8, "items": { "type": "string", "maxLength": 100 } },
            "rows": {
                "type": "array", "minItems": 1, "maxItems": 20,
                "items": { "type": "array", "maxItems": 8, "items": { "type": "string", "maxLength": 300 } }
            }
        },
        "required": ["head", "rows"],
        "additionalProperties": false
    });
    let quote = json!({
        "type": "object",
        "properties": { "text": { "type": "string", "maxLength": 800 }, "author": { "type": "string", "maxLength": 150 } },
        "required": ["text"],
        "additionalProperties": false
    });
    let slide_chart = json!({
        "type": "object",
        "properties": {
            "kind": kinds,
            "labels": { "type": "array", "minItems": 1, "maxItems": 60, "items": { "type": "string", "maxLength": 80 } },
            "series": {
                "type": "array", "minItems": 1, "maxItems": 6,
                "items": {
                    "type": "object",
                    "properties": {
                        "name": { "type": "string", "maxLength": 80 },
                        "values": { "type": "array", "maxItems": 60, "items": { "type": ["number", "null"] }, "description": "One for each label" }
                    },
                    "required": ["values"],
                    "additionalProperties": false
                }
            },
            "unit": { "type": "string", "maxLength": 12, "description": "Written after each number: %, €" }
        },
        "required": ["kind", "labels", "series"],
        "additionalProperties": false
    });
    let sheet_chart = json!({
        "type": "object",
        "properties": {
            "kind": kinds,
            "title": { "type": "string", "maxLength": 150 },
            "labels": { "type": "string", "maxLength": 100, "description": "The title of the column of the names" },
            "values": { "type": "array", "minItems": 1, "maxItems": 6, "items": { "type": "string", "maxLength": 100 }, "description": "The titles of the columns to show" }
        },
        "required": ["kind", "labels", "values"],
        "additionalProperties": false
    });
    let sheet_columns = json!({
        "type": "array", "minItems": 1, "maxItems": 60,
        "description": "They are written on line 1: the first row is line 2",
        "items": {
            "type": "object",
            "properties": {
                "title": { "type": "string", "maxLength": 100 },
                "format": {
                    "type": "string", "enum": ["text", "number", "money", "percent", "date", "date_time"],
                    "description": "text when left out. percent: 0.25 is shown 25%. date: 2026-12-25"
                },
                "currency": { "type": "string", "maxLength": 8, "description": "For money: €, $, CHF" },
                "decimals": { "type": "integer", "minimum": 0, "maximum": 8 }
            },
            "required": ["title"],
            "additionalProperties": false
        }
    });
    let document = json!({
        "type": "object",
        "properties": {
            "text": {
                "type": "string", "minLength": 1, "maxLength": 300_000,
                "description": "The text in Markdown: `# ` its title on the first line, `## ` its parts, lists, \
                                tables, quotes, code, links. A picture of Files: ![what it shows](file:ID). A chart: \
                                a ```view:chart block, as in an answer. `<!-- page -->` alone on a line starts a page"
            },
            "subtitle": { "type": "string", "maxLength": 300 },
            "cover": { "type": "boolean", "description": "The title on a page of its own: for a long document" },
            "contents": { "type": "boolean", "description": "A table of contents: for a long document" },
            "landscape": { "type": "boolean" }
        },
        "required": ["text"],
        "additionalProperties": false
    });
    let slides = json!({
        "type": "array", "minItems": 1, "maxItems": 80,
        "description": "One idea a slide, its title a full thought. Start with a cover. Besides points, a slide \
                        shows one of columns, numbers, quote, table, chart, picture",
        "items": {
            "type": "object",
            "properties": {
                "kind": { "type": "string", "enum": ["cover", "section", "content"], "description": "content when left out" },
                "title": { "type": "string", "minLength": 1, "maxLength": 200 },
                "subtitle": { "type": "string", "maxLength": 200 },
                "points": points,
                "columns": side_by_side,
                "numbers": numbers,
                "quote": quote,
                "table": table,
                "chart": slide_chart,
                "picture": { "type": "string", "maxLength": 60, "description": "file:ID, a picture of Files" },
                "picture_shows": { "type": "string", "maxLength": 300, "description": "What it shows, for who does not see it" },
                "notes": { "type": "string", "maxLength": 4000, "description": "What the person says, seen by them alone" }
            },
            "required": ["title"],
            "additionalProperties": false
        }
    });
    let sheets = json!({
        "type": "array", "minItems": 1, "maxItems": 20,
        "items": {
            "type": "object",
            "properties": {
                "name": { "type": "string", "minLength": 1, "maxLength": 31 },
                "columns": sheet_columns,
                "rows": {
                    "type": "array", "maxItems": 5000,
                    "description": "Numbers as numbers. A text that starts with = is a formula, in English with commas: \
                                    =C2*D2, =SUM(Costs!E2:E9). Prefer a formula to a result you worked out",
                    "items": { "type": "array", "maxItems": 60, "items": { "type": ["string", "number", "boolean", "null"], "maxLength": 5000 } }
                },
                "total": { "type": "string", "maxLength": 40, "description": "The word (Total) of a last line that adds up numbers and amounts" },
                "chart": sheet_chart
            },
            "required": ["name", "columns", "rows"],
            "additionalProperties": false
        }
    });
    ToolDef {
        name: WRITE_OFFICE_FILE,
        title: "Write a Word, Excel or PowerPoint file",
        description: "Writes a Word document (.docx), a PowerPoint presentation (.pptx) or an Excel workbook (.xlsx) \
                      in the person's Files, ready to open and to go on with. Give `name` and exactly one of \
                      `document`, `slides` or `sheets`. Write the whole content, in the person's language, from what \
                      you know or have read: no filler, no invented figures. To correct a file you wrote with this \
                      tool, give its `file_id` and the whole content again: it becomes a new version. A file of the \
                      person is never written over: write a new one. For a PDF, or to change a file of the person \
                      while keeping its layout, use the workshop when it is available.",
        parameters: json!({
            "type": "object",
            "properties": {
                "name": { "type": "string", "minLength": 1, "maxLength": 200, "description": "The name of the file, such as Budget 2027.xlsx" },
                "file_id": { "type": "string", "maxLength": 40, "description": "A file this tool wrote, to write again" },
                "look": {
                    "type": "string", "enum": Look::ALL,
                    "description": "plain (blue, the usual one), forest (green), sunset (warm), classic (black and grey, serif headings), night (dark slides)"
                },
                "document": document,
                "slides": slides,
                "sheets": sheets
            },
            "required": ["name"],
            "additionalProperties": false
        }),
        effect: Effect::Write,
        risk: Risk::Low,
        timeout: Duration::from_secs(120),
        internal: false,
        core: false,
    }
});

pub struct WriteOffice {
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
            invalid("The file has just been changed by somebody. Write a new one instead.")
        }
        _ => ToolError::Failed(e.message),
    }
}

/// What the call gives, as exactly one kind of file.
fn content(args: &Value) -> Result<Content, ToolError> {
    let given: Vec<&str> = ["document", "slides", "sheets"]
        .into_iter()
        .filter(|k| args.get(k).is_some_and(|v| !v.is_null()))
        .collect();
    let [kind] = given[..] else {
        return Err(invalid(
            "Give exactly one of document (Word), slides (PowerPoint) or sheets (Excel).",
        ));
    };
    serde_json::from_value(json!({ kind: args[kind] }))
        .map_err(|e| invalid(format!("{kind} cannot be read: {e}.")))
}

/// The name of the file with the ending of its kind, whatever the one it was given.
fn named(name: &str, extension: &str) -> String {
    let name = name.trim();
    let lower = name.to_ascii_lowercase();
    let stem = [".docx", ".doc", ".pptx", ".ppt", ".xlsx", ".xls"]
        .into_iter()
        .find(|e| lower.ends_with(e))
        .map_or(name, |e| &name[..name.len() - e.len()]);
    let stem = stem.trim_end_matches('.').trim();
    format!("{}.{extension}", if stem.is_empty() { "Document" } else { stem })
}

/// The views of a text (ADR-0093): blocks of code named `view:…`.
fn views(text: &str) -> Vec<Range<usize>> {
    Parser::new_ext(text, Options::ENABLE_TABLES)
        .into_offset_iter()
        .filter_map(|(e, range)| match e {
            Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(info)))
                if info.trim_start().starts_with("view:") =>
            {
                Some(range)
            }
            _ => None,
        })
        .collect()
}

/// `text` with its charts as pictures and its other views written out, as an email has them.
fn without_views(text: &str, locale: &str, pictures: &mut Pictures) -> String {
    let words = &bragnan_notify::text::texts(locale).views;
    let shows = bragnan_views::Shows {
        pictures: true,
        ..Default::default()
    };
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    for range in views(text) {
        out.push_str(&text[at..range.start]);
        at = range.end;
        let plain = bragnan_views::plain(&text[range], words, locale, shows);
        for p in plain.pictures {
            let name = format!("view:{}", pictures.len());
            let title = p.title.replace(['[', ']', '\n'], " ");
            out.push_str(&format!("\n![{title}]({name})\n"));
            if let Some(p) = drawn(p.png) {
                pictures.insert(name, p);
            }
        }
        out.push_str(&plain.markdown);
        out.push('\n');
    }
    out.push_str(&text[at..]);
    out
}

/// A PNG made here, with its size. It is drawn at twice its size, to be sharp.
fn drawn(png: Vec<u8>) -> Option<Picture> {
    let size = |at: usize| Some(u32::from_be_bytes(png.get(at..at + 4)?.try_into().ok()?));
    let (width, height) = (size(16)? / 2, size(20)? / 2);
    Some(Picture {
        bytes: png,
        jpeg: false,
        width,
        height,
    })
}

impl WriteOffice {
    /// A picture of Files, read, made upright, cut down to what a page shows and encoded again.
    async fn picture(&self, ctx: &ToolCtx, name: &str) -> Result<Picture, ToolError> {
        let id = name
            .strip_prefix("file:")
            .and_then(|id| Uuid::parse_str(id.trim()).ok())
            .ok_or_else(|| {
                invalid(format!(
                    "“{name}” is not a picture of Files: write file:ID, with an id from find_files. A picture of \
                     the web is saved in Files first."
                ))
            })?;
        let mut tx = ctx.db.scoped(ctx.scope).await?;
        let file = files::get(&mut tx, id).await.map_err(explain)?;
        if !["image/png", "image/jpeg", "image/webp"].contains(&file.mime.as_str()) {
            return Err(invalid(format!(
                "“{}” is not a picture in PNG, JPEG or WebP.",
                file.name
            )));
        }
        if file.size > PICTURE_BYTES {
            return Err(invalid(format!(
                "“{}” is too large ({}, at most {}).",
                file.name,
                size_text(file.size),
                size_text(PICTURE_BYTES)
            )));
        }
        let d = files::download(&mut tx, id, None).await.map_err(explain)?;
        tx.commit().await.map_err(db_err)?;
        let unreadable = || ToolError::Failed(format!("“{}” could not be read from Files.", file.name));
        let mut stream = files::open(&self.stores, ctx.db.system(), &d)
            .await
            .map_err(|_| unreadable())?;
        let mut bytes = Vec::with_capacity(d.size.max(0) as usize);
        while let Some(chunk) = stream.next().await {
            bytes.extend_from_slice(&chunk.map_err(|_| unreadable())?);
        }
        let (made, (width, height)) = tokio::task::spawn_blocking(move || {
            picture::fitted_from(&bytes, PICTURE_SIDE, PICTURE_BYTES as usize)
        })
        .await
        .map_err(|_| unreadable())?
        .map_err(|_| invalid(format!("“{}” is not a picture that can be read.", file.name)))?;
        Ok(Picture {
            jpeg: made.content_type == "image/jpeg",
            width,
            height,
            bytes: made.bytes,
        })
    }

    /// A file this tool wrote, that may be written again; with its version.
    async fn mine(&self, ctx: &ToolCtx, id: &str, extension: &str) -> Result<files::File, ToolError> {
        let id = Uuid::parse_str(id).map_err(|_| invalid("file_id is the id of a file: use find_files."))?;
        let mut tx = ctx.db.scoped(ctx.scope).await?;
        let file = files::get(&mut tx, id).await.map_err(explain)?;
        if file.deleted_at.is_some() {
            return Err(invalid("This file is in the trash."));
        }
        if file.provenance["made"] != MADE
            || !file.name.to_ascii_lowercase().ends_with(&format!(".{extension}"))
        {
            return Err(invalid(format!(
                "“{}” was not written by this tool as a .{extension}: writing over it would lose what the person \
                 put in it. Write a new file, without file_id.",
                file.name
            )));
        }
        let now = OffsetDateTime::now_utc();
        // Whoever has the link would read what is written, and the person did not decide that.
        if links::list(&mut tx, id)
            .await?
            .iter()
            .any(|l| l.revoked_at.is_none() && l.expires_at > now)
        {
            return Err(invalid(format!(
                "“{}” is shared by a link: whoever has it would read the change. Write a new file, and tell the \
                 person.",
                file.name
            )));
        }
        tx.commit().await.map_err(db_err)?;
        Ok(file)
    }
}

impl Tool for WriteOffice {
    fn def(&self) -> &ToolDef {
        &WRITE
    }

    fn call(&self, ctx: ToolCtx, args: Value) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let mut content = content(&args)?;
            let extension = content.extension();
            let look: Look = match args.get("look").filter(|l| !l.is_null()) {
                Some(l) => serde_json::from_value(l.clone())
                    .map_err(|_| invalid(format!("look is one of {}.", Look::ALL.join(", "))))?,
                None => Look::default(),
            };
            let replaced = match args["file_id"].as_str().map(str::trim).filter(|s| !s.is_empty()) {
                Some(id) => Some(self.mine(&ctx, id, extension).await?),
                None => None,
            };
            let name = match &replaced {
                Some(f) => f.name.clone(),
                None => named(args["name"].as_str().unwrap_or_default(), extension),
            };
            let mut tx = ctx.db.scoped(ctx.scope).await?;
            let (author, locale): (String, String) =
                sqlx::query_as("SELECT display_name, locale FROM users WHERE id = app_user()")
                    .fetch_one(&mut *tx)
                    .await
                    .map_err(db_err)?;
            tx.commit().await.map_err(db_err)?;

            let mut pictures = Pictures::new();
            if let Content::Document(d) = &mut content {
                d.text = without_views(&d.text, &locale, &mut pictures);
            }
            let mut wanted = content.pictures();
            wanted.sort();
            wanted.dedup();
            wanted.retain(|n| !pictures.contains_key(n));
            if wanted.len() > MOST_PICTURES {
                return Err(invalid(format!("A file holds {MOST_PICTURES} pictures at most.")));
            }
            for name in wanted {
                let picture = self.picture(&ctx, &name).await?;
                pictures.insert(name, picture);
            }
            let about = About {
                title: name.trim_end_matches(&format!(".{extension}")).to_owned(),
                author,
                language: locale,
            };
            let bytes = tokio::task::spawn_blocking(move || content.write(look, &about, &pictures))
                .await
                .map_err(|_| ToolError::Failed("The file could not be written.".into()))?
                .map_err(|e| ToolError::Invalid(e.0))?;
            let staged = bragnan_storage::stage::stage_bytes(&self.stores.staging_dir(), &bytes)
                .await
                .map_err(|_| ToolError::Failed("The file could not be written.".into()))?;
            let up = Upload {
                name,
                replace: replaced.as_ref().map(|f| f.id),
                base: replaced.as_ref().map(|f| f.current_version),
                provenance: Some(json!({
                    "source": "agent", "made": MADE, "run_id": ctx.run_id, "step_id": ctx.step_id,
                })),
                ..Default::default()
            };
            let stored =
                files::store_upload(&ctx.db, &self.stores, ctx.scope, &up, &staged, self.limits).await;
            staged.discard().await;
            let mut f = stored.map_err(explain)?;
            let folder = match replaced {
                Some(_) => None,
                None => crate::habits::file_made(&ctx.db, ctx.scope, &mut f).await,
            };
            // It is shown under the answer, to be opened there.
            let mut tx = ctx.db.scoped(ctx.scope).await?;
            crate::events::append(
                &mut tx,
                ctx.scope.tenant_id,
                ctx.run_id,
                Some(ctx.step_id),
                crate::protocol::EventType::MediaCreated,
                json!({ "use": "file", "files": [{ "id": f.id, "name": f.name, "mime": f.mime }] }),
            )
            .await?;
            tx.commit().await.map_err(db_err)?;
            let (content, summary) = if replaced.is_some() {
                (
                    format!(
                        "Saved version {} of “{}” ({}). The one before is kept.",
                        f.current_version,
                        f.name,
                        size_text(f.size)
                    ),
                    said!("Wrote “{name}” again in Files.", name = f.name),
                )
            } else {
                (
                    format!(
                        "Saved “{}” in Files ({}), file id {}.{} The person opens and downloads it from the answer.",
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

    #[test]
    fn a_file_has_the_ending_of_its_kind() {
        assert_eq!(named("Budget 2027", "xlsx"), "Budget 2027.xlsx");
        assert_eq!(named("Budget.XLSX", "xlsx"), "Budget.xlsx");
        assert_eq!(named("Plan.doc", "docx"), "Plan.docx");
        assert_eq!(named("v1.2 of the plan", "pptx"), "v1.2 of the plan.pptx");
        assert_eq!(named(".docx", "docx"), "Document.docx");
    }

    #[test]
    fn exactly_one_kind_is_given() {
        assert!(content(&json!({ "name": "a" })).is_err());
        assert!(content(&json!({ "document": { "text": "a" }, "sheets": [] })).is_err());
        assert!(content(&json!({ "document": { "text": "a" }, "sheets": null })).is_ok());
    }

    #[test]
    fn a_chart_of_a_text_becomes_a_picture() {
        let chart = json!({ "type": "bar", "title": "Sales", "labels": ["a", "b"], "series": [{ "name": "x", "values": [1, 2] }] });
        let text = format!("# T\n\nBefore\n\n```view:chart\n{chart}\n```\n\nAfter\n");
        let mut pictures = Pictures::new();
        let out = without_views(&text, "en", &mut pictures);
        assert!(
            out.contains("Before") && out.contains("After") && !out.contains("view:chart"),
            "{out}"
        );
        assert_eq!(pictures.len(), 1, "{out}");
        assert!(out.contains("(view:0)"), "{out}");
    }
}
