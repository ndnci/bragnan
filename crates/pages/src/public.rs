//! A page on the web, for people without an account (ADR-0270).
//!
//! - What visitors see is a copy, made when its owner puts it there. It follows the page only when they chose that, and then
//!   it is made again once a minute at most, whatever the number of visitors.
//! - Only the widgets that say something by themselves are in the copy (`public` in `contracts/page-tiles.json`): what somebody has,
//!   such as their emails or their tasks, never leaves the server, and neither does what acts, such as "Ask Bragnan".
//! - The copy is made in the scope of the owner: what they can no longer read is no longer shown.
//! - It opens until the day they chose, as long as they are here and may share this way.

use std::collections::{BTreeMap, BTreeSet};

use bragnan_core::error::{Error, ErrorKind, FieldError};
use bragnan_db::{Db, Scope, Tx, db_err, sqlx};
use bragnan_identity::public_address::{self, Key, MAX_SLUG};
use bragnan_tables::query::{Page as Rows, Period, Query, SummaryRequest};
use bragnan_tables::views::ViewKind;
use bragnan_tables::{Field, Options};
use bragnan_views::Words;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use sqlx::types::Json;
use time::{Duration, OffsetDateTime};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{Page, Tile, chart, kind, picture::Picture, sharing::owned, table_part, timeline, values};

/// The switch of the instance (`contracts/features.json`).
pub const FEATURE: &str = "public_pages";
/// Pages of a person on the web, at once.
const MOST: i64 = 50;
/// The furthest day a page can stop being there; without one, it stays.
pub const MAX_DAYS: i64 = 3650;
/// A copy that follows its page is not made again before.
const FOLLOWS_EVERY: Duration = Duration::seconds(60);

/// A page on the web, for its owner.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Public {
    pub page_id: Uuid,
    pub slug: String,
    pub name: String,
    /// The copy is made again when the page changes.
    pub follows: bool,
    /// It asks for a password.
    pub locked: bool,
    pub listed: bool,
    pub expires_at: Option<OffsetDateTime>,
    pub opened: i64,
    /// The page was changed since: visitors still see what it was.
    pub outdated: bool,
    pub created_at: OffsetDateTime,
    pub updated_at: OffsetDateTime,
    /// The domain that opens it, when its owner chose one.
    pub domain_id: Option<Uuid>,
    pub domain: Option<String>,
    /// That domain still leads to this server.
    pub reached: bool,
}

/// A domain of the instance kept for pages.
#[derive(Debug, Clone, Serialize, sqlx::FromRow, ToSchema)]
pub struct PageDomain {
    pub id: Uuid,
    pub domain: String,
    /// It leads to this server.
    pub reached: bool,
    /// The page of the caller that is there.
    pub page_id: Option<Uuid>,
    /// A page is there, the caller's or somebody else's: a domain opens one.
    pub taken: bool,
}

/// How a page is put on the web.
#[derive(Debug, Clone, Default)]
pub struct Put {
    pub follows: bool,
    pub locked: bool,
    /// A new password; without it, the one it has already.
    pub password: Option<String>,
    pub listed: bool,
    pub expires_at: Option<OffsetDateTime>,
    /// A domain kept for pages that opens this one.
    pub domain_id: Option<Uuid>,
}

