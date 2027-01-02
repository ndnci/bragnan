//! What a page can hold: `contracts/page-tiles.json`, which the web app and the phone app read too.

use std::sync::LazyLock;

use bragnan_core::error::Error;
use bragnan_db::{Tx, db_err, sqlx};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use uuid::Uuid;

use crate::{chart, habits, items, timeline, turns};

/// Columns of a page on a wide screen.
pub const COLUMNS: i32 = 12;
/// The words of an answer that is kept, and of a note.
const MAX_ANSWER: usize = 60_000;
const MAX_NOTE: usize = 10_000;
/// The code of a widget, in bytes (`packages/client/src/pages.ts`).
const MAX_CODE: usize = 60_000;
/// Shortcuts of one tile, and the minutes of a timer (`packages/client/src/pages.ts`).
const MAX_LINKS: usize = 24;
/// The address of a site, in bytes.
const MAX_ADDRESS: usize = 2000;
/// Sites whose news one widget gathers (`packages/client/src/news.ts`).
const MAX_FEEDS: usize = 12;
/// The longest address of one.
const MAX_FEED: usize = 500;
/// Devices of a home on one widget (`packages/client/src/home.ts`), and the longest name of one.
const MAX_DEVICES: usize = 30;
const MAX_DEVICE: usize = 255;
const MAX_MINUTES: i64 = 1440;
/// Data that one widget names, and conditions of a table that follow some (ADR-0285).
const MAX_NAMES: usize = 40;
const MAX_WHERE: usize = 10;
/// Currencies an amount is told in, and the largest amount.
const MAX_INTO: usize = 12;
const MAX_AMOUNT: f64 = 1e12;
/// Buttons of one widget, and what one asks Bragnan.
const MAX_BUTTONS: usize = 12;
const MAX_ASKED: usize = 2000;
/// Columns of a form, and the words of its button.
const MAX_COLUMNS: usize = 60;
const MAX_BUTTON: usize = 60;
/// What a QR code holds, in bytes: with more, the squares are too small for a phone to read (`MOST_QR`).
const MAX_QR: usize = 1000;
/// How a way is gone, as in the maps of an answer.
const WAYS: [&str; 4] = ["walk", "bike", "car", "transit"];
/// Those the caller can see.
const FILE: &str = "SELECT EXISTS (SELECT 1 FROM files WHERE id = $1 AND deleted_at IS NULL)";
/// An object in 3D, as `bragnan_files` knows them (`.glb`, `.stl`), or a scene that Bragnan made.
const SCENE: &str = "SELECT EXISTS (SELECT 1 FROM files WHERE id = $1 AND deleted_at IS NULL
                                    AND (mime LIKE 'model/%' OR lower(name) LIKE '%.scene.json'))";
const TABLE: &str = "SELECT EXISTS (SELECT 1 FROM data_tables WHERE id = $1)";
/// A shared space of the caller, and one of its conversations.
const SPACE: &str = "SELECT EXISTS (SELECT 1 FROM workspaces WHERE id = $1 AND kind <> 'personal')";
/// An API that the caller connected.
const CONNECTION: &str = "SELECT EXISTS (SELECT 1 FROM api_connections WHERE id = $1)";
/// A home the caller may open.
const HOME: &str = "SELECT app_home_access($1) IS NOT NULL";
/// An automation of the caller that answers something.
const WRITTEN: &str = "SELECT EXISTS (SELECT 1 FROM automations WHERE id = $1 AND user_id = app_user() AND action = 'agent_run')";
const FOLDER: &str = "SELECT EXISTS (SELECT 1 FROM folders WHERE id = $1 AND deleted_at IS NULL)";

#[derive(Debug, Deserialize)]
pub struct Kind {
    pub id: String,
    pub w: i32,
    pub h: i32,
    /// The least columns and rows.
    pub least: [i32; 2],
    pub once: bool,
    /// Visitors of a page on the web may see it: it says something by itself, and nothing of what the person has.
    #[serde(default)]
    pub public: bool,
}

#[derive(Debug, Deserialize)]
pub struct StartTile {
    pub kind: String,
    pub at: [i32; 4],
    pub(crate) title: Option<String>,
    pub(crate) colour: Option<String>,
    pub(crate) needs: Option<String>,
    pub(crate) config: Option<Value>,
}

#[derive(Debug, Deserialize)]
pub struct Start {
    pub id: String,
    /// The symbol of the page, when none is chosen.
    pub icon: Option<String>,
    /// A part of the instance, or `connect`: what the person must be allowed to do.
    pub needs: Option<String>,
    /// What its widgets share (`begin`).
    #[serde(default)]
    pub(crate) values: Vec<Value>,
    pub(crate) table: Option<Value>,
    pub(crate) api: Option<Value>,
    pub tiles: Vec<StartTile>,
}

