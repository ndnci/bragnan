//! Tools of the pages people arrange (ADR-0260): the agent looks at them, makes one, and adds, changes or takes away what they
//! hold, through the same functions as the API and in the user's scope. A page is deleted by the user, on their screen.

use std::sync::{Arc, LazyLock};
use std::time::Duration;

use bragnan_core::error::{Error, ErrorKind};
use bragnan_core::{accents, app_links};
use bragnan_db::{Tx, db_err};
use bragnan_files::Query;
use bragnan_pages::{self as pages, Page, PageRequest, Tile, TileRequest};
use bragnan_providers::BoxFuture;
use serde_json::{Map, Value, json};
use uuid::Uuid;

use super::{Effect, Risk, Subject, Tool, ToolCtx, ToolDef, ToolError, ToolOutput};

pub const LIST: &str = "list_pages";
pub const CHANGE: &str = "change_page";

/// Characters of a note or an answer given back.
const TOLD: usize = 400;

pub fn all() -> Vec<Arc<dyn Tool>> {
    vec![Arc::new(ListPages), Arc::new(ChangePage)]
}

fn said<'a>(args: &'a Value, key: &str) -> Option<&'a str> {
    args.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

fn link(page: &Page) -> String {
    format!(
        "[{}]({})",
        page.name.replace(['[', ']'], " "),
        app_links::page(page.id)
    )
}

/// What the server refused, in words the model can act on.
fn explained(e: Error) -> ToolError {
    if !matches!(
        e.kind,
        ErrorKind::Validation | ErrorKind::Conflict | ErrorKind::NotFound
    ) {
        return e.into();
    }
    let lines: Vec<String> = e
        .fields
        .iter()
        .map(|f| {
            let why = match f.code.as_str() {
                "required" => "missing",
                "too_long" => "too long",
                "too_many" => "there are already as many as there can be",
                "exists" => "one is enough: this page has it already",
                _ => "not valid, or not there",
            };
            format!("{}: {why}", f.field)
        })
        .collect();
    ToolError::Invalid(if lines.is_empty() {
        e.message
    } else {
        lines.join("\n")
    })
}

async fn page(tx: &mut Tx, wanted: &str) -> Result<Page, ToolError> {
    let all = pages::list(tx).await?;
    let id = Uuid::parse_str(wanted).ok();
    let low = wanted.to_lowercase();
    let mut found = all
        .iter()
        .filter(|p| id == Some(p.id) || p.name.to_lowercase() == low);
    match (found.next(), found.next()) {
        (Some(p), None) => Ok(pages::get(tx, p.id).await?),
        (Some(_), Some(_)) => Err(ToolError::Invalid(format!(
            "several pages are called “{wanted}”: give the id of one, from list_pages"
        ))),
        _ => {
            let names: Vec<&str> = all.iter().map(|p| p.name.as_str()).take(50).collect();
            Err(ToolError::Invalid(if names.is_empty() {
                format!("there is no page “{wanted}”: the user has none yet. change_page makes one")
            } else {
                format!("there is no page “{wanted}”; there are: {}", names.join(", "))
            }))
        }
    }
}

/// A folder of the user, by its name or its id.
async fn folder(tx: &mut Tx, wanted: &str) -> Result<Uuid, ToolError> {
    if let Ok(id) = Uuid::parse_str(wanted) {
        return Ok(id);
    }
    let asked = Query {
        q: Some(wanted.to_owned()),
        ..Default::default()
    };
    let near = bragnan_files::list(tx, &asked).await?.folders;
    let low = wanted.to_lowercase();
    let mut found = near.iter().filter(|f| f.name.to_lowercase() == low);
    match (found.next(), found.next()) {
        (Some(f), None) => Ok(f.id),
        (Some(_), Some(_)) => {
            let ids: Vec<String> = near
                .iter()
                .filter(|f| f.name.to_lowercase() == low)
                .map(|f| format!("{} (made on {})", f.id, f.created_at.date()))
                .collect();
            Err(ToolError::Invalid(format!(
                "several folders are called “{wanted}”: give the id of one: {}",
                ids.join(", ")
            )))
        }
        _ => Err(ToolError::Invalid(format!("there is no folder “{wanted}”"))),
    }
}

