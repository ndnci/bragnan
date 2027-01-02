//! What a page was before each change (ADR-0291), and going back to it.
//!
//! The database keeps the page as it is just before something changes it ([`begin`]): once for all that one request of the
//! assistant does, once for what a person does in one go. Going back is a change too, so that nothing is lost by trying.

use std::collections::BTreeSet;

use bragnan_core::error::Error;
use bragnan_db::{Db, Tx, db_err, sqlx};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use time::OffsetDateTime;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{Page, Tile, hold, picture, values};

/// Earlier versions kept of one page, and for how many days after the last change that joined them.
pub const MAX_VERSIONS: i32 = 30;
pub const VERSION_DAYS: i32 = 90;

/// A page as it was.
#[derive(Debug, Clone, Deserialize)]
struct Was {
    name: String,
    icon: Option<String>,
    colour: Option<String>,
    picture: Option<picture::Picture>,
    tiles: Vec<Tile>,
}

/// What the change after a version did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, ToSchema)]
#[schema(as = PageChange)]
pub struct Change {
    pub added: usize,
    pub removed: usize,
    /// Widgets that show something else than before, or are called otherwise.
    pub changed: usize,
    /// Widgets that only have another place or size.
    pub moved: usize,
    /// Its name, its symbol, its colour or its picture.
    pub looks: bool,
}

impl Change {
    fn between(was: &Was, now: &Was) -> Self {
        let mut done = Self {
            added: now
                .tiles
                .iter()
                .filter(|t| !was.tiles.iter().any(|w| w.id == t.id))
                .count(),
            looks: (&was.name, &was.icon, &was.colour, &was.picture)
                != (&now.name, &now.icon, &now.colour, &now.picture),
            ..Self::default()
        };
        for w in &was.tiles {
            match now.tiles.iter().find(|t| t.id == w.id) {
                None => done.removed += 1,
                Some(t) if (&t.title, &t.colour) != (&w.title, &w.colour) || !same(t, w) => done.changed += 1,
                Some(t) if (t.x, t.y, t.w, t.h) != (w.x, w.y, w.w, w.h) => done.moved += 1,
                Some(_) => {}
            }
        }
        done
    }

    fn is_nothing(&self) -> bool {
        *self == Self::default()
    }
}

/// They show the same. Whose turn it is changes by itself, and with what people do: that is no change of the page.
fn same(a: &Tile, b: &Tile) -> bool {
    let without = |t: &Tile| {
        let mut config = t.config.clone();
        if let Some(c) = config.as_object_mut().filter(|_| t.kind == "turns") {
            c.remove("turn");
            // Nor who comes with a group, or whose account was closed: nobody changed the page for that.
            if let Some(items) = c.get_mut("items").and_then(Value::as_array_mut) {
                items.retain(|i| i["group"] != true);
                for i in items.iter_mut().filter_map(Value::as_object_mut) {
                    i.remove("gone");
                }
            }
        }
        config
    };
    without(a) == without(b)
}

/// A page as it was before a change, and what that change did.
#[derive(Debug, Clone, Serialize, ToSchema)]
#[schema(as = PageVersion)]
pub struct Version {
    pub id: Uuid,
    /// When the change that followed ended.
    #[serde(with = "time::serde::rfc3339")]
    pub changed_at: OffsetDateTime,
    /// Who made that change, when it is not the caller; empty when they are gone.
    pub by: Option<String>,
    /// The assistant made it for them, in this request, unless it was deleted since.
    pub by_agent: bool,
    pub run_id: Option<Uuid>,
    /// That change was going back to an earlier version.
    pub going_back: bool,
    pub change: Change,
    pub name: String,
    pub icon: Option<String>,
    pub colour: Option<String>,
    /// Its picture, when it can still come back.
    pub picture: Option<picture::Picture>,
    /// Of an answer or a note, only the first words.
    pub tiles: Vec<Tile>,
}

/// Holds the page, and keeps what it was: everything that changes a page begins here.
pub(crate) async fn begin(tx: &mut Tx, page: Uuid) -> Result<(), Error> {
    hold(tx, page).await?;
    keep(tx, page, false).await
}