/// What of a table is on a page: the rest is on its own screen.
#[derive(Debug, Clone, Copy, Deserialize)]
pub struct Part {
    pub columns: usize,
    pub rows: i64,
}

/// Rows of a table on a timeline: those to come, and the last ones that are behind.
#[derive(Debug, Clone, Copy, Deserialize)]
pub(crate) struct Around {
    pub ahead: i64,
    pub behind: i64,
}

#[derive(Debug, Deserialize)]
struct Contract {
    table: Part,
    rates: Vec<String>,
    timeline: Around,
    tiles: Vec<Kind>,
    starts: Vec<Start>,
}

static CONTRACT: LazyLock<Contract> = LazyLock::new(|| {
    #[allow(clippy::expect_used)] // Part of the program: a test reads it.
    serde_json::from_str(include_str!("../../../contracts/page-tiles.json"))
        .expect("contracts/page-tiles.json")
});

pub fn kinds() -> &'static [Kind] {
    &CONTRACT.tiles
}
pub fn kind(id: &str) -> Option<&'static Kind> {
    kinds().iter().find(|k| k.id == id)
}
pub fn table_part() -> Part {
    CONTRACT.table
}
/// The currencies whose rates are known, the euro first.
pub fn rates() -> &'static [String] {
    &CONTRACT.rates
}
pub(crate) fn timeline_part() -> Around {
    CONTRACT.timeline
}
pub fn starts() -> &'static [Start] {
    &CONTRACT.starts
}
pub fn start(id: &str) -> Option<&'static Start> {
    starts().iter().find(|s| s.id == id)
}

/// The days that tasks and the calendar can keep to.
const WHENS: &[&str] = &["today", "tomorrow", "week"];