fn line(tile: &Tile) -> String {
    let title = tile
        .title
        .as_deref()
        .map(|t| format!(" “{t}”"))
        .unwrap_or_default();
    let mut shows = tile.config.as_object().cloned().unwrap_or_default();
    if let Some(Value::String(text)) = shows.get_mut("text")
        && text.chars().count() > TOLD
    {
        *text = text.chars().take(TOLD).chain(['…']).collect();
    }
    let shows = if shows.is_empty() {
        String::new()
    } else {
        format!(": {}", Value::Object(shows))
    };
    format!("- {} · {}{title}{shows}", tile.id, tile.kind)
}

fn shown(page: &Page) -> String {
    let tiles: Vec<String> = page.tiles.iter().map(line).collect();
    if tiles.is_empty() {
        format!("{} · empty", link(page))
    } else {
        format!("{}\n{}", link(page), tiles.join("\n"))
    }
}

// ── list_pages ──────────────────────────────────────────────────────────────

struct ListPages;

static LIST_DEF: LazyLock<ToolDef> = LazyLock::new(|| ToolDef {
    name: LIST,
    title: "Look at the pages",
    description: "Lists the user's pages (screens of their own in Bragnan, where they put answers, tables, apps, notes and \
                  what their day holds), or shows what one holds, with the id of each widget. Call it before changing a page.",
    parameters: json!({
        "type": "object",
        "properties": {
            "page": { "type": "string", "maxLength": 80, "description": "A page's name or id, to see its widgets" }
        },
        "additionalProperties": false
    }),
    effect: Effect::Read,
    risk: Risk::Low,
    timeout: Duration::from_secs(15),
    internal: false,
    core: false,
});

impl Tool for ListPages {
    fn def(&self) -> &ToolDef {
        &LIST_DEF
    }

    fn call(&self, ctx: ToolCtx, args: Value) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let mut tx = ctx.db.scoped(ctx.scope).await?;
            if let Some(wanted) = said(&args, "page") {
                let page = page(&mut tx, wanted).await?;
                tx.commit().await.map_err(db_err)?;
                return Ok(ToolOutput {
                    content: shown(&page),
                    summary: said!("Looked at the page “{page}”.", page = page.name),
                    subject: Subject::new("page", page.id),
                });
            }
            let all = pages::list(&mut tx).await?;
            tx.commit().await.map_err(db_err)?;
            Ok(ToolOutput {
                content: if all.is_empty() {
                    "The user has no page yet. change_page makes one.".to_owned()
                } else {
                    all.iter()
                        .map(|p| format!("- {} · {} widgets", link(p), p.tiles.len()))
                        .collect::<Vec<_>>()
                        .join("\n")
                },
                summary: said!("Looked at {n} page(s).", n = all.len()),
                subject: None,
            })
        })
    }
}

// ── change_page ─────────────────────────────────────────────────────────────

struct ChangePage;

/// What each kind shows, for the model: a new kind says it here, a test looks.
const KINDS: &[(&str, &str)] = &[
    ("note", "text of the user, in Markdown"),
    (
        "answer",
        "words of yours to keep in sight, in Markdown; a block that draws a view in an answer draws it here too",
    ),
    ("table", "a table (`table`), or one of its views (`view`)"),
    ("app", "an installed app that has a screen (`app`)"),
    ("agenda", "the events of today and the days after"),
    ("tasks", "the tasks to do"),
    ("inbox", "what waits for the user"),
    ("automations", "the automations and when they run"),
    ("clock", "the time, here or in `zone`"),
    ("ask", "a field to ask you something"),
    ("requests", "the last requests"),
    ("files", "the last files added or changed"),
    (
        "folder",
        "the explorer of the files, open on a `folder`, or on all of them; with `last`, on the folder the user left last",
    ),
    (
        "file",
        "a shortcut to one file (`file_id`) or one `folder` of the user",
    ),
    ("mail", "the emails not read yet"),
    ("reminders", "the reminders to come"),
    ("birthdays", "the birthdays to come"),
    ("goals", "the goals under way"),
    ("month", "a calendar of the month"),
    ("weather", "the weather of a place (`place`, `lat` and `lon`)"),
    ("links", "shortcuts to sites (`links`)"),
    (
        "countdown",
        "the days left until a day (`day`); give it a `title`",
    ),
    ("timer", "a timer of some minutes (`minutes`)"),
    ("image", "a picture of the user's files (`file_id`)"),
    ("spending", "what the models cost this month"),
    ("health", "the health data of the last days"),
    ("bank", "the balance of the accounts"),
];

