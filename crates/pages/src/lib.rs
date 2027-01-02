//! Pages people arrange (ADR-0260): what they want in sight, on a grid of their own.
//!
//! A page belongs to one person and holds tiles: an answer or a view of it, a table, an app, a note, or what the day holds.
//! A tile says what to show, never a copy of it, but for the words of an answer, which stay when its request is deleted.
//! It can be shown to others: to people and spaces of the instance (`sharing`), and on the web (`public`, ADR-0270).
//! Everything runs in the caller's scope; the agent uses the same functions through its tools.

mod begin;
mod chart;
pub mod habits;
pub mod history;
pub mod items;
mod kinds;
pub mod people;
pub mod picture;
pub mod public;
pub mod sharing;
mod timeline;
pub mod turns;
pub mod values;

use bragnan_core::accents;
use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{Tx, db_err, sqlx};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use time::OffsetDateTime;
use utoipa::ToSchema;
use uuid::Uuid;

pub use begin::Here;
pub use kinds::{COLUMNS, Kind, Start, feed_address, kind, kinds, rates, start, starts, table_part};

pub const FEATURE: &str = "pages";

/// The most one person keeps, and one page holds: a page is read whole.
pub const MAX_PAGES: i64 = 100;
pub const MAX_TILES: usize = 40;
const MAX_NAME: usize = 80;
const MAX_TITLE: usize = 120;
/// Rows of the grid.
const MAX_ROWS: i32 = 1000;
const MAX_HEIGHT: i32 = 30;

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow, ToSchema)]
#[schema(as = PageTile)]
pub struct Tile {
    pub id: Uuid,
    /// One of `contracts/page-tiles.json`.
    pub kind: String,
    /// What the person called it; without it, the name of what it shows.
    pub title: Option<String>,
    pub colour: Option<String>,
    /// What to show: `text` and `run_id` of an answer, `text` of a note, `table_id` and `view_id`, `app`, `zone`.
    #[schema(value_type = Object)]
    pub config: Value,
    /// Its first column and row, from zero, then how many of each it takes.
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    /// Of a checklist or a poll: what was ticked, and who voted. Not in a list of pages.
    #[sqlx(skip)]
    #[serde(default)]
    #[schema(required = true)]
    pub marks: Vec<items::Mark>,
    /// Of turns, when the caller takes part under their account (ADR-0308): whether they are told of their turns.
    #[sqlx(skip)]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub told: Option<bool>,
    /// Of turns: those who take part under their account, as the caller sees them.
    #[sqlx(skip)]
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub faces: Vec<people::PagePerson>,
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow, ToSchema)]
#[schema(as = PersonPage)]
pub struct Page {
    pub id: Uuid,
    pub name: String,
    pub icon: Option<String>,
    pub colour: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    pub updated_at: OffsetDateTime,
    /// What the caller may do with it: `own`, `change`, or only `see`.
    pub access: String,
    /// Whose it is, when it is not the caller's.
    pub owner: Option<String>,
    /// The caller shows it to somebody, or on the web.
    pub shared: bool,
    pub on_the_web: bool,
    /// The version before what the assistant changed last, for a day: gone once somebody changed the page since, or went back.
    pub undo: Option<Uuid>,
    /// What is behind it (ADR-0266).
    #[sqlx(json(nullable))]
    pub picture: Option<picture::Picture>,
    /// The shared spaces it is shown to, of those the caller is in.
    pub spaces: Vec<Uuid>,
    #[sqlx(skip)]
    pub tiles: Vec<Tile>,
}

/// What a page is called and looks like; what is left out stays as it is.
#[derive(Debug, Clone, Default, Deserialize, ToSchema)]
#[schema(as = PersonPageRequest)]
pub struct PageRequest {
    pub name: Option<String>,
    /// The name of an icon; an empty one takes it off.
    pub icon: Option<String>,
    /// One of the colours of the interface; an empty one takes it off.
    pub colour: Option<String>,
    /// What a new page begins with: one of `starts` of `contracts/page-tiles.json`. Without it, nothing.
    pub start: Option<String>,
    /// Comes just before this page; `null` and absent are the same: nothing moves.
    pub before: Option<Uuid>,
    /// Goes after all the others.
    #[serde(default)]
    pub last: bool,
}