/// What a tile shows, with only what its kind knows. What it names is there and can be seen by the caller.
pub(crate) async fn checked(tx: &mut Tx, kind: &str, config: &Value) -> Result<Value, Error> {
    let given = config
        .as_object()
        .ok_or_else(|| Error::field("config", "invalid"))?;
    let text = |name: &str| {
        given
            .get(name)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|t| !t.is_empty())
    };
    let id = |name: &str| match text(name) {
        None => Ok(None),
        Some(t) => Uuid::parse_str(t)
            .map(Some)
            .map_err(|_| Error::field(name, "invalid")),
    };
    let long = |most: usize| match text("text") {
        Some(t) if t.len() > most => Err(Error::field("text", "too_long")),
        said => Ok(said.unwrap_or_default().to_owned()),
    };
    let mut kept = Map::new();
    match kind {
        "answer" => {
            let words = long(MAX_ANSWER)?;
            if words.is_empty() {
                return Err(Error::field("text", "required"));
            }
            kept.insert("text".into(), json!(words));
            if let Some(run) = id("run_id")? {
                there(
                    tx,
                    "SELECT EXISTS (SELECT 1 FROM runs WHERE id = $1 AND user_id = app_user())",
                    run,
                    "run_id",
                )
                .await?;
                kept.insert("run_id".into(), json!(run));
            }
            // Its controls and its formulas follow the data of the same name.
            let follows = names(given, "follows")?;
            if !follows.is_empty() {
                kept.insert("follows".into(), json!(follows));
            }
        }
        "values" => {
            let shown = names(given, "values")?;
            if shown.is_empty() {
                return Err(Error::field("values", "required"));
            }
            let gauges = gauges(given, &shown)?;
            if !gauges.is_empty() {
                kept.insert("gauges".into(), json!(gauges));
            }
            kept.insert("values".into(), json!(shown));
        }
        // Columns of a table to fill in: a press adds the row.
        "form" => {
            let table = id("table_id")?.ok_or_else(|| Error::field("table_id", "required"))?;
            there(tx, TABLE, table, "table_id").await?;
            kept.insert("table_id".into(), json!(table));
            let asked = columns(given, &bragnan_tables::fields(tx, table).await?)?;
            if !asked.is_empty() {
                kept.insert("fields".into(), json!(asked));
            }
            if let Some(words) = text("button") {
                if words.chars().count() > MAX_BUTTON {
                    return Err(Error::field("button", "too_long"));
                }
                kept.insert("button".into(), json!(words));
            }
        }
        "qr" => {
            let words = long(MAX_QR)?;
            if words.is_empty() {
                return Err(Error::field("text", "required"));
            }
            kept.insert("text".into(), json!(words));
        }
        "note" => {
            kept.insert("text".into(), json!(long(MAX_NOTE)?));
        }
        "table" => {
            let table = id("table_id")?.ok_or_else(|| Error::field("table_id", "required"))?;
            rows_of(tx, table, id("view_id")?, given, &mut kept).await?;
        }
        // The rows of a table, counted.
        "chart" => {
            let table = id("table_id")?.ok_or_else(|| Error::field("table_id", "required"))?;
            let fields = rows_of(tx, table, id("view_id")?, given, &mut kept).await?;
            kept.extend(chart::checked(given, &fields)?);
        }
        // Steps of its own, the days of the data others follow too, the rows of a table that has a day, and the calendar of
        // whoever looks at the page (ADR-0288).
        "timeline" => {
            let own = timeline::steps(given)?;
            let shared = names(given, "values")?;
            let table = id("table_id")?;
            let calendar = given.get("calendar") == Some(&Value::Bool(true));
            if own.is_empty() && shared.is_empty() && table.is_none() && !calendar {
                return Err(Error::field("steps", "required"));
            }
            if !own.is_empty() {
                kept.insert("steps".into(), json!(own));
            }
            if !shared.is_empty() {
                kept.insert("values".into(), json!(shared));
            }
            if let Some(table) = table {
                let fields = rows_of(tx, table, id("view_id")?, given, &mut kept).await?;
                kept.extend(timeline::columns(given, &fields)?);
            }
            if calendar {
                kept.insert("calendar".into(), json!(true));
            }
            if given.get("coming") == Some(&Value::Bool(true)) {
                kept.insert("coming".into(), json!(true));
            }
        }
        "app" => {
            let app = text("app").ok_or_else(|| Error::field("app", "required"))?;
            let named = app.len() <= 200
                && app.contains('.')
                && app
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '.' || c == '-');
            if !named {
                return Err(Error::field("app", "invalid"));
            }
            kept.insert("app".into(), json!(app));
        }
        "clock" => {
            if let Some(zone) = text("zone") {
                let known: bool =
                    sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM pg_timezone_names WHERE name = $1)")
                        .bind(zone)
                        .fetch_one(&mut **tx)
                        .await
                        .map_err(db_err)?;
                if !known {
                    return Err(Error::field("zone", "invalid"));
                }
                kept.insert("zone".into(), json!(zone));
            }
        }
        // The place or the day of a value that others follow too (ADR-0285).
        "weather" if given.contains_key("place_value") => {
            kept.insert("place_value".into(), json!(name(given, "place_value")?));
            if text("unit") == Some("fahrenheit") {
                kept.insert("unit".into(), json!("fahrenheit"));
            }
        }
        "countdown" if given.contains_key("day_value") => {
            kept.insert("day_value".into(), json!(name(given, "day_value")?));
        }
        "weather" => {
            let place = text("place").ok_or_else(|| Error::field("place", "required"))?;
            if place.chars().count() > 120 {
                return Err(Error::field("place", "too_long"));
            }
            let at = |name: &str, most: f64| {
                given
                    .get(name)
                    .and_then(Value::as_f64)
                    .filter(|n| n.abs() <= most)
                    .ok_or_else(|| Error::field("place", "invalid"))
            };
            let (lat, lon) = (at("lat", 90.0)?, at("lon", 180.0)?);
            kept.insert("place".into(), json!(place));
            kept.insert("lat".into(), json!(lat));
            kept.insert("lon".into(), json!(lon));
            // Celsius when nothing is said.
            if text("unit") == Some("fahrenheit") {
                kept.insert("unit".into(), json!("fahrenheit"));
            }
        }
        "currencies" => {
            let known = |code: &str| rates().iter().any(|c| c == code);
            let from = text("currency").unwrap_or("EUR");
            if !known(from) {
                return Err(Error::field("currency", "invalid"));
            }
            let mut into: Vec<&str> = Vec::new();
            for code in given.get("into").and_then(Value::as_array).into_iter().flatten() {
                let code = code
                    .as_str()
                    .filter(|c| known(c))
                    .ok_or_else(|| Error::field("into", "invalid"))?;
                if code != from && !into.contains(&code) {
                    into.push(code);
                }
            }
            if into.is_empty() {
                return Err(Error::field("into", "required"));
            }
            if into.len() > MAX_INTO {
                return Err(Error::field("into", "too_many"));
            }
            kept.insert("currency".into(), json!(from));
            kept.insert("into".into(), json!(into));
            // An amount of its own, or that of a value that others follow too (ADR-0285).
            if given.contains_key("amount_value") {
                kept.insert("amount_value".into(), json!(name(given, "amount_value")?));
            } else if let Some(amount) = given.get("amount").filter(|a| !a.is_null()) {
                let amount = amount
                    .as_f64()
                    .filter(|n| (0.0..=MAX_AMOUNT).contains(n))
                    .ok_or_else(|| Error::field("amount", "invalid"))?;
                kept.insert("amount".into(), json!(amount));
            }
        }
        "links" => {
            let all = given
                .get("links")
                .and_then(Value::as_array)
                .filter(|l| !l.is_empty())
                .ok_or_else(|| Error::field("links", "required"))?;
            if all.len() > MAX_LINKS {
                return Err(Error::field("links", "too_many"));
            }
            let links = all.iter().map(link).collect::<Result<Vec<_>, _>>()?;
            kept.insert("links".into(), json!(links));
        }
        "countdown" => {
            let day = text("day").ok_or_else(|| Error::field("day", "required"))?;
            let read = time::Date::parse(day, time::macros::format_description!("[year]-[month]-[day]"))
                .map_err(|_| Error::field("day", "invalid"))?;
            kept.insert("day".into(), json!(read.to_string()));
        }
        "timer" => {
            let minutes = given.get("minutes").and_then(Value::as_i64).unwrap_or(25);
            if !(1..=MAX_MINUTES).contains(&minutes) {
                return Err(Error::field("minutes", "invalid"));
            }
            kept.insert("minutes".into(), json!(minutes));
        }
        "image" | "scene" => {
            let file = id("file_id")?.ok_or_else(|| Error::field("file_id", "required"))?;
            there(tx, if kind == "scene" { SCENE } else { FILE }, file, "file_id").await?;
            kept.insert("file_id".into(), json!(file));
        }
        // A video or a sound: one of the files, or the page of a site that plays it.
        "media" => match (id("file_id")?, text("url")) {
            (Some(file), _) => {
                there(
                    tx,
                    "SELECT EXISTS (SELECT 1 FROM files
                                    WHERE id = $1 AND deleted_at IS NULL AND (mime LIKE 'video/%' OR mime LIKE 'audio/%'))",
                    file,
                    "file_id",
                )
                .await?;
                kept.insert("file_id".into(), json!(file));
            }
            (None, Some(said)) => {
                let url = site(said).ok_or_else(|| Error::field("url", "invalid"))?;
                kept.insert("url".into(), json!(url.as_str()));
            }
            (None, None) => return Err(Error::field("url", "required")),
        },
        // The page of another site, and code somebody wrote or pasted (ADR-0295). `outside`: a person let it reach other
        // sites; the assistant never says it.
        "site" => {
            let said = text("url").ok_or_else(|| Error::field("url", "required"))?;
            let url = site(said).ok_or_else(|| Error::field("url", "invalid"))?;
            kept.insert("url".into(), json!(url.as_str()));
            if given.get("outside") == Some(&Value::Bool(true)) {
                kept.insert("outside".into(), json!(true));
            }
        }
        "html" => {
            let code = text("html").ok_or_else(|| Error::field("html", "required"))?;
            if code.len() > MAX_CODE {
                return Err(Error::field("html", "too_long"));
            }
            kept.insert("html".into(), json!(code));
            // A no is kept too: nobody is asked again.
            if let Some(Value::Bool(outside)) = given.get("outside") {
                kept.insert("outside".into(), json!(outside));
            }
        }
        // Places of its own, and those of the data that other widgets follow too (ADR-0288).
        "map" => {
            let own = places(given)?;
            let shared = names(given, "values")?;
            let me = given.get("me") == Some(&Value::Bool(true));
            if own.is_empty() && shared.is_empty() && !me {
                return Err(Error::field("places", "required"));
            }
            if !own.is_empty() {
                kept.insert("places".into(), json!(own));
            }
            if !shared.is_empty() {
                kept.insert("values".into(), json!(shared));
            }
            if me {
                kept.insert("me".into(), json!(true));
            }
            if let Some(way) = text("way") {
                if !WAYS.contains(&way) {
                    return Err(Error::field("way", "invalid"));
                }
                kept.insert("way".into(), json!(way));
            }
        }
        // What sites publish, read by the server. `outside`, as for a site: a person agreed to these addresses.
        "news" => {
            let feeds = feeds(given)?;
            kept.insert("feeds".into(), json!(feeds));
            if given.get("outside") == Some(&Value::Bool(true)) {
                kept.insert("outside".into(), json!(true));
            }
        }
        // Devices of a home: whoever sees the page sees them only if that home is open to them (ADR-0309). Or of the Home Assistant
        // that the caller connected, which nobody else reads (ADR-0306).
        "devices" if given.get("home_id").is_some_and(|v| !v.is_null()) => {
            let home = id("home_id")?.ok_or_else(|| Error::field("home_id", "required"))?;
            there(tx, HOME, home, "home_id").await?;
            kept.insert("home_id".into(), json!(home));
            kept.insert("devices".into(), json!(devices(given, true)?));
        }
        "devices" => {
            let home = id("connection_id")?.ok_or_else(|| Error::field("connection_id", "required"))?;
            there(tx, CONNECTION, home, "connection_id").await?;
            kept.insert("connection_id".into(), json!(home));
            kept.insert("devices".into(), json!(devices(given, false)?));
        }
        // What an automation of the caller last wrote (ADR-0307): nobody else reads it, whoever sees the page.
        "written" => {
            let automation = id("automation_id")?.ok_or_else(|| Error::field("automation_id", "required"))?;
            there(tx, WRITTEN, automation, "automation_id").await?;
            kept.insert("automation_id".into(), json!(automation));
        }
        // The last conversations of a shared space, or one of them: whoever is not in the space sees none (ADR-0305).
        "space" => {
            let space = id("space_id")?.ok_or_else(|| Error::field("space_id", "required"))?;
            there(tx, SPACE, space, "space_id").await?;
            kept.insert("space_id".into(), json!(space));
            if let Some(thread) = id("thread_id")? {
                let of: Option<Uuid> =
                    sqlx::query_scalar("SELECT workspace_id FROM space_threads WHERE id = $1")
                        .bind(thread)
                        .fetch_optional(&mut **tx)
                        .await
                        .map_err(db_err)?;
                if of != Some(space) {
                    return Err(Error::field("thread_id", "invalid"));
                }
                kept.insert("thread_id".into(), json!(thread));
            }
        }
        "checklist" => {
            kept.insert("items".into(), json!(items::checked(given, items::MAX_ITEMS)?));
        }
        "poll" => {
            let asked = text("text").ok_or_else(|| Error::field("text", "required"))?;
            if asked.chars().count() > 300 {
                return Err(Error::field("text", "too_long"));
            }
            let choices = items::checked(given, items::MAX_CHOICES)?;
            if choices.len() < 2 {
                return Err(Error::field("items", "required"));
            }
            kept.insert("text".into(), json!(asked));
            kept.insert("items".into(), json!(choices));
            if given.get("many") == Some(&Value::Bool(true)) {
                kept.insert("many".into(), json!(true));
            }
        }
        "habits" => {
            kept.insert("items".into(), json!(habits::checked(given)?));
        }
        "turns" => kept.extend(turns::checked(given, crate::today(tx).await?)?),
        "buttons" => {
            let all = given
                .get("buttons")
                .and_then(Value::as_array)
                .filter(|b| !b.is_empty())
                .ok_or_else(|| Error::field("buttons", "required"))?;
            if all.len() > MAX_BUTTONS {
                return Err(Error::field("buttons", "too_many"));
            }
            let mut buttons = Vec::with_capacity(all.len());
            for one in all {
                buttons.push(button(tx, one).await?);
            }
            kept.insert("buttons".into(), json!(buttons));
        }
        "album" => {
            let folder = id("folder_id")?.ok_or_else(|| Error::field("folder_id", "required"))?;
            there(tx, FOLDER, folder, "folder_id").await?;
            kept.insert("folder_id".into(), json!(folder));
        }
        // One file or one folder, that a press opens.
        "file" => {
            if let Some(file) = id("file_id")? {
                there(tx, FILE, file, "file_id").await?;
                kept.insert("file_id".into(), json!(file));
            } else {
                let folder = id("folder_id")?.ok_or_else(|| Error::field("file_id", "required"))?;
                there(tx, FOLDER, folder, "folder_id").await?;
                kept.insert("folder_id".into(), json!(folder));
            }
        }
        // The explorer, on the folder it opens with: the root of the files without one.
        "folder" => {
            if let Some(folder) = id("folder_id")? {
                there(tx, FOLDER, folder, "folder_id").await?;
                kept.insert("folder_id".into(), json!(folder));
            }
            if given.get("last").and_then(Value::as_bool) == Some(true) {
                kept.insert("last".into(), json!(true));
            }
        }
        // Only what is for some days, counted from the day somebody looks.
        "tasks" | "agenda" => {
            if let Some(when) = text("when") {
                if !WHENS.contains(&when) {
                    return Err(Error::field("when", "invalid"));
                }
                kept.insert("when".into(), json!(when));
            }
        }
        // The others show what the person has: there is nothing to say.
        _ => {}
    }
    // Before the figure, when somebody wants one: `usual`, or a symbol of the pages.
    if matches!(kind, "clock" | "countdown" | "timer") && given.contains_key("symbol") {
        let said = crate::icon(Some(text("symbol").unwrap_or_default()))
            .map_err(|_| Error::field("symbol", "invalid"))?;
        if let Some(Some(symbol)) = said {
            kept.insert("symbol".into(), json!(symbol));
        }
    }
    Ok(Value::Object(kept))
}