/// A widget as visitors see it.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[schema(as = PublicPageTile)]
pub struct ShownTile {
    pub id: Uuid,
    pub kind: String,
    pub title: Option<String>,
    pub colour: Option<String>,
    /// What it says: `text`, `zone`, `links`, `day`, `minutes`, `place` with `lat` and `lon`; of a picture `file_id` and `version`,
    /// of a table or its chart `table`; of a timeline `steps`.
    #[schema(value_type = Object)]
    pub config: Value,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

/// What visitors see.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[schema(as = PublicPageShown)]
pub struct Shown {
    pub name: String,
    pub icon: Option<String>,
    pub colour: Option<String>,
    /// What is behind it; its address comes with the page.
    #[serde(default)]
    pub picture: Option<Picture>,
    pub tiles: Vec<ShownTile>,
    /// What the texts and the formulas of these widgets name (ADR-0285), by name. Visitors do not change them.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub values: BTreeMap<String, ShownValue>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[schema(as = PublicPageValue)]
pub struct ShownValue {
    pub kind: values::Kind,
    pub label: String,
    #[schema(value_type = Option<Object>)]
    pub value: Option<Value>,
    pub shape: values::Shape,
}

#[derive(Debug, Clone)]
pub enum Opened {
    /// It asks for its password first, and says nothing else.
    Locked,
    Page {
        shown: Box<Shown>,
        copied_at: OffsetDateTime,
        /// Opens it again without the password, as long as it is the same.
        pass: Option<String>,
    },
}

/// Whether visitors may see widgets of this kind.
pub fn shows(id: &str) -> bool {
    kind(id).is_some_and(|k| k.public)
}

/// The widgets of a page visitors would see, and those that stay out of it.
pub fn sorted(page: &Page) -> (Vec<&Tile>, Vec<&Tile>) {
    page.tiles
        .iter()
        .partition(|t| shows(&t.kind) && !(t.kind == "timeline" && timeline::theirs(&t.config)))
}

/// What visitors are told of a column: how its cells are written, never the formula nor the table behind them.
fn column(f: &Field) -> Value {
    let Options {
        choices,
        currency,
        decimals,
        unit,
        ..
    } = f.options.clone();
    let options = Options {
        choices,
        currency,
        decimals,
        unit,
        ..Options::default()
    };
    json!({ "key": f.key, "name": f.name, "kind": f.kind, "options": options })
}

/// What is on the page of a table: its columns on screen with their rows and the names these need, or what its chart counts.
/// `drawn`: the chart of a widget, whatever the view is.
async fn table(
    tx: &mut Tx,
    config: &Value,
    worth: &[values::Value],
    drawn: bool,
) -> Result<Option<Value>, Error> {
    let id = |key: &str| {
        config
            .get(key)
            .and_then(Value::as_str)
            .and_then(|t| Uuid::parse_str(t).ok())
    };
    let Some(table) = id("table_id") else {
        return Ok(None);
    };
    let detail = bragnan_tables::detail(tx, table).await?;
    let view = id("view_id").and_then(|view| detail.views.iter().find(|v| v.id == view));
    let mut looks = view.map(|v| v.config.clone()).unwrap_or_default();
    if drawn {
        looks = chart::drawn(looks, config);
    }
    // Without what they are compared with, visitors would see every row.
    let Some(more) = values::conditions(config, worth) else {
        return Ok(None);
    };
    looks.filter.also = more;
    let mut kept = Map::from_iter([("name".to_owned(), json!(detail.table.name))]);
    if drawn || view.is_some_and(|v| v.kind == ViewKind::Chart) {
        let chart::Columns {
            by,
            split,
            measure,
            across,
        } = chart::columns(&detail.fields, &looks);
        if by.is_none() && across.is_none() {
            return Ok(None);
        }
        let key = |f: Option<&Field>| f.map(|f| f.key.clone());
        let req = SummaryRequest {
            filter: looks.filter,
            group_by: key(by),
            period: Some(looks.period.unwrap_or(Period::Month)),
            split_by: key(split),
            points: across
                .zip(measure.as_ref())
                .map(|(across, (up, _))| [across.key.clone(), up.key.clone()]),
            measures: measure.iter().map(|(_, m)| m.clone()).collect(),
        };
        let summary = bragnan_tables::query::summary(tx, table, &req).await?;
        let mut fields: Vec<&Field> = vec![];
        for f in [by, split, across, measure.as_ref().map(|(f, _)| *f)]
            .into_iter()
            .flatten()
        {
            if fields.iter().all(|there| there.key != f.key) {
                fields.push(f);
            }
        }
        kept.insert(
            "fields".into(),
            json!(fields.into_iter().map(column).collect::<Vec<_>>()),
        );
        kept.insert("summary".into(), json!(summary));
        kept.insert(
            "chart".into(),
            json!({
                "chart": looks.chart,
                "group_by": req.group_by,
                "period": req.period,
                "split_by": req.split_by,
                "against": key(across),
                "measure": measure.map(|(_, m)| m),
            }),
        );
        return Ok(Some(Value::Object(kept)));
    }
    let part = table_part();
    let fields: Vec<&Field> = detail
        .fields
        .iter()
        .filter(|f| !looks.hidden.contains(&f.key))
        .take(part.columns)
        .collect();
    let query = Query {
        filter: looks.filter,
        sort: looks.sort,
        limit: Some(part.rows),
        offset: 0,
    };
    let Rows { rows, total, labels } = bragnan_tables::query::find_rows(tx, table, &query).await?;
    // A column that is not on the page does not leave the server, and neither does who wrote a row.
    let rows: Vec<Value> = rows
        .iter()
        .map(|r| {
            let cells: Map<String, Value> = fields
                .iter()
                .filter_map(|f| Some((f.key.clone(), r.cells.get(&f.key)?.clone())))
                .collect();
            Value::Object(cells)
        })
        .collect();
    let named: Map<String, Value> = labels
        .into_iter()
        .filter(|(id, _)| {
            let id = id.to_string();
            rows.iter().any(|r| names(r, &id))
        })
        .map(|(id, name)| (id.to_string(), json!(name)))
        .collect();
    kept.insert(
        "fields".into(),
        json!(fields.into_iter().map(column).collect::<Vec<_>>()),
    );
    kept.insert("rows".into(), json!(rows));
    kept.insert("total".into(), json!(total));
    kept.insert("labels".into(), json!(named));
    Ok(Some(Value::Object(kept)))
}

fn names(cells: &Value, id: &str) -> bool {
    match cells {
        Value::String(said) => said == id,
        Value::Array(all) => all.iter().any(|v| names(v, id)),
        Value::Object(all) => all.values().any(|v| names(v, id)),
        _ => false,
    }
}

/// The page as visitors see it, read in the scope of its owner.
async fn copy(tx: &mut Tx, page: &Page, words: &Words, locale: &str) -> Result<Shown, Error> {
    let mut tiles = Vec::new();
    let worth = values::on_page(tx, page.id).await?;
    let mut named = BTreeSet::new();
    for tile in sorted(page).0 {
        let mut config = tile.config.as_object().cloned().unwrap_or_default();
        match tile.kind.as_str() {
            "answer" => {
                // The request it came from is the person's; what its views read from their services too.
                config.remove("run_id");
                let text = config.get("text").and_then(Value::as_str).unwrap_or_default();
                let text = bragnan_views::for_visitors(text, |_| None, words, locale);
                config.insert("text".into(), json!(text));
            }
            "table" | "chart" => {
                let table = match table(tx, &tile.config, &worth, tile.kind == "chart").await {
                    Ok(Some(table)) => table,
                    Ok(None) => continue,
                    // The table is gone, or its view filters by a column that is: nothing is shown, rather than everything.
                    Err(e) if matches!(e.kind, ErrorKind::NotFound | ErrorKind::Validation) => continue,
                    Err(e) => return Err(e),
                };
                config = Map::from_iter([("table".to_owned(), table)]);
            }
            "image" => {
                let id = config
                    .get("file_id")
                    .and_then(Value::as_str)
                    .and_then(|t| Uuid::parse_str(t).ok());
                let version: Option<i32> = sqlx::query_scalar(
                    "SELECT current_version FROM files
                     WHERE id = $1 AND deleted_at IS NULL AND scan_status NOT IN ('infected', 'pending') AND mime LIKE 'image/%'",
                )
                .bind(id)
                .fetch_optional(&mut **tx)
                .await
                .map_err(db_err)?;
                let Some(version) = version else { continue };
                config.insert("version".into(), json!(version));
            }
            // Only what is ticked, never by whom.
            "checklist" => {
                let done: BTreeSet<&str> = tile.marks.iter().map(|m| m.item.as_str()).collect();
                config.insert("done".into(), json!(done));
            }
            // Where each visitor is does not concern the page.
            "map" => {
                config.remove("me");
                if config.is_empty() || (config.len() == 1 && config.contains_key("way")) {
                    continue;
                }
            }
            // The rows of its table are steps like the others: visitors are told nothing of the table.
            "timeline" => {
                if !timeline::settle(tx, &mut config, &worth).await? {
                    continue;
                }
            }
            // Visitors are given the place, the day and the amount themselves; without one, there is nothing to show.
            "weather" | "countdown" | "currencies" => {
                if !values::settle(&mut config, &worth) {
                    continue;
                }
            }
            _ => {}
        }
        named.extend(values::said_by(tile.title.as_deref(), &config));
        tiles.push(ShownTile {
            id: tile.id,
            kind: tile.kind.clone(),
            title: tile.title.clone(),
            colour: tile.colour.clone(),
            config: Value::Object(config),
            x: tile.x,
            y: tile.y,
            w: tile.w,
            h: tile.h,
        });
    }
    Ok(Shown {
        name: page.name.clone(),
        icon: page.icon.clone(),
        colour: page.colour.clone(),
        picture: page.picture.clone().filter(|p| !p.gone),
        tiles,
        values: worth
            .into_iter()
            .filter(|v| named.contains(&v.name))
            .map(|v| {
                let shown = ShownValue {
                    kind: v.kind,
                    label: v.label,
                    value: v.value,
                    shape: v.shape,
                };
                (v.name, shown)
            })
            .collect(),
    })
}

const COLUMNS: &str =
    "w.page_id, w.slug, p.name, w.follows, w.password_hash IS NOT NULL AS locked, w.listed, w.expires_at,
    w.opened, NOT w.follows AND p.updated_at > w.copied_at AS outdated, w.created_at, w.updated_at,
    w.domain_id, d.domain, coalesce(d.reached, false) AS reached";
const FROM: &str =
    "public_pages w JOIN pages p ON p.id = w.page_id LEFT JOIN app_page_domains() d ON d.id = w.domain_id";

/// Puts a page on the web, or what it is now in the place of what it was. Its address stays the same.
pub async fn put(db: &Db, scope: Scope, page: Uuid, how: Put, words: &Words) -> Result<Public, Error> {
    let now = OffsetDateTime::now_utc();
    if how
        .expires_at
        .is_some_and(|at| at <= now || at > now + Duration::days(MAX_DAYS))
    {
        return Err(Error::field("expires_at", "out_of_range"));
    }
    if how.listed && how.locked {
        return Err(Error::field("listed", "with_password"));
    }
    let mut tx = db.scoped(scope).await?;
    owned(&mut tx, page).await?;
    if let Some(wanted) = how.domain_id {
        let known = domains(&mut tx).await?;
        match known.iter().find(|d| d.id == wanted) {
            None => return Err(Error::field("domain_id", "invalid")),
            Some(d) if d.taken && d.page_id != Some(page) => {
                return Err(Error::field("domain_id", "domain_taken"));
            }
            Some(_) => {}
        }
    }
    let before: Option<Option<String>> =
        sqlx::query_scalar("SELECT password_hash FROM public_pages WHERE page_id = $1")
            .bind(page)
            .fetch_optional(&mut *tx)
            .await
            .map_err(db_err)?;
    let there: i64 = sqlx::query_scalar("SELECT count(*) FROM public_pages")
        .fetch_one(&mut *tx)
        .await
        .map_err(db_err)?;
    // Hashing takes a while: no transaction waits for it.
    tx.commit().await.map_err(db_err)?;
    if before.is_none() && there >= MOST {
        return Err(refused("too_many", "Take a page off the web first."));
    }
    let hash = public_address::locked(how.locked, how.password, before.flatten()).await?;
    let mut tx = db.scoped(scope).await?;
    let locale: String = sqlx::query_scalar("SELECT locale FROM users WHERE id = app_user()")
        .fetch_one(&mut *tx)
        .await
        .map_err(db_err)?;
    let now_shown = crate::get(&mut tx, page).await?;
    let shown = copy(&mut tx, &now_shown, words, &locale).await?;
    if shown.tiles.is_empty() {
        return Err(refused(
            "nothing",
            "Nothing on this page can be shown to visitors.",
        ));
    }
    sqlx::query(
        "INSERT INTO public_pages (page_id, tenant_id, user_id, slug, locale, shown, follows, password_hash, expires_at, listed,
                                   domain_id)
         VALUES ($1, app_tenant(), app_user(), $2, $3, $4, $5, $6, $7, $8, $9)
         ON CONFLICT (page_id) DO UPDATE
            SET locale = EXCLUDED.locale, shown = EXCLUDED.shown, follows = EXCLUDED.follows,
                password_hash = EXCLUDED.password_hash, expires_at = EXCLUDED.expires_at, listed = EXCLUDED.listed,
                domain_id = EXCLUDED.domain_id,
                copied_at = now(), updated_at = now()",
    )
    .bind(page)
    .bind(public_address::slug(&now_shown.name)?)
    .bind(&locale)
    .bind(Json(&shown))
    .bind(how.follows)
    .bind(hash)
    .bind(how.expires_at)
    .bind(how.listed)
    .bind(how.domain_id)
    .execute(&mut *tx)
    .await
    .map_err(|e| match e.as_database_error() {
        // Another page went there meanwhile.
        Some(d) if d.constraint() == Some("public_pages_domain_id_key") => Error::field("domain_id", "domain_taken"),
        _ => db_err(e),
    })?;
    // The picture of the copy before is no longer seen.
    crate::picture::tidy(&mut tx, page).await?;
    let public = one(&mut tx, page).await?.ok_or_else(Error::not_found)?;
    tx.commit().await.map_err(db_err)?;
    Ok(public)
}

fn refused(code: &'static str, message: &'static str) -> Error {
    Error {
        fields: vec![FieldError {
            field: "page".into(),
            code: code.into(),
        }],
        ..Error::new(ErrorKind::Conflict, message)
    }
}

/// One page of the caller, when it is on the web.
pub async fn one(tx: &mut Tx, page: Uuid) -> Result<Option<Public>, Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM {FROM} WHERE w.page_id = $1"
    )))
    .bind(page)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)
}