#[derive(Debug, Clone, Default, Deserialize, ToSchema)]
#[schema(as = PageTileRequest)]
pub struct TileRequest {
    /// Of a new one; it never changes.
    pub kind: Option<String>,
    /// An empty one takes it off.
    pub title: Option<String>,
    /// An empty one takes it off.
    pub colour: Option<String>,
    #[schema(value_type = Option<Object>)]
    pub config: Option<Value>,
}

/// Where a tile goes.
#[derive(Debug, Clone, Copy, Deserialize, ToSchema)]
#[schema(as = PageTilePlace)]
pub struct Place {
    pub id: Uuid,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

/// The columns of a page.
fn page_sql(rest: &str) -> sqlx::AssertSqlSafe<String> {
    sqlx::AssertSqlSafe(format!("{PAGE}, {} FROM pages p {rest}", picture::OF_PAGE))
}

const PAGE: &str = "SELECT p.id, p.name, p.icon, p.colour, p.updated_at, app_page_access(p.id) AS access,
        CASE WHEN p.user_id <> app_user() THEN coalesce((SELECT u.display_name FROM users u WHERE u.id = p.user_id), '') END AS owner,
        p.user_id = app_user() AND EXISTS (SELECT 1 FROM page_shares s WHERE s.page_id = p.id) AS shared,
        EXISTS (SELECT 1 FROM public_pages w WHERE w.page_id = p.id) AS on_the_web,
        (SELECT v.id FROM (SELECT * FROM page_versions l WHERE l.page_id = p.id ORDER BY l.created_at DESC, l.id DESC LIMIT 1) v
          WHERE v.by_agent AND v.by_user = app_user() AND NOT v.going_back AND v.changed_at > now() - interval '1 day'
            AND (p.user_id = app_user() OR v.changed_at >= p.updated_at)) AS undo,
        ARRAY(SELECT s.workspace_id FROM page_shares s
               WHERE s.page_id = p.id AND s.workspace_id = ANY (app_workspaces()) ORDER BY 1) AS spaces";
const TILE: &str = "SELECT id, kind, title, colour, config, x, y, w, h FROM page_tiles";

/// Every page with its tiles, those of others after the caller's own; of an answer or a note, only the first words: enough for a small picture of it.
pub async fn list(tx: &mut Tx) -> Result<Vec<Page>, Error> {
    let mut pages: Vec<Page> = sqlx::query_as(page_sql("ORDER BY p.user_id <> app_user(), p.position, p.id"))
        .fetch_all(&mut **tx)
        .await
        .map_err(db_err)?;
    #[derive(sqlx::FromRow)]
    struct Of {
        page_id: Uuid,
        #[sqlx(flatten)]
        tile: Tile,
    }
    let all: Vec<Of> = sqlx::query_as(
        "SELECT page_id, id, kind, title, colour, x, y, w, h,
                CASE WHEN config ? 'text' THEN jsonb_set(config, '{text}', to_jsonb(left(config ->> 'text', 280)))
                     ELSE config END AS config
         FROM page_tiles ORDER BY y, x, id",
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    for Of { page_id, tile } in all {
        if let Some(page) = pages.iter_mut().find(|p| p.id == page_id) {
            page.tiles.push(tile);
        }
    }
    Ok(pages)
}

pub async fn get(tx: &mut Tx, id: Uuid) -> Result<Page, Error> {
    let mut page: Page = sqlx::query_as(page_sql("WHERE p.id = $1"))
        .bind(id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db_err)?
        .ok_or_else(Error::not_found)?;
    page.tiles = tiles(tx, id).await?;
    if page.tiles.iter().any(|t| items::has_items(&t.kind)) {
        for mark in items::marks(tx, id).await? {
            if let Some(tile) = page.tiles.iter_mut().find(|t| t.id == mark.tile_id) {
                tile.marks.push(mark);
            }
        }
    }
    Ok(page)
}

async fn tiles(tx: &mut Tx, page: Uuid) -> Result<Vec<Tile>, Error> {
    let mut all: Vec<Tile> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{TILE} WHERE page_id = $1 ORDER BY y, x, id"
    )))
    .bind(page)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    people::live(tx, page, &mut all).await?;
    Ok(all)
}

/// The page, held until the end of the transaction: what is worked out from its tiles stays true. Only who may change it holds it.
async fn hold(tx: &mut Tx, id: Uuid) -> Result<(), Error> {
    let held = sqlx::query("UPDATE pages SET updated_at = now() WHERE id = $1")
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    if held.rows_affected() == 0 {
        return Err(refused(tx, id).await);
    }
    Ok(())
}