/// Which rows of a table: all of them, those of one of its views, and only those that go with the data of the page.
async fn rows_of(
    tx: &mut Tx,
    table: Uuid,
    view: Option<Uuid>,
    given: &Map<String, Value>,
    kept: &mut Map<String, Value>,
) -> Result<Vec<bragnan_tables::Field>, Error> {
    there(tx, TABLE, table, "table_id").await?;
    kept.insert("table_id".into(), json!(table));
    if let Some(view) = view {
        let of_table: bool =
            sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM data_views WHERE id = $1 AND table_id = $2)")
                .bind(view)
                .bind(table)
                .fetch_one(&mut **tx)
                .await
                .map_err(db_err)?;
        if !of_table {
            return Err(Error::field("view_id", "invalid"));
        }
        kept.insert("view_id".into(), json!(view));
    }
    let fields = bragnan_tables::fields(tx, table).await?;
    let conditions = follows_in(given, &fields)?;
    if !conditions.is_empty() {
        kept.insert("where".into(), json!(conditions));
    }
    Ok(fields)
}

/// The places a map has of its own, each with a day and a word about it.
fn places(given: &Map<String, Value>) -> Result<Vec<Value>, Error> {
    let said = given
        .get("places")
        .and_then(Value::as_array)
        .into_iter()
        .flatten();
    let all = said
        .map(|p| crate::values::place(p, true).ok_or_else(|| Error::field("places", "invalid")))
        .collect::<Result<Vec<_>, _>>()?;
    if all.len() > crate::values::MAX_PLACES {
        return Err(Error::field("places", "too_many"));
    }
    Ok(all)
}