async fn keep(tx: &mut Tx, page: Uuid, going_back: bool) -> Result<(), Error> {
    // The version one goes back to can be the oldest of a full list: it goes at the next change, once its ticks are read.
    let most = MAX_VERSIONS + i32::from(going_back);
    sqlx::query(
        "SELECT app_keep_page_version($1, nullif(current_setting('app.page_run', true), '')::uuid, $2, $3)",
    )
    .bind(page)
    .bind(going_back)
    .bind(most)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(())
}

/// What this transaction changes is done by the assistant, for this request.
pub async fn by_run(tx: &mut Tx, run: Uuid) -> Result<(), Error> {
    sqlx::query("SELECT set_config('app.page_run', $1, true)")
        .bind(run.to_string())
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    Ok(())
}

#[derive(sqlx::FromRow)]
struct Row {
    id: Uuid,
    changed_at: OffsetDateTime,
    by: Option<String>,
    by_agent: bool,
    run_id: Option<Uuid>,
    going_back: bool,
    #[sqlx(json)]
    was: Was,
}

async fn as_it_is(tx: &mut Tx, page: Uuid) -> Result<Was, Error> {
    let now = crate::get(tx, page).await?;
    Ok(Was {
        name: now.name,
        icon: now.icon,
        colour: now.colour,
        picture: now.picture.map(|p| picture::Picture { gone: false, ..p }),
        tiles: now.tiles,
    })
}

/// The earlier versions that the caller can go back to, the last one first. What changed nothing is not one.
pub async fn list(tx: &mut Tx, page: Uuid) -> Result<Vec<Version>, Error> {
    let mut after = as_it_is(tx, page).await?;
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT v.id, v.changed_at, v.by_agent, v.run_id, v.going_back, v.was,
                CASE WHEN v.by_user IS DISTINCT FROM app_user()
                     THEN coalesce((SELECT u.display_name FROM users u WHERE u.id = v.by_user), '') END AS by
         FROM page_versions v WHERE v.page_id = $1 ORDER BY v.created_at DESC, v.id DESC",
    )
    .bind(page)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    let there: Vec<Uuid> =
        sqlx::query_scalar("SELECT id FROM page_pictures WHERE page_id = $1 AND app_page_picture_there(id)")
            .bind(page)
            .fetch_all(&mut **tx)
            .await
            .map_err(db_err)?;
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let change = Change::between(&row.was, &after);
        if change.is_nothing() {
            continue;
        }
        after = row.was.clone();
        let mut was = row.was;
        for tile in &mut was.tiles {
            if let Some(text) = tile.config.get("text").and_then(|t| t.as_str()) {
                tile.config["text"] = text.chars().take(280).collect::<String>().into();
            }
        }
        out.push(Version {
            id: row.id,
            changed_at: row.changed_at,
            by: row.by,
            by_agent: row.by_agent,
            run_id: row.run_id,
            going_back: row.going_back,
            change,
            name: was.name,
            icon: was.icon,
            colour: was.colour,
            picture: was.picture.filter(|p| there.contains(&p.id)),
            tiles: was.tiles,
        });
    }
    Ok(out)
}