/// Somebody who only sees a page is told so; for anyone else it is not there.
async fn refused(tx: &mut Tx, id: Uuid) -> Error {
    let seen: Result<Option<String>, _> = sqlx::query_scalar("SELECT app_page_access($1)")
        .bind(id)
        .fetch_one(&mut **tx)
        .await;
    match seen {
        Ok(Some(_)) => Error::new(ErrorKind::Forbidden, "You can see this page, not change it."),
        Ok(None) => Error::not_found(),
        Err(e) => db_err(e),
    }
}

/// The day it is where the caller lives.
pub async fn today(tx: &mut Tx) -> Result<time::Date, Error> {
    sqlx::query_scalar("SELECT (now() AT TIME ZONE u.timezone)::date FROM users u WHERE u.id = app_user()")
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)
}

fn words(field: &str, text: &str, most: usize) -> Result<String, Error> {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.chars().any(char::is_control) {
        return Err(Error::field(field, "invalid"));
    }
    if text.chars().count() > most {
        return Err(Error::field(field, "too_long"));
    }
    Ok(text)
}

/// `None`: not said. `Some(None)`: taken off.
type Said = Option<Option<String>>;

fn colour(said: Option<&str>) -> Result<Said, Error> {
    match said.map(str::trim) {
        None => Ok(None),
        Some("") => Ok(Some(None)),
        Some(c) if accents::ACCENTS.contains(&c) => Ok(Some(Some(c.to_owned()))),
        Some(_) => Err(Error::field("colour", "invalid")),
    }
}

fn icon(said: Option<&str>) -> Result<Said, Error> {
    match said.map(str::trim) {
        None => Ok(None),
        Some("") => Ok(Some(None)),
        Some(i)
            if i.len() <= 40
                && i.starts_with(|c: char| c.is_ascii_lowercase())
                && i.chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-') =>
        {
            Ok(Some(Some(i.to_owned())))
        }
        Some(_) => Err(Error::field("icon", "invalid")),
    }
}

pub async fn create(tx: &mut Tx, req: &PageRequest, here: &Here<'_>) -> Result<Page, Error> {
    let name = words("name", req.name.as_deref().unwrap_or_default(), MAX_NAME)?;
    if name.is_empty() {
        return Err(Error::field("name", "required"));
    }
    let begins = match req.start.as_deref() {
        None => None,
        Some(id) => Some(start(id).ok_or_else(|| Error::field("start", "invalid"))?),
    };
    let known: i64 = sqlx::query_scalar("SELECT count(*) FROM pages WHERE user_id = app_user()")
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)?;
    if known >= MAX_PAGES {
        return Err(Error::field("name", "too_many"));
    }
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO pages (tenant_id, user_id, name, icon, colour, position)
         VALUES (app_tenant(), app_user(), $1, $2, $3, (SELECT coalesce(max(position), 0) + 1 FROM pages WHERE user_id = app_user()))
         RETURNING id",
    )
    .bind(&name)
    .bind(icon(req.icon.as_deref().or(begins.and_then(|s| s.icon.as_deref())))?.flatten())
    .bind(colour(req.colour.as_deref())?.flatten())
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)?;
    if let Some(start) = begins {
        begin::fill(tx, id, start, here).await?;
    }
    get(tx, id).await
}

pub async fn update(tx: &mut Tx, id: Uuid, req: &PageRequest) -> Result<Page, Error> {
    history::begin(tx, id).await?;
    if let Some(name) = &req.name {
        let name = words("name", name, MAX_NAME)?;
        if name.is_empty() {
            return Err(Error::field("name", "required"));
        }
        set(tx, id, "name", Some(&name)).await?;
    }
    if let Some(icon) = icon(req.icon.as_deref())? {
        set(tx, id, "icon", icon.as_deref()).await?;
    }
    if let Some(colour) = colour(req.colour.as_deref())? {
        set(tx, id, "colour", colour.as_deref()).await?;
    }
    // Each person has their own pages in their own order.
    if req.before.is_some() || req.last {
        sharing::owned(tx, id).await?;
    }
    let position: Option<f64> = match req.before {
        Some(before) if before != id => Some(
            sqlx::query_scalar(
                "SELECT (b.position + coalesce((SELECT max(p.position) FROM pages p
                                               WHERE p.user_id = app_user() AND p.position < b.position AND p.id <> $2), b.position - 2)) / 2
                 FROM pages b WHERE b.id = $1 AND b.user_id = app_user()",
            )
            .bind(before)
            .bind(id)
            .fetch_optional(&mut **tx)
            .await
            .map_err(db_err)?
            .ok_or_else(|| Error::field("before", "invalid"))?,
        ),
        _ if req.last => Some(
            sqlx::query_scalar("SELECT coalesce(max(position), 0) + 1 FROM pages WHERE user_id = app_user()")
                .fetch_one(&mut **tx)
                .await
                .map_err(db_err)?,
        ),
        _ => None,
    };
    if let Some(position) = position {
        sqlx::query("UPDATE pages SET position = $2 WHERE id = $1")
            .bind(id)
            .bind(position)
            .execute(&mut **tx)
            .await
            .map_err(db_err)?;
    }
    get(tx, id).await
}