/// What a press does: opens a page, runs an automation, asks Bragnan something, or changes data that widgets share. What it is
/// allowed to do is checked when it is pressed, for who presses it.
async fn button(tx: &mut Tx, given: &Value) -> Result<Value, Error> {
    let said = |key: &str| {
        given
            .get(key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|t| !t.is_empty())
    };
    let wrong = || Error::field("buttons", "invalid");
    let name = said("name").ok_or_else(|| Error::field("buttons", "required"))?;
    if name.chars().count() > 60 {
        return Err(Error::field("buttons", "too_long"));
    }
    let id = |key: &str| said(key).and_then(|t| Uuid::parse_str(t).ok()).ok_or_else(wrong);
    let mut kept = json!({ "name": name, "act": said("act") });
    match said("act") {
        Some("page") => {
            let page = id("page_id")?;
            there(
                tx,
                "SELECT EXISTS (SELECT 1 FROM pages WHERE id = $1)",
                page,
                "buttons",
            )
            .await?;
            kept["page_id"] = json!(page);
        }
        Some("automation") => {
            let automation = id("automation_id")?;
            there(
                tx,
                "SELECT EXISTS (SELECT 1 FROM automations WHERE id = $1)",
                automation,
                "buttons",
            )
            .await?;
            kept["automation_id"] = json!(automation);
        }
        Some("ask") => {
            let asked = said("text").ok_or_else(|| Error::field("buttons", "required"))?;
            if asked.chars().count() > MAX_ASKED {
                return Err(Error::field("buttons", "too_long"));
            }
            kept["text"] = json!(asked);
        }
        Some("value") => {
            kept["value"] = json!(
                said("value")
                    .filter(|v| crate::values::is_name(v))
                    .ok_or_else(wrong)?
            );
            // Added to what it is worth, or put in its place; a yes or no turns when neither is said.
            match (given.get("add").and_then(Value::as_f64), given.get("set")) {
                (Some(n), _) if n.is_finite() && n != 0.0 => kept["add"] = json!(n),
                (None, Some(set)) if !set.is_null() && set.to_string().len() <= 4000 => {
                    kept["set"] = set.clone()
                }
                (None, None | Some(Value::Null)) => {}
                _ => return Err(wrong()),
            }
        }
        _ => return Err(wrong()),
    }
    Ok(kept)
}