/// What a tile shows, as the model says it.
fn shows() -> Map<String, Value> {
    let Value::Object(shows) = json!({
        "title": { "type": "string", "maxLength": 120 },
        "colour": { "type": "string", "enum": accents::ACCENTS },
        "text": { "type": "string", "maxLength": 10000, "description": "For note and answer" },
        "table": { "type": "string", "maxLength": 120, "description": "For table: its name or id" },
        "view": { "type": "string", "maxLength": 120, "description": "For table: the name of one of its views" },
        "app": { "type": "string", "maxLength": 200, "description": "For app: its id" },
        "zone": { "type": "string", "maxLength": 60, "description": "For clock: Europe/Paris" },
        "place": { "type": "string", "maxLength": 120, "description": "For weather: the name of the place" },
        "lat": { "type": "number", "minimum": -90, "maximum": 90, "description": "For weather" },
        "lon": { "type": "number", "minimum": -180, "maximum": 180, "description": "For weather" },
        "unit": { "type": "string", "enum": ["celsius", "fahrenheit"], "description": "For weather" },
        "links": {
            "type": "array", "maxItems": 24, "description": "For links: all of them, in their order",
            "items": {
                "type": "object",
                "properties": { "name": { "type": "string", "maxLength": 80 }, "url": { "type": "string", "maxLength": 2000 } },
                "required": ["url"], "additionalProperties": false
            }
        },
        "day": { "type": "string", "description": "For countdown: 2027-07-14" },
        "minutes": { "type": "integer", "minimum": 1, "maximum": 1440, "description": "For timer" },
        "file_id": { "type": "string", "description": "For image and file: the id of the file" },
        "folder": { "type": "string", "maxLength": 255, "description": "For folder and file: the name of the folder, or its id" },
        "last": { "type": "boolean", "description": "For folder" }
    }) else {
        return Map::new();
    };
    shows
}

static CHANGE_DEF: LazyLock<ToolDef> = LazyLock::new(|| {
    let kinds: Vec<&str> = KINDS.iter().map(|k| k.0).collect();
    let about = KINDS
        .iter()
        .map(|(id, about)| format!("{id}: {about}"))
        .collect::<Vec<_>>()
        .join("; ");
    let mut add = shows();
    add.insert(
        "kind".into(),
        json!({ "type": "string", "enum": kinds, "description": about }),
    );
    let mut change = shows();
    change.insert(
        "id".into(),
        json!({ "type": "string", "description": "Of the widget, from list_pages" }),
    );
    let starts: Vec<&str> = pages::starts().iter().map(|s| s.id.as_str()).collect();
    ToolDef {
        name: CHANGE,
        title: "Make or change a page",
        description: "Makes a page for the user, a screen of their own that keeps things in sight, or changes one: its name, \
                      its colour, the widgets it holds. Use it when they ask for a page, or to keep something on one. A new widget \
                      goes where there is room; the user moves them on the page. The user deletes a page on their screen.",
        parameters: json!({
            "type": "object",
            "properties": {
                "page": { "type": "string", "maxLength": 80, "description": "The page to change, by its name or id; leave it out to make a new one" },
                "name": { "type": "string", "minLength": 1, "maxLength": 80, "description": "Of the new page, or its new name" },
                "colour": { "type": "string", "enum": accents::ACCENTS },
                "start": { "type": "string", "enum": starts, "description": "What a new page begins with: nothing, what the day holds, or the work under way" },
                "add": { "type": "array", "maxItems": 12, "items": { "type": "object", "properties": add, "required": ["kind"], "additionalProperties": false } },
                "change": { "type": "array", "maxItems": 12, "items": { "type": "object", "properties": change, "required": ["id"], "additionalProperties": false } },
                "remove": { "type": "array", "maxItems": 40, "items": { "type": "string" }, "description": "Ids of widgets to take away: only when the user asks" }
            },
            "additionalProperties": false
        }),
        effect: Effect::Write,
        risk: Risk::Low,
        timeout: Duration::from_secs(30),
        internal: false,
        core: false,
    }
});