/// `column` is one of ours, never what somebody wrote.
async fn set(tx: &mut Tx, id: Uuid, column: &'static str, value: Option<&str>) -> Result<(), Error> {
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "UPDATE pages SET {column} = $2 WHERE id = $1"
    )))
    .bind(id)
    .bind(value)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(())
}

pub async fn delete(tx: &mut Tx, id: Uuid) -> Result<(), Error> {
    let gone = sqlx::query("DELETE FROM pages WHERE id = $1")
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    if gone.rows_affected() == 0 {
        // Of somebody else: seen, never deleted.
        return Err(refused(tx, id).await);
    }
    Ok(())
}

type At = (i32, i32, i32, i32);

fn overlap((ax, ay, aw, ah): At, (bx, by, bw, bh): At) -> bool {
    ax < bx + bw && bx < ax + aw && ay < by + bh && by < ay + ah
}

/// The first place where a tile of this size fits, reading the page from the top.
fn free(taken: &[At], w: i32, h: i32) -> (i32, i32) {
    let end = taken.iter().map(|t| t.1 + t.3).max().unwrap_or(0);
    (0..end)
        .flat_map(|y| (0..=COLUMNS - w).map(move |x| (x, y)))
        .find(|(x, y)| !taken.iter().any(|t| overlap(*t, (*x, *y, w, h))))
        .unwrap_or((0, end))
}

async fn put(
    tx: &mut Tx,
    page: Uuid,
    kind: &str,
    title: Option<&str>,
    colour: Option<&str>,
    config: &Value,
    (x, y, w, h): At,
) -> Result<Uuid, Error> {
    sqlx::query_scalar(
        "INSERT INTO page_tiles (page_id, tenant_id, user_id, kind, title, colour, config, x, y, w, h)
         SELECT p.id, p.tenant_id, p.user_id, $2, $3, $4, $5, $6, $7, $8, $9 FROM pages p WHERE p.id = $1 RETURNING id",
    )
    .bind(page)
    .bind(kind)
    .bind(title)
    .bind(colour)
    .bind(config)
    .bind(x)
    .bind(y)
    .bind(w)
    .bind(h)
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)
}

/// Adds a tile at the first place where it fits. Gives the page, and which tile is new.
pub async fn add(tx: &mut Tx, page: Uuid, req: &TileRequest) -> Result<(Page, Uuid), Error> {
    history::begin(tx, page).await?;
    let kind = req
        .kind
        .as_deref()
        .and_then(kind)
        .ok_or_else(|| Error::field("kind", "invalid"))?;
    let there = tiles(tx, page).await?;
    if there.len() >= MAX_TILES {
        return Err(Error::field("kind", "too_many"));
    }
    if kind.once && there.iter().any(|t| t.kind == kind.id) {
        return Err(Error::field("kind", "exists"));
    }
    let mut given = req
        .config
        .clone()
        .unwrap_or_else(|| Value::Object(Default::default()));
    if kind.id == "turns" {
        given = people::resolved(tx, page, None, &given).await?;
    }
    let config = kinds::checked(tx, &kind.id, &given).await?;
    let title = words("title", req.title.as_deref().unwrap_or_default(), MAX_TITLE)?;
    let taken: Vec<At> = there.iter().map(|t| (t.x, t.y, t.w, t.h)).collect();
    let (x, y) = free(&taken, kind.w, kind.h);
    let id = put(
        tx,
        page,
        &kind.id,
        (!title.is_empty()).then_some(&title),
        colour(req.colour.as_deref())?.flatten().as_deref(),
        &config,
        (x, y, kind.w, kind.h),
    )
    .await?;
    let used = values::used((!title.is_empty()).then_some(&title), &config);
    if !used.is_empty() {
        values::link(tx, page, id, &used).await?;
    }
    if kind.id == "turns" {
        people::changed(tx, id, &config).await?;
    }
    Ok((get(tx, page).await?, id))
}