/// The one value a widget follows.
fn name<'a>(given: &'a Map<String, Value>, key: &str) -> Result<&'a str, Error> {
    given
        .get(key)
        .and_then(Value::as_str)
        .filter(|n| crate::values::is_name(n))
        .ok_or_else(|| Error::field(key, "invalid"))
}

/// The names of the data a widget uses, each once.
fn names(given: &Map<String, Value>, key: &str) -> Result<Vec<String>, Error> {
    let mut out: Vec<String> = Vec::new();
    let said = given.get(key).and_then(Value::as_array).into_iter().flatten();
    for name in said {
        let name = name
            .as_str()
            .filter(|n| crate::values::is_name(n))
            .ok_or_else(|| Error::field(key, "invalid"))?;
        if !out.iter().any(|n| n == name) {
            out.push(name.to_owned());
        }
    }
    if out.len() > MAX_NAMES {
        return Err(Error::field(key, "too_many"));
    }
    Ok(out)
}

/// Numbers drawn against what they should reach: from `least`, 0 unless it is said, to `most` or to what other data is worth.
fn gauges(given: &Map<String, Value>, shown: &[String]) -> Result<Vec<Value>, Error> {
    let wrong = || Error::field("gauges", "invalid");
    let mut out: Vec<Value> = Vec::new();
    let said = given
        .get("gauges")
        .and_then(Value::as_array)
        .into_iter()
        .flatten();
    for one in said {
        let number = |key: &str| match one.get(key).filter(|v| !v.is_null()) {
            None => Ok(None),
            Some(v) => v
                .as_f64()
                .filter(|n| n.abs() <= MAX_AMOUNT)
                .map(Some)
                .ok_or_else(wrong),
        };
        let name = one.get("value").and_then(Value::as_str).ok_or_else(wrong)?;
        // Of data that is no longer shown.
        if !shown.iter().any(|n| n == name) {
            continue;
        }
        if out.iter().any(|g| g["value"] == name) {
            return Err(wrong());
        }
        let mut gauge = json!({ "value": name });
        let least = number("least")?;
        if let Some(least) = least {
            gauge["least"] = json!(least);
        }
        match (number("most")?, one.get("most_value").and_then(Value::as_str)) {
            (_, Some(other)) if crate::values::is_name(other) && other != name => {
                gauge["most_value"] = json!(other);
            }
            (Some(most), None) if most > least.unwrap_or(0.0) => gauge["most"] = json!(most),
            _ => return Err(wrong()),
        }
        out.push(gauge);
    }
    Ok(out)
}