/// Whether what is put on a page is seen by others at once: it is somebody else's, it is shared, or visitors of the web follow it.
pub async fn seen_by_others(tx: &mut Tx, page: &Page) -> Result<bool, Error> {
    if page.access != "own" || page.shared {
        return Ok(true);
    }
    Ok(page.on_the_web && one(tx, page.id).await?.is_some_and(|p| p.follows))
}

/// The pages of the caller on the web, the latest first.
pub async fn list(tx: &mut Tx) -> Result<Vec<Public>, Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM {FROM} ORDER BY w.created_at DESC"
    )))
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

/// The domains of the instance kept for pages, by name.
pub async fn domains(tx: &mut Tx) -> Result<Vec<PageDomain>, Error> {
    sqlx::query_as("SELECT id, domain, reached, page_id, taken FROM app_page_domains() ORDER BY domain")
        .fetch_all(&mut **tx)
        .await
        .map_err(db_err)
}

/// Takes a page off the web: its address opens nothing any more, and the copy is gone.
pub async fn remove(tx: &mut Tx, page: Uuid) -> Result<(), Error> {
    let gone = sqlx::query("DELETE FROM public_pages WHERE page_id = $1")
        .bind(page)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    if gone.rows_affected() == 0 {
        return Err(Error::not_found());
    }
    crate::picture::tidy(tx, page).await
}