pub async fn change(tx: &mut Tx, page: Uuid, id: Uuid, req: &TileRequest) -> Result<Page, Error> {
    history::begin(tx, page).await?;
    let mut tile = tiles(tx, page)
        .await?
        .into_iter()
        .find(|t| t.id == id)
        .ok_or_else(Error::not_found)?;
    if let Some(title) = &req.title {
        let title = words("title", title, MAX_TITLE)?;
        tile.title = (!title.is_empty()).then_some(title);
    }
    if let Some(colour) = colour(req.colour.as_deref())? {
        tile.colour = colour;
    }
    if let Some(config) = &req.config {
        let turns = tile.kind == "turns";
        let config = if turns {
            &people::resolved(tx, page, Some(&tile.config), config).await?
        } else {
            config
        };
        let was = std::mem::replace(&mut tile.config, kinds::checked(tx, &tile.kind, config).await?);
        if turns {
            turns::stays(&was, &mut tile.config, today(tx).await?);
        }
    }
    sqlx::query(
        "UPDATE page_tiles SET title = $2, colour = $3, config = $4, updated_at = now() WHERE id = $1",
    )
    .bind(id)
    .bind(&tile.title)
    .bind(&tile.colour)
    .bind(&tile.config)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    if req.title.is_some() || req.config.is_some() {
        let used = values::used(tile.title.as_deref(), &tile.config);
        values::link(tx, page, id, &used).await?;
    }
    if req.config.is_some() && items::has_items(&tile.kind) {
        items::forget(tx, &tile).await?;
    }
    if req.config.is_some() && tile.kind == "turns" {
        people::changed(tx, id, &tile.config).await?;
    }
    get(tx, page).await
}

pub async fn remove(tx: &mut Tx, page: Uuid, id: Uuid) -> Result<Page, Error> {
    history::begin(tx, page).await?;
    let gone = sqlx::query("DELETE FROM page_tiles WHERE id = $1 AND page_id = $2")
        .bind(id)
        .bind(page)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    if gone.rows_affected() == 0 {
        return Err(Error::not_found());
    }
    get(tx, page).await
}

/// Puts every tile where the person left it. All of them are named: one added meanwhile from elsewhere is never covered.
pub async fn arrange(tx: &mut Tx, page: Uuid, places: &[Place]) -> Result<Page, Error> {
    history::begin(tx, page).await?;
    let there = tiles(tx, page).await?;
    if places.len() != there.len() || there.iter().any(|t| !places.iter().any(|p| p.id == t.id)) {
        return Err(Error::conflict(
            "places",
            "changed",
            "The tiles of this page changed meanwhile.",
        ));
    }
    for (i, p) in places.iter().enumerate() {
        let at = (p.x, p.y, p.w, p.h);
        let least = there
            .iter()
            .find(|t| t.id == p.id)
            .and_then(|t| kind(&t.kind))
            .map_or([1, 1], |k| k.least);
        let fits = p.x >= 0
            && p.y >= 0
            && p.w >= least[0]
            && p.h >= least[1]
            && p.w <= COLUMNS
            && p.x <= COLUMNS - p.w
            && p.h <= MAX_HEIGHT
            && p.y < MAX_ROWS;
        if !fits || places[..i].iter().any(|o| overlap((o.x, o.y, o.w, o.h), at)) {
            return Err(Error::field("places", "invalid"));
        }
    }
    for p in places {
        sqlx::query(
            "UPDATE page_tiles SET x = $2, y = $3, w = $4, h = $5, updated_at = now()
             WHERE id = $1 AND (x, y, w, h) IS DISTINCT FROM ($2, $3, $4, $5)",
        )
        .bind(p.id)
        .bind(p.x)
        .bind(p.y)
        .bind(p.w)
        .bind(p.h)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    }
    get(tx, page).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tile_goes_to_the_first_room_there_is() {
        assert_eq!(free(&[], 4, 4), (0, 0));
        assert_eq!(free(&[(0, 0, 4, 4)], 4, 4), (4, 0));
        assert_eq!(free(&[(0, 0, 10, 4)], 4, 4), (0, 4));
        assert_eq!(
            free(&[(0, 0, 4, 2), (4, 0, 8, 6)], 4, 4),
            (0, 2),
            "under the small one"
        );
    }
}