/// The columns a form asks for, each once; what is computed cannot be filled in.
fn columns(given: &Map<String, Value>, fields: &[bragnan_tables::Field]) -> Result<Vec<String>, Error> {
    let mut out: Vec<String> = Vec::new();
    let said = given
        .get("fields")
        .and_then(Value::as_array)
        .into_iter()
        .flatten();
    for column in said {
        let field = column
            .as_str()
            .and_then(|f| bragnan_tables::find(fields, f))
            .filter(|f| f.kind != bragnan_tables::Kind::Formula)
            .ok_or_else(|| Error::field("fields", "invalid"))?;
        if !out.contains(&field.key) {
            out.push(field.key.clone());
        }
    }
    if out.len() > MAX_COLUMNS {
        return Err(Error::field("fields", "too_many"));
    }
    Ok(out)
}

/// Only the rows whose column is what a value is worth: `[{ "field", "value" }]`.
fn follows_in(given: &Map<String, Value>, columns: &[bragnan_tables::Field]) -> Result<Vec<Value>, Error> {
    let said: Vec<&Value> = given
        .get("where")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .collect();
    if said.len() > MAX_WHERE {
        return Err(Error::field("where", "too_many"));
    }
    said.into_iter()
        .map(|c| {
            let text = |key: &str| c.get(key).and_then(Value::as_str);
            let field = text("field").and_then(|f| bragnan_tables::find(columns, f));
            let value = text("value").filter(|v| crate::values::is_name(v));
            match (field, value) {
                (Some(f), Some(v)) => Ok(json!({ "field": f.key, "value": v })),
                _ => Err(Error::field("where", "invalid")),
            }
        })
        .collect()
}

/// The address of a site, never a script nor one with a password in it.
fn site(said: &str) -> Option<url::Url> {
    url::Url::parse(said).ok().filter(|u| {
        said.len() <= MAX_ADDRESS
            && matches!(u.scheme(), "http" | "https")
            && u.host_str().is_some_and(|h| !h.is_empty())
            && u.username().is_empty()
            && u.password().is_none()
    })
}