/// Puts a page back as it was before a change; without `version`, before the last one.
pub async fn go_back(tx: &mut Tx, page: Uuid, version: Option<Uuid>) -> Result<Page, Error> {
    hold(tx, page).await?;
    let version = match version {
        Some(id) => id,
        None => list(tx, page).await?.first().ok_or_else(Error::not_found)?.id,
    };
    let was: sqlx::types::Json<Was> =
        sqlx::query_scalar("SELECT was FROM page_versions WHERE id = $1 AND page_id = $2")
            .bind(version)
            .bind(page)
            .fetch_optional(&mut **tx)
            .await
            .map_err(db_err)?
            .ok_or_else(Error::not_found)?;
    let mut was = was.0;
    let now = crate::tiles(tx, page).await?;
    let there: Vec<Uuid> = now.iter().map(|t| t.id).collect();
    let stays: Vec<Uuid> = was.tiles.iter().map(|t| t.id).collect();
    let back: Vec<Uuid> = stays.iter().copied().filter(|id| !there.contains(id)).collect();
    keep(tx, page, true).await?;
    sqlx::query("UPDATE pages SET name = $2, icon = $3, colour = $4 WHERE id = $1")
        .bind(page)
        .bind(&was.name)
        .bind(&was.icon)
        .bind(&was.colour)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    sqlx::query("DELETE FROM page_tiles WHERE page_id = $1 AND id <> ALL ($2)")
        .bind(page)
        .bind(&stays)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    for t in was.tiles.iter_mut().filter(|t| t.kind == "turns") {
        // Whose turn it is goes on from where it is now, whatever the page was like.
        if let Some(n) = now.iter().find(|n| n.id == t.id && n.kind == t.kind) {
            t.config["turn"] = n.config["turn"].clone();
            crate::turns::stays(&n.config, &mut t.config, crate::today(tx).await?);
        }
    }
    for t in &was.tiles {
        // One that stayed is written over, so that what is ticked in it since stays ticked.
        let sql = if back.contains(&t.id) {
            "INSERT INTO page_tiles (id, page_id, tenant_id, user_id, kind, title, colour, config, x, y, w, h)
             SELECT $2, p.id, p.tenant_id, p.user_id, $3, $4, $5, $6, $7, $8, $9, $10 FROM pages p WHERE p.id = $1"
        } else {
            "UPDATE page_tiles SET title = $4, colour = $5, config = $6, x = $7, y = $8, w = $9, h = $10, updated_at = now()
             WHERE id = $2 AND page_id = $1 AND kind = $3"
        };
        sqlx::query(sql)
            .bind(page)
            .bind(t.id)
            .bind(&t.kind)
            .bind(&t.title)
            .bind(&t.colour)
            .bind(&t.config)
            .bind(t.x)
            .bind(t.y)
            .bind(t.w)
            .bind(t.h)
            .execute(&mut **tx)
            .await
            .map_err(db_err)?;
        let used: BTreeSet<String> = values::used(t.title.as_deref(), &t.config);
        values::link(tx, page, t.id, &used).await?;
        if !back.contains(&t.id) && crate::items::has_items(&t.kind) {
            crate::items::forget(tx, t).await?;
        }
    }
    if !back.is_empty() {
        sqlx::query("SELECT app_page_marks_back($1, $2)")
            .bind(version)
            .bind(&back)
            .execute(&mut **tx)
            .await
            .map_err(db_err)?;
    }
    picture::back(tx, page, was.picture.as_ref()).await?;
    crate::get(tx, page).await
}

/// Forgets the versions nobody went back to for a long time. Their pictures go at the next change of the page, or with it.
pub async fn sweep(db: &Db) -> Result<u64, Error> {
    sqlx::query("DELETE FROM page_versions WHERE changed_at < now() - make_interval(days => $1)")
        .bind(VERSION_DAYS)
        .execute(db.system())
        .await
        .map(|gone| gone.rows_affected())
        .map_err(db_err)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn page(name: &str, tiles: &[(u128, &str, i32)]) -> Was {
        Was {
            name: name.into(),
            icon: None,
            colour: None,
            picture: None,
            tiles: tiles
                .iter()
                .map(|(id, text, y)| Tile {
                    id: Uuid::from_u128(*id),
                    kind: "note".into(),
                    title: None,
                    colour: None,
                    config: json!({ "text": text }),
                    x: 0,
                    y: *y,
                    w: 4,
                    h: 4,
                    marks: vec![],
                    told: None,
                    faces: vec![],
                })
                .collect(),
        }
    }

    #[test]
    fn a_change_says_what_it_did() {
        let was = page("Garden", &[(1, "Seeds", 0), (2, "Water", 4), (3, "Tools", 8)]);
        let now = page(
            "My garden",
            &[(1, "More seeds", 8), (2, "Water", 0), (4, "Sun", 4)],
        );
        assert_eq!(
            Change::between(&was, &now),
            Change {
                added: 1,
                removed: 1,
                changed: 1,
                moved: 1,
                looks: true
            }
        );
        assert!(Change::between(&was, &was).is_nothing());
    }
}
