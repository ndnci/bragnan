//! What the person shares from their browser with the extension (EX-001, ADR-0034).
//!
//! A clip is stored in Files, in a "From the browser" folder of the chosen workspace:
//! - a Markdown note with the address, the title, the selection and the page's text;
//! - the screenshot, when the person chose to send one.
//!
//! With `ask`, a run starts with the clip attached. The assistant reads attachments as data, never
//! as instructions (`bragnan_agent::attachments`). Only the host is audited, never the content.

use axum::{Json, extract::State, http::StatusCode};
use base64::Engine;
use bragnan_agent::runs::{self, StartRun};
use bragnan_core::{Error, access::Capability};
use bragnan_db::{AuditEntry, Tx, db_err, sqlx};
use bragnan_files::{self as files, File, Limits, Upload};
use serde::{Deserialize, Serialize};
use serde_json::json;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    auth::Authed,
    error::{ApiResult, Problem},
    routes::runs::CreatedRun,
    state::AppState,
};

/// Folder at the root of the workspace that receives clips.
pub const FOLDER: &str = "From the browser";
const MAX_URL: usize = 2048;
const MAX_TITLE: usize = 500;
const MAX_SELECTION: usize = 100_000;
const MAX_TEXT: usize = 1_000_000;
const MAX_NOTE: usize = 4000;
/// Largest screenshot, decoded.
pub const MAX_SCREENSHOT: usize = 10 * 1024 * 1024;
/// Request body limit for this route (the screenshot travels as base64).
pub const MAX_BODY: usize = MAX_SCREENSHOT * 4 / 3 + MAX_TEXT * 4 + 64 * 1024;

#[derive(Deserialize, ToSchema)]
pub struct ClipRequest {
    /// The page's address (`http` or `https`).
    pub url: String,
    pub title: Option<String>,
    /// The text the person selected.
    pub selection: Option<String>,
    /// The page's visible text, when the person chose to send it.
    pub text: Option<String>,
    /// A PNG or JPEG of the visible part of the page, base64, when the person chose to send one.
    pub screenshot: Option<String>,
    /// What the person wants the assistant to do with it (the message of the run).
    pub note: Option<String>,
    /// Where to keep it (the personal workspace by default).
    pub workspace_id: Option<Uuid>,
    /// Start a run with the clip attached; otherwise it is only kept in Files.
    #[serde(default)]
    pub ask: bool,
}

#[derive(Serialize, ToSchema)]
pub struct ClipCreated {
    /// The note, then the screenshot when there is one.
    pub files: Vec<File>,
    /// The run started with `ask`.
    pub run: Option<CreatedRun>,
}

fn limits(state: &AppState) -> Limits {
    Limits {
        default_quota: state.cfg.files.default_quota_bytes,
        scanning: state.cfg.files.clamav_addr.is_some(),
    }
}

fn too_long(field: &'static str, v: &Option<String>, max: usize) -> Result<(), Error> {
    match v {
        Some(s) if s.len() > max => Err(Error::field(field, "too_long")),
        _ => Ok(()),
    }
}

/// The page's address, checked: absolute `http(s)` with a host, no credentials.
fn page_url(raw: &str) -> Result<(String, String), Error> {
    let raw = raw.trim();
    let bad = || Error::field("url", "invalid");
    if raw.is_empty() || raw.len() > MAX_URL {
        return Err(bad());
    }
    let u = url::Url::parse(raw).map_err(|_| bad())?;
    if !matches!(u.scheme(), "http" | "https") || !u.username().is_empty() || u.password().is_some() {
        return Err(bad());
    }
    let host = u.host_str().ok_or_else(bad)?.to_owned();
    Ok((u.to_string(), host))
}

fn screenshot(raw: &str) -> Result<(Vec<u8>, &'static str), Error> {
    let bad = || Error::field("screenshot", "invalid");
    let data = raw.split_once("base64,").map_or(raw, |(_, d)| d).trim();
    if data.len() > MAX_SCREENSHOT * 4 / 3 + 4 {
        return Err(Error::field("screenshot", "too_large"));
    }
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(data)
        .map_err(|_| bad())?;
    let ext = if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        "png"
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        "jpg"
    } else {
        return Err(bad());
    };
    Ok((bytes, ext))
}