/// The address of a site whose news are read, with what people leave out when they type it. Only `https`: what anyone on the way can
/// change is not read.
pub fn feed_address(typed: &str) -> Option<url::Url> {
    let typed = typed.trim();
    let bare = typed
        .strip_prefix("feed:")
        .map_or(typed, |t| t.trim_start_matches("//"));
    let whole = match bare.split_once("://") {
        Some((scheme, rest)) if scheme.eq_ignore_ascii_case("http") => format!("https://{rest}"),
        Some(_) => bare.to_owned(),
        None => format!("https://{bare}"),
    };
    site(&whole).filter(|u| {
        u.scheme() == "https" && u.as_str().len() <= MAX_FEED && u.host_str().is_some_and(|h| h.contains('.'))
    })
}

/// The addresses whose news are gathered, each once.
fn feeds(given: &Map<String, Value>) -> Result<Vec<String>, Error> {
    let mut all: Vec<String> = Vec::new();
    for one in given.get("feeds").and_then(Value::as_array).into_iter().flatten() {
        let said = one.as_str().map_or("", str::trim);
        if said.is_empty() {
            continue;
        }
        let url = feed_address(said).ok_or_else(|| Error::field("feeds", "invalid"))?;
        if !all.iter().any(|a| a == url.as_str()) {
            all.push(url.into());
        }
    }
    match all.len() {
        0 => Err(Error::field("feeds", "required")),
        n if n > MAX_FEEDS => Err(Error::field("feeds", "too_many")),
        _ => Ok(all),
    }
}

/// The devices that are shown, each once: as Home Assistant names them (`light.kitchen`), or as a home does, with the number of
/// their system first (`1/light.kitchen`).
fn devices(given: &Map<String, Value>, of_home: bool) -> Result<Vec<&str>, Error> {
    let mut all: Vec<&str> = Vec::new();
    for one in given
        .get("devices")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let said = one.as_str().map_or("", str::trim);
        let in_home = || {
            said.len() <= MAX_DEVICE
                && said.split_once('/').is_some_and(|(hub, id)| {
                    hub.parse::<i16>().is_ok_and(|n| n > 0)
                        && !id.is_empty()
                        && !id.chars().any(|c| c.is_control() || c == ',')
                })
        };
        let named = said.split_once('.').is_some_and(|(domain, name)| {
            let plain = |s: &str| {
                !s.is_empty()
                    && s.bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
            };
            said.len() <= MAX_DEVICE && plain(domain) && plain(name)
        });
        if !(if of_home { in_home() } else { named }) {
            return Err(Error::field("devices", "invalid"));
        }
        if !all.contains(&said) {
            all.push(said);
        }
    }
    match all.len() {
        0 => Err(Error::field("devices", "required")),
        n if n > MAX_DEVICES => Err(Error::field("devices", "too_many")),
        _ => Ok(all),
    }
}

/// A shortcut to a site.
fn link(given: &Value) -> Result<Value, Error> {
    let said = |name: &str| given.get(name).and_then(Value::as_str).map_or("", str::trim);
    let (name, address) = (said("name"), said("url"));
    if name.chars().count() > 80 || address.len() > MAX_ADDRESS {
        return Err(Error::field("links", "too_long"));
    }
    let url = site(address).ok_or_else(|| Error::field("links", "invalid"))?;
    let name = if name.is_empty() {
        url.host_str().unwrap_or_default()
    } else {
        name
    };
    Ok(json!({ "name": name, "url": url.as_str() }))
}

async fn there(tx: &mut Tx, ask: &'static str, id: Uuid, field: &str) -> Result<(), Error> {
    let there: bool = sqlx::query_scalar(ask)
        .bind(id)
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)?;
    if there {
        Ok(())
    } else {
        Err(Error::field(field, "invalid"))
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn what_a_page_begins_with_fits_on_it() {
        let whole: Value = serde_json::from_str(include_str!("../../../contracts/page-tiles.json")).unwrap();
        assert_eq!(whole["columns"], COLUMNS);
        assert_eq!(
            whole["most"],
            json!({ "pages": crate::MAX_PAGES, "tiles": crate::MAX_TILES })
        );
        for k in kinds() {
            assert!(
                k.w >= k.least[0] && k.h >= k.least[1] && k.w <= COLUMNS,
                "{}",
                k.id
            );
        }
        for s in starts() {
            for (i, t) in s.tiles.iter().enumerate() {
                let k = kind(&t.kind).unwrap();
                let [x, y, w, h] = t.at;
                assert!(
                    x >= 0 && x + w <= COLUMNS && w >= k.least[0] && h >= k.least[1],
                    "{} {}",
                    s.id,
                    t.kind
                );
                let covered = s.tiles[..i].iter().any(|o| {
                    let [a, b, c, d] = o.at;
                    crate::overlap((a, b, c, d), (x, y, w, h))
                });
                assert!(!covered, "{} {}", s.id, t.kind);
            }
        }
        assert!(start("blank").unwrap().tiles.is_empty());
    }
}