/// A page somebody asks for.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Found {
    page_id: Uuid,
    tenant_id: Uuid,
    user_id: Uuid,
    locale: String,
    shown: Json<Shown>,
    copied_at: OffsetDateTime,
    follows: bool,
    password_hash: Option<String>,
    listed: bool,
}

/// The page at an address, to anyone. An unknown one, one taken off, one whose day has passed and one whose owner may no longer
/// share this way all answer "not found".
pub async fn find(db: &Db, slug: &str) -> Result<Found, Error> {
    if slug.len() > MAX_SLUG {
        return Err(Error::not_found());
    }
    sqlx::query_as(
        "SELECT w.page_id, w.tenant_id, w.user_id, w.locale, w.shown, w.copied_at, w.follows, w.password_hash, w.listed
         FROM public_pages w
         JOIN users u ON u.id = w.user_id
         JOIN roles r ON r.id = u.role_id
         WHERE w.slug = $1 AND (w.expires_at IS NULL OR w.expires_at > now()) AND u.disabled_at IS NULL
           AND 'share_links' = ANY (r.capabilities)",
    )
    .bind(slug)
    .fetch_optional(db.system())
    .await
    .map_err(db_err)?
    .ok_or_else(Error::not_found)
}

/// What the address of the page a domain opens ends with, for as long as anyone may open that page.
pub async fn at_domain(db: &Db, domain: &str) -> Result<Option<String>, Error> {
    let slug: Option<String> = sqlx::query_scalar(
        "SELECT w.slug FROM public_pages w JOIN instance_domains d ON d.id = w.domain_id
         WHERE d.domain = $1 AND d.for_pages",
    )
    .bind(domain)
    .fetch_optional(db.system())
    .await
    .map_err(db_err)?;
    let Some(slug) = slug else { return Ok(None) };
    match find(db, &slug).await {
        Ok(_) => Ok(Some(slug)),
        Err(e) if e.kind == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

impl Found {
    /// The language it is written in.
    pub fn locale(&self) -> &str {
        &self.locale
    }

    /// Search engines may list it.
    pub fn listed(&self) -> bool {
        self.listed
    }

    /// Its name, for who has not opened it: nothing when it asks for a password.
    pub fn name(&self) -> Option<&str> {
        self.password_hash.is_none().then_some(self.shown.0.name.as_str())
    }

    /// Whether a password is tried: it costs the server something, and is counted.
    pub fn tries(&self, key: &Key) -> bool {
        self.password_hash.is_some() && key.password.is_some()
    }

    /// What the visitor sees.
    pub async fn open(self, db: &Db, key: Key, words: &Words) -> Result<Opened, Error> {
        let Some(pass) =
            public_address::opens(self.page_id, self.password_hash.as_deref(), key, "public-page").await?
        else {
            return Ok(Opened::Locked);
        };
        sqlx::query("UPDATE public_pages SET opened = opened + 1 WHERE page_id = $1")
            .bind(self.page_id)
            .execute(db.system())
            .await
            .map_err(db_err)?;
        let (shown, copied_at) = if self.follows {
            self.followed(db, words).await?
        } else {
            (self.shown.0, self.copied_at)
        };
        Ok(Opened::Page {
            shown: Box::new(shown),
            copied_at,
            pass,
        })
    }

    /// The copy made again, when it is time and nobody else is doing it; otherwise the one there is.
    async fn followed(self, db: &Db, words: &Words) -> Result<(Shown, OffsetDateTime), Error> {
        let mine: Option<OffsetDateTime> = sqlx::query_scalar(
            "UPDATE public_pages SET copied_at = now() WHERE page_id = $1 AND copied_at < $2 RETURNING copied_at",
        )
        .bind(self.page_id)
        .bind(OffsetDateTime::now_utc() - FOLLOWS_EVERY)
        .fetch_optional(db.system())
        .await
        .map_err(db_err)?;
        let Some(at) = mine else {
            return Ok((self.shown.0, self.copied_at));
        };
        let scope = Scope {
            tenant_id: self.tenant_id,
            user_id: self.user_id,
        };
        let mut tx = db.scoped(scope).await?;
        let page = crate::get(&mut tx, self.page_id).await?;
        let shown = copy(&mut tx, &page, words, &self.locale).await?;
        sqlx::query("UPDATE public_pages SET shown = $2 WHERE page_id = $1")
            .bind(self.page_id)
            .bind(Json(&shown))
            .execute(&mut *tx)
            .await
            .map_err(db_err)?;
        crate::picture::tidy(&mut tx, self.page_id).await?;
        tx.commit().await.map_err(db_err)?;
        Ok((shown, at))
    }
}

/// Deletes the copies whose day has passed.
pub async fn sweep(db: &Db) -> Result<u64, Error> {
    Ok(sqlx::query("DELETE FROM public_pages WHERE expires_at < now()")
        .execute(db.system())
        .await
        .map_err(db_err)?
        .rows_affected())
}