/// A file name from the page title (or host) and the time, safe for any file system.
fn base_name(title: Option<&str>, host: &str, at: OffsetDateTime) -> String {
    let title = title.map(str::trim).filter(|t| !t.is_empty()).unwrap_or(host);
    let clean: String = title
        .chars()
        .map(|c| {
            if c.is_control() || "/\\:*?\"<>|".contains(c) {
                ' '
            } else {
                c
            }
        })
        .collect();
    let clean = clean.split_whitespace().collect::<Vec<_>>().join(" ");
    let short: String = clean.chars().take(80).collect();
    format!(
        "{} ({:04}-{:02}-{:02} {:02}.{:02})",
        short.trim(),
        at.year(),
        u8::from(at.month()),
        at.day(),
        at.hour(),
        at.minute()
    )
}

fn quote(text: &str) -> String {
    text.lines()
        .map(|l| format!("> {l}"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// The Markdown note: where it comes from, then what the person chose to send.
fn note(req: &ClipRequest, url: &str, at: OffsetDateTime, screenshot: Option<&str>) -> String {
    let title = req.title.as_deref().map(str::trim).filter(|t| !t.is_empty());
    let mut out = format!("# {}\n\n", title.unwrap_or(url));
    out.push_str(&format!("- Source: <{url}>\n"));
    out.push_str(&format!(
        "- Shared: {}\n",
        at.format(&Rfc3339).unwrap_or_default()
    ));
    if let Some(name) = screenshot {
        out.push_str(&format!("- Screenshot: {name}\n"));
    }
    if let Some(s) = req.selection.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        out.push_str("\n## Selection\n\n");
        out.push_str(&quote(s));
        out.push('\n');
    }
    if let Some(t) = req.text.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
        out.push_str("\n## Page text\n\n");
        out.push_str(t);
        out.push('\n');
    }
    out
}

async fn find_folder(tx: &mut Tx, ws: Uuid) -> Result<Option<Uuid>, Error> {
    sqlx::query_scalar(
        "SELECT id FROM folders WHERE workspace_id = $1 AND parent_id IS NULL AND name = $2
            AND deleted_at IS NULL LIMIT 1",
    )
    .bind(ws)
    .bind(FOLDER)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)
}

/// The "From the browser" folder of the workspace, created on first use.
async fn folder(tx: &mut Tx, ws: Option<Uuid>) -> Result<Uuid, Error> {
    let ws = files::writable_workspace(tx, ws).await?;
    if let Some(id) = find_folder(tx, ws).await? {
        return Ok(id);
    }
    match files::create_folder(tx, Some(ws), None, FOLDER).await {
        Ok(f) => Ok(f.id),
        // Created meanwhile by another clip.
        Err(e) => find_folder(tx, ws).await?.ok_or(e),
    }
}

#[utoipa::path(post, operation_id = "shareClip", path = "/api/v1/clips", tag = "files", request_body = ClipRequest,
    responses((status = 201, body = ClipCreated), (status = 413, body = Problem), (status = 422, body = Problem)))]