/// What the model said of a tile, for the server. `was`: the one it changes, whose other words stay.
async fn wanted(tx: &mut Tx, c: &Value, was: Option<&Tile>) -> Result<TileRequest, ToolError> {
    let mut config = was
        .and_then(|t| t.config.as_object().cloned())
        .unwrap_or_default();
    let before = config.clone();
    for key in [
        "text", "app", "zone", "place", "lat", "lon", "unit", "links", "day", "minutes", "file_id", "last",
    ] {
        if let Some(v) = c.get(key).filter(|v| !v.is_null()) {
            config.insert(key.into(), v.clone());
        }
    }
    // Other words are no longer those of the request they came from.
    if config.get("text") != before.get("text") {
        config.remove("run_id");
    }
    if let Some(name) = said(c, "folder") {
        config.insert("folder_id".into(), json!(folder(tx, name).await?));
        // A shortcut is to one or the other.
        config.remove("file_id");
    } else if said(c, "file_id").is_some() {
        config.remove("folder_id");
    }
    if said(c, "table").is_some() {
        config.insert("table_id".into(), json!(super::tables::table(tx, c).await?.id));
        config.remove("view_id");
    }
    if let Some(view) = said(c, "view") {
        let table = config
            .get("table_id")
            .and_then(Value::as_str)
            .and_then(|id| Uuid::parse_str(id).ok())
            .ok_or_else(|| ToolError::Invalid("view: name its table too".into()))?;
        let views = bragnan_tables::detail(tx, table).await?.views;
        let low = view.to_lowercase();
        let found = views
            .iter()
            .find(|v| v.name.to_lowercase() == low)
            .ok_or_else(|| {
                let names: Vec<&str> = views.iter().map(|v| v.name.as_str()).collect();
                ToolError::Invalid(format!(
                    "this table has no view “{view}”; it has: {}",
                    names.join(", ")
                ))
            })?;
        config.insert("view_id".into(), json!(found.id));
    }
    Ok(TileRequest {
        kind: said(c, "kind").map(str::to_owned),
        title: said(c, "title").map(str::to_owned),
        colour: said(c, "colour").map(str::to_owned),
        config: (was.is_none() || config != before).then_some(Value::Object(config)),
    })
}

fn list<'a>(args: &'a Value, key: &str) -> &'a [Value] {
    args.get(key)
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default()
}

impl Tool for ChangePage {
    fn def(&self) -> &ToolDef {
        &CHANGE_DEF
    }

    fn call(&self, ctx: ToolCtx, args: Value) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let mut tx = ctx.db.scoped(ctx.scope).await?;
            let looks = PageRequest {
                name: said(&args, "name").map(str::to_owned),
                colour: said(&args, "colour").map(str::to_owned),
                ..PageRequest::default()
            };
            let (mut now, made) = match said(&args, "page") {
                Some(name) => {
                    let page = page(&mut tx, name).await?;
                    let page = pages::update(&mut tx, page.id, &looks).await.map_err(explained)?;
                    (page, false)
                }
                None => {
                    let start = said(&args, "start").map(str::to_owned);
                    let page = pages::create(&mut tx, &PageRequest { start, ..looks })
                        .await
                        .map_err(explained)?;
                    (page, true)
                }
            };
            for gone in list(&args, "remove") {
                let id = tile(&now, gone.as_str())?.id;
                now = pages::remove(&mut tx, now.id, id).await.map_err(explained)?;
            }
            for c in list(&args, "change") {
                let was = tile(&now, said(c, "id"))?.clone();
                let req = wanted(&mut tx, c, Some(&was)).await?;
                now = pages::change(&mut tx, now.id, was.id, &req)
                    .await
                    .map_err(explained)?;
            }
            for c in list(&args, "add") {
                let req = wanted(&mut tx, c, None).await?;
                now = pages::add(&mut tx, now.id, &req).await.map_err(explained)?.0;
            }
            tx.commit().await.map_err(db_err)?;
            Ok(ToolOutput {
                content: format!(
                    "{}. Give the user its link.\n{}",
                    if made { "Made" } else { "Changed" },
                    shown(&now)
                ),
                summary: if made {
                    said!("Made the page “{page}”.", page = now.name)
                } else {
                    said!("Changed the page “{page}”.", page = now.name)
                },
                subject: Subject::new("page", now.id),
            })
        })
    }
}

fn tile<'a>(page: &'a Page, id: Option<&str>) -> Result<&'a Tile, ToolError> {
    let wanted = id.and_then(|id| Uuid::parse_str(id.trim()).ok());
    page.tiles.iter().find(|t| Some(t.id) == wanted).ok_or_else(|| {
        ToolError::Invalid("there is no such widget on this page: list_pages gives their ids".into())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_model_knows_every_kind_of_tile() {
        let told: Vec<&str> = KINDS.iter().map(|k| k.0).collect();
        for kind in pages::kinds() {
            assert!(told.contains(&kind.id.as_str()), "{}", kind.id);
        }
        assert_eq!(told.len(), pages::kinds().len());
    }
}