pub async fn create(
    State(state): State<AppState>,
    Authed(ctx): Authed,
    Json(req): Json<ClipRequest>,
) -> ApiResult<(StatusCode, Json<ClipCreated>)> {
    // Before anything is kept: a role that does not allow requests refuses the whole clip.
    if req.ask {
        ctx.capabilities.require(Capability::Ask)?;
    }
    let (url, host) = page_url(&req.url)?;
    too_long("title", &req.title, MAX_TITLE)?;
    too_long("selection", &req.selection, MAX_SELECTION)?;
    too_long("text", &req.text, MAX_TEXT)?;
    too_long("note", &req.note, MAX_NOTE)?;
    let shot = req
        .screenshot
        .as_deref()
        .filter(|s| !s.is_empty())
        .map(screenshot)
        .transpose()?;
    // A link alone is worth keeping: the note then holds the address and the title.
    let at = OffsetDateTime::now_utc();
    let base = base_name(req.title.as_deref(), &host, at);
    let shot_name = shot.as_ref().map(|(_, ext)| format!("{base}.{ext}"));

    let mut tx = state.db.scoped(ctx.scope()).await?;
    let folder_id = folder(&mut tx, req.workspace_id).await?;
    bragnan_db::audit(
        &mut tx,
        AuditEntry {
            tenant_id: Some(ctx.tenant_id),
            actor_type: "user",
            actor_id: Some(ctx.user_id),
            target_type: Some("clip"),
            target_id: Some(host.clone()),
            ..AuditEntry::new("clip.receive", "success")
        },
    )
    .await?;
    tx.commit().await.map_err(db_err)?;

    let provenance = json!({ "source": "browser_extension", "url": url });
    let mut stored = Vec::new();
    let body = note(&req, &url, at, shot_name.as_deref());
    let mut parts: Vec<(String, Vec<u8>)> = vec![(format!("{base}.md"), body.into_bytes())];
    if let (Some((bytes, _)), Some(name)) = (shot, shot_name) {
        parts.push((name, bytes));
    }
    for (name, bytes) in parts {
        let staged = bragnan_storage::stage::stage_bytes(&state.files.staging_dir(), &bytes)
            .await
            .map_err(files::backends::store_err)?;
        let up = Upload {
            name,
            folder_id: Some(folder_id),
            provenance: Some(provenance.clone()),
            ..Default::default()
        };
        let r = files::store_upload(&state.db, &state.files, ctx.scope(), &up, &staged, limits(&state)).await;
        staged.discard().await;
        stored.push(r?);
    }

    let run = if req.ask {
        let (run, message) = runs::start(
            &state.db,
            ctx.scope(),
            StartRun {
                text: req.note.unwrap_or_default(),
                conversation_id: None,
                new_topic: true,
                context_id: None,
                automation: None,
                attachments: stored.iter().map(|f| f.id).collect(),
                shows_guides: false,
                model: None,
                workspace_id: None,
                ..StartRun::default()
            },
        )
        .await?;
        Some(CreatedRun {
            run: run.into(),
            message: message.into(),
        })
    } else {
        None
    };
    Ok((StatusCode::CREATED, Json(ClipCreated { files: stored, run })))
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::macros::datetime;

    #[test]
    fn addresses_must_be_plain_web_pages() {
        assert_eq!(
            page_url(" https://example.org/a?b=1 ").expect("valid").1,
            "example.org"
        );
        for bad in [
            "",
            "javascript:alert(1)",
            "file:///etc/passwd",
            "chrome://settings",
            "https://user:pw@example.org/",
            "not a url",
        ] {
            assert!(page_url(bad).is_err(), "{bad}");
        }
        assert!(page_url(&format!("https://example.org/{}", "a".repeat(MAX_URL))).is_err());
    }

    #[test]
    fn screenshots_must_be_images() {
        let png = base64::engine::general_purpose::STANDARD.encode(b"\x89PNG\r\n\x1a\nrest");
        assert_eq!(screenshot(&png).expect("png").1, "png");
        assert_eq!(
            screenshot(&format!("data:image/png;base64,{png}"))
                .expect("data url")
                .1,
            "png"
        );
        let html = base64::engine::general_purpose::STANDARD.encode(b"<html>");
        assert!(screenshot(&html).is_err());
        assert!(screenshot("%%%").is_err());
    }

    #[test]
    fn names_are_safe_and_dated() {
        let at = datetime!(2026-12-10 09:05 UTC);
        assert_eq!(
            base_name(Some("A/B: \"c\"\n"), "x.org", at),
            "A B c (2026-12-10 09.05)"
        );
        assert_eq!(base_name(Some("  "), "x.org", at), "x.org (2026-12-10 09.05)");
        assert_eq!(
            base_name(None, "x.org", at).len(),
            "x.org (2026-12-10 09.05)".len()
        );
    }

    #[test]
    fn the_note_quotes_the_selection() {
        let req = ClipRequest {
            url: "https://x.org".into(),
            title: Some("T".into()),
            selection: Some("one\ntwo".into()),
            text: None,
            screenshot: None,
            note: None,
            workspace_id: None,
            ask: false,
        };
        let n = note(
            &req,
            "https://x.org/",
            datetime!(2026-12-10 09:05 UTC),
            Some("T.png"),
        );
        assert!(n.starts_with("# T\n"));
        assert!(n.contains("- Source: <https://x.org/>"));
        assert!(n.contains("- Screenshot: T.png"));
        assert!(n.contains("> one\n> two"));
        assert!(!n.contains("Page text"));
    }
}
