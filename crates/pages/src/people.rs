//! Who takes turns (ADR-0308): names written by hand, accounts chosen one by one (`user`), and everyone of a group (`with`:
//! whoever can open the page, or a shared space). A group is followed as it is now: whoever comes is added after the others,
//! whoever leaves is taken off, and the turn stays that of the same person. Those who have an account are told of their turn.
//! Somebody chosen by name whose account is closed, or out of reach, is `gone`: their line stays, and they take no turn until
//! they are back.

use bragnan_core::error::Error;
use bragnan_core::turns::{Order, Rhythm};
use bragnan_db::{Tx, db_err, sqlx};
use bragnan_identity::avatar;
use bragnan_notify::text::{fill, texts};
use bragnan_notify::{New, Priority, notify_system};
use bragnan_queue::{NewJob, Queue};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use sqlx::PgPool;
use time::{Date, OffsetDateTime};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::turns::{MAX_PEOPLE, stays};
use crate::{Page, Tile, get, tiles};

/// The job that keeps the groups as they are and tells people of their turns: every quarter of an hour, and at once for one widget
/// after a press.
pub const JOB_KIND: &str = "pages.turns";
/// Everyone who can open the page.
const PAGE: &str = "page";
/// The hour, where somebody lives, from which they are told of a turn that begins that day.
const FROM_HOUR: u8 = 8;
/// Groups of one widget.
const MAX_WITH: usize = 10;

#[derive(Debug, Clone, sqlx::FromRow)]
struct Found {
    user_id: Uuid,
    name: String,
    grouped: bool,
}

/// What shows somebody: their picture, else a drawn avatar, else their initials (neither set).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[schema(as = PersonLook)]
pub struct Look {
    pub drawn: Option<String>,
    pub picture_url: Option<String>,
}

/// Somebody who can take turns, or who does.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct PagePerson {
    pub user: Uuid,
    pub name: String,
    pub avatar: Look,
}

/// How they look to the caller, who sees the picture of those they share a space with, and the initials of the others.
async fn looks(tx: &mut Tx, people: Vec<(Uuid, String)>) -> Result<Vec<PagePerson>, Error> {
    let ids: Vec<Uuid> = people.iter().map(|(user, _)| *user).collect();
    let mut seen = avatar::of_users(tx, &ids).await?;
    Ok(people
        .into_iter()
        .map(|(user, name)| PagePerson {
            user,
            name,
            avatar: seen.remove(&user).map_or_else(Look::default, |a| Look {
                drawn: a.drawn,
                picture_url: a.picture_url,
            }),
        })
        .collect())
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct PageSpacePeople {
    pub id: Uuid,
    pub name: String,
    pub people: Vec<PagePerson>,
}

/// Whom a widget of turns can name: those who can open the page, and those of the shared spaces of its owner that the caller is in.
#[derive(Debug, Clone, Default, Serialize, ToSchema)]
pub struct PagePeople {
    pub page: Vec<PagePerson>,
    pub spaces: Vec<PageSpacePeople>,
}

/// As many of each group as can take part, whose name holds `query`. Nobody for who only sees the page.
pub async fn offered(tx: &mut Tx, page: Uuid, query: &str) -> Result<PagePeople, Error> {
    let rows: Vec<(Option<Uuid>, Option<String>, Uuid, String)> =
        sqlx::query_as("SELECT * FROM app_page_people($1, $2, $3)")
            .bind(page)
            .bind(query.trim())
            .bind(i32::try_from(MAX_PEOPLE).unwrap_or(i32::MAX))
            .fetch_all(&mut **tx)
            .await
            .map_err(db_err)?;
    let mut all = PagePeople::default();
    let people = looks(
        tx,
        rows.iter()
            .map(|(.., user, name)| (*user, name.clone()))
            .collect(),
    )
    .await?;
    for ((space, called, ..), one) in rows.into_iter().zip(people) {
        let Some(id) = space else {
            all.page.push(one);
            continue;
        };
        match all.spaces.iter_mut().find(|s| s.id == id) {
            Some(s) => s.people.push(one),
            None => all.spaces.push(PageSpacePeople {
                id,
                name: called.unwrap_or_default(),
                people: vec![one],
            }),
        }
    }
    Ok(all)
}

fn user_of(item: &Value) -> Option<Uuid> {
    item["user"].as_str().and_then(|u| Uuid::parse_str(u).ok())
}

/// The name of the line of an account: always the same, so that it is known before it is kept (`packages/client/src/turns.ts`).
fn line_id(user: Uuid) -> String {
    user.simple().to_string()[20..].to_owned()
}

fn groups(config: &Value) -> Vec<String> {
    config["with"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|w| w.as_str().map(str::to_owned))
        .collect()
}

fn accounts(config: &Value) -> Vec<Uuid> {
    config["items"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(user_of)
        .collect()
}

/// The line `item` of a widget.
fn line<'a>(config: &'a Value, item: &str) -> Option<&'a Value> {
    config["items"].as_array()?.iter().find(|i| i["id"] == item)
}

/// The lines with what `found` says of the accounts: their names of today, those a group brings, without those it no longer has.
/// Somebody who was chosen by name and whose account is closed or out of reach stays, and is `gone` until they are back.
fn joined(config: &Value, found: &[Found]) -> Value {
    let mut kept: Vec<Value> = Vec::new();
    for item in config["items"].as_array().into_iter().flatten() {
        let Some(user) = user_of(item) else {
            kept.push(item.clone());
            continue;
        };
        let by_group = item["group"] == true;
        match found.iter().find(|f| f.user_id == user) {
            Some(f) if !by_group || f.grouped => {
                let mut line = json!({ "id": item["id"], "text": f.name, "user": user });
                if by_group {
                    line["group"] = json!(true);
                }
                kept.push(line);
            }
            _ if by_group => {}
            _ => kept.push(json!({ "id": item["id"], "text": item["text"], "user": user, "gone": true })),
        }
    }
    for f in found.iter().filter(|f| f.grouped) {
        if kept.len() >= MAX_PEOPLE {
            break;
        }
        if !kept.iter().any(|k| user_of(k) == Some(f.user_id)) {
            kept.push(json!({ "id": line_id(f.user_id), "text": f.name, "user": f.user_id, "group": true }));
        }
    }
    // Everyone is gone: the last ones stay, without a turn, and the widget says that nobody takes part any more.
    if kept.is_empty() {
        kept = config["items"].as_array().cloned().unwrap_or_default();
        for line in &mut kept {
            line["gone"] = json!(true);
        }
    }
    let mut now = config.clone();
    now["items"] = Value::Array(kept);
    now
}

/// The widget as it is now; nothing when it is already so.
fn followed(config: &Value, found: &[Found], today: Date) -> Option<Value> {
    let mut now = joined(config, found);
    stays(config, &mut now, today);
    (now != *config).then_some(now)
}

async fn found(tx: &mut Tx, page: Uuid, with: &[String], users: &[Uuid]) -> Result<Vec<Found>, Error> {
    sqlx::query_as("SELECT * FROM app_turn_people($1, $2, $3)")
        .bind(page)
        .bind(with)
        .bind(users)
        .fetch_all(&mut **tx)
        .await
        .map_err(db_err)
}

/// The widgets of turns that have accounts are shown with those who take part now.
pub(crate) async fn live(tx: &mut Tx, page: Uuid, all: &mut [Tile]) -> Result<(), Error> {
    for tile in all.iter_mut().filter(|t| t.kind == "turns") {
        let (with, users) = (groups(&tile.config), accounts(&tile.config));
        if with.is_empty() && users.is_empty() {
            continue;
        }
        let found = found(tx, page, &with, &users).await?;
        let today = crate::today(tx).await?;
        if let Some(now) = followed(&tile.config, &found, today) {
            tile.config = now;
        }
        let (me, muted): (Uuid, bool) = sqlx::query_as(
            "SELECT app_user(), coalesce((SELECT n.muted FROM page_turn_notices n
                                           WHERE n.tile_id = $1 AND n.user_id = app_user()), false)",
        )
        .bind(tile.id)
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)?;
        let there: Vec<(Uuid, String)> = tile.config["items"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|i| i["gone"] != true)
            .filter_map(|i| Some((user_of(i)?, i["text"].as_str()?.to_owned())))
            .collect();
        tile.told = there.iter().any(|(user, _)| *user == me).then_some(!muted);
        tile.faces = looks(tx, there).await?;
    }
    Ok(())
}

/// What was said of the people, made sure of: the groups are those that can be chosen, and each account is one the caller finds or
/// that was there already. `@Kim` in words is the account with that name.
pub(crate) async fn resolved(
    tx: &mut Tx,
    page: Uuid,
    was: Option<&Value>,
    given: &Value,
) -> Result<Value, Error> {
    let mut given: Map<String, Value> = given.as_object().cloned().unwrap_or_default();
    let list = |key: &str| -> Vec<Value> {
        given
            .get(key)
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
    };
    let (said, mut lines) = (list("with"), list("items"));
    // A line said again by its name alone is still the same account.
    if let Some(was) = was {
        for l in lines.iter_mut().filter(|l| l.is_object() && user_of(l).is_none()) {
            let same = l["id"]
                .as_str()
                .and_then(|id| line(was, id))
                .filter(|w| user_of(w).is_some());
            if let Some(w) = same {
                *l = w.clone();
            }
        }
    }
    let named = |l: &Value| {
        l.as_str()
            .or_else(|| l["text"].as_str())
            .and_then(|t| t.trim().strip_prefix('@'))
            .map(|n| n.trim().to_owned())
    };
    if said.is_empty() && !lines.iter().any(|l| user_of(l).is_some() || named(l).is_some()) {
        given.remove("with");
        return Ok(Value::Object(given));
    }
    if said.len() > MAX_WITH {
        return Err(Error::field("with", "too_many"));
    }
    let before = was.map(groups).unwrap_or_default();
    let known = offered(tx, page, "").await?;
    let mut with: Vec<String> = Vec::new();
    for one in &said {
        let one = one.as_str().unwrap_or_default().trim();
        let group = if one == PAGE || before.iter().any(|b| b == one) {
            one.to_owned()
        } else {
            let called = one.to_lowercase();
            let mut spaces = known
                .spaces
                .iter()
                .filter(|s| s.id.to_string() == called || s.name.to_lowercase() == called);
            match (spaces.next(), spaces.next()) {
                (Some(s), None) => s.id.to_string(),
                _ => return Err(Error::field("with", "invalid")),
            }
        };
        if !with.contains(&group) {
            with.push(group);
        }
    }
    let there = was.map(accounts).unwrap_or_default();
    let mut seen: Vec<Uuid> = Vec::new();
    for line in &mut lines {
        let user = if let Some(user) = user_of(line) {
            user
        } else if let Some(name) = named(line) {
            one_called(tx, page, &name).await?
        } else {
            continue;
        };
        if !there.contains(&user) && !reached(tx, page, user).await? {
            return Err(Error::field("items", "unknown"));
        }
        let mut kept =
            json!({ "id": line_id(user), "text": line["text"].as_str().unwrap_or("@"), "user": user });
        if line["group"] == true {
            kept["group"] = json!(true);
        }
        // Somebody said twice has one line.
        *line = if seen.contains(&user) { Value::Null } else { kept };
        seen.push(user);
    }
    lines.retain(|l| !l.is_null());
    if lines.len() > MAX_PEOPLE {
        return Err(Error::field("items", "too_many"));
    }
    let found = found(tx, page, &with, &seen).await?;
    let whole = joined(&json!({ "items": lines }), &found);
    given.insert("items".into(), whole["items"].clone());
    if with.is_empty() {
        given.remove("with");
    } else {
        given.insert("with".into(), json!(with));
    }
    Ok(Value::Object(given))
}

/// The only account with this name among those the caller can choose.
async fn one_called(tx: &mut Tx, page: Uuid, name: &str) -> Result<Uuid, Error> {
    let known = offered(tx, page, name).await?;
    let mut all: Vec<Uuid> = known
        .page
        .iter()
        .chain(known.spaces.iter().flat_map(|s| &s.people))
        .filter(|p| p.name.to_lowercase() == name.to_lowercase())
        .map(|p| p.user)
        .collect();
    all.sort_unstable();
    all.dedup();
    match all[..] {
        [one] => Ok(one),
        [] => Err(Error::field("items", "unknown")),
        _ => Err(Error::field("items", "several")),
    }
}

/// Whether the caller can choose them: somebody of the page, or of a space that the caller is in too.
async fn reached(tx: &mut Tx, page: Uuid, user: Uuid) -> Result<bool, Error> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM app_turn_people($1, ARRAY['page'], ARRAY[$2]) t
                         WHERE t.user_id = $2 AND (t.grouped OR EXISTS (SELECT 1 FROM memberships m
                               WHERE m.user_id = $2 AND m.workspace_id = ANY (app_workspaces()))))",
    )
    .bind(page)
    .bind(user)
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)
}

/// What one turn is called, to tell of it once: its first day, or how many were done before.
fn turn_key(order: &Order, n: i64) -> String {
    match order.starts(n) {
        Some(day) => day.to_string(),
        None => format!("{}-{n}", order.turn.from),
    }
}

/// Somebody changed the widget or pressed on it: who has the turn now is told, except whoever did it, who knows.
pub(crate) async fn changed(tx: &mut Tx, tile: Uuid, config: &Value) -> Result<(), Error> {
    if accounts(config).is_empty() {
        return Ok(());
    }
    let today = crate::today(tx).await?;
    let Some(order) = Order::read(config) else {
        return Ok(());
    };
    let n = order.now(today);
    let (me, tenant): (Uuid, Uuid) = sqlx::query_as("SELECT app_user(), app_tenant()")
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)?;
    if line(config, order.who(n)).and_then(user_of) == Some(me) {
        sqlx::query(
            "INSERT INTO page_turn_notices (tile_id, user_id, tenant_id, told)
             VALUES ($1, app_user(), app_tenant(), $2)
             ON CONFLICT (tile_id, user_id) DO UPDATE SET told = excluded.told",
        )
        .bind(tile)
        .bind(turn_key(&order, n))
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    }
    let job = NewJob::new("default", JOB_KIND, json!({ "tile": tile }))
        .tenant(tenant)
        .max_attempts(3);
    Queue::enqueue_in(tx, job).await?;
    Ok(())
}

/// The caller wants to be told of their turns of this widget, or no longer.
pub async fn tell_me(tx: &mut Tx, page: Uuid, id: Uuid, on: bool) -> Result<Page, Error> {
    let there = tiles(tx, page).await?;
    if !there.iter().any(|t| t.id == id && t.told.is_some()) {
        return Err(Error::not_found());
    }
    sqlx::query(
        "INSERT INTO page_turn_notices (tile_id, user_id, tenant_id, muted)
         VALUES ($1, app_user(), app_tenant(), $2)
         ON CONFLICT (tile_id, user_id) DO UPDATE SET muted = excluded.muted",
    )
    .bind(id)
    .bind(!on)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    get(tx, page).await
}

#[derive(sqlx::FromRow)]
struct Kept {
    id: Uuid,
    page_id: Uuid,
    page: String,
    config: Value,
    timezone: String,
}

/// Keeps the groups of every widget as they are now, or of one, and tells whoever has a turn that began. Gives how many were told.
pub async fn sweep(pool: &PgPool, now: OffsetDateTime, one: Option<Uuid>) -> Result<u64, Error> {
    let all: Vec<Uuid> = sqlx::query_scalar(
        "SELECT t.id FROM page_tiles t WHERE t.kind = 'turns' AND ($1::uuid IS NULL OR t.id = $1)
            AND (t.config ? 'with' OR jsonb_path_exists(t.config, '$.items[*].user')) ORDER BY t.id",
    )
    .bind(one)
    .fetch_all(pool)
    .await
    .map_err(db_err)?;
    let mut told = 0;
    for id in all {
        told += follow(pool, now, id, one.is_some()).await?;
    }
    Ok(told)
}

/// The day and the hour it is somewhere.
fn local(now: OffsetDateTime, zone: &str) -> Result<(Date, u8), Error> {
    let at = jiff::Timestamp::from_second(now.unix_timestamp()).map_err(Error::internal)?;
    let at = at.to_zoned_datetime(jiff::tz::TimeZone::get(zone).unwrap_or(jiff::tz::TimeZone::UTC));
    let day = bragnan_core::turns::day(&at.date().to_string()).unwrap_or(now.date());
    Ok((day, at.time().hour().unsigned_abs()))
}

/// `at_once`: somebody just pressed, so whoever has the turn is told whatever the hour; their quiet hours still hold.
async fn follow(pool: &PgPool, now: OffsetDateTime, id: Uuid, at_once: bool) -> Result<u64, Error> {
    let mut tx = pool.begin().await.map_err(db_err)?;
    // Held: a press at the same moment waits, and is not written over.
    let kept: Option<Kept> = sqlx::query_as(
        "SELECT t.id, t.page_id, p.name AS page, t.config, u.timezone
           FROM page_tiles t JOIN pages p ON p.id = t.page_id JOIN users u ON u.id = p.user_id
          WHERE t.id = $1 FOR UPDATE OF t",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(db_err)?;
    let Some(mut t) = kept else {
        return Ok(0);
    };
    let found: Vec<Found> = sqlx::query_as("SELECT * FROM page_turn_people($1, $2, $3)")
        .bind(t.page_id)
        .bind(groups(&t.config))
        .bind(accounts(&t.config))
        .fetch_all(&mut *tx)
        .await
        .map_err(db_err)?;
    let (day, _) = local(now, &t.timezone)?;
    if let Some(config) = followed(&t.config, &found, day) {
        sqlx::query("UPDATE page_tiles SET config = $2 WHERE id = $1")
            .bind(id)
            .bind(&config)
            .execute(&mut *tx)
            .await
            .map_err(db_err)?;
        t.config = config;
    }
    let sent = tell(&mut tx, now, &t, at_once).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(sent)
}

#[derive(sqlx::FromRow)]
struct Person {
    id: Uuid,
    timezone: String,
    locale: String,
    /// They can open the page; otherwise what they are told leads nowhere.
    opens: bool,
}

async fn tell(tx: &mut Tx, now: OffsetDateTime, t: &Kept, at_once: bool) -> Result<u64, Error> {
    let Some(order) = Order::read(&t.config) else {
        return Ok(0);
    };
    let people: Vec<Person> = sqlx::query_as(
        "SELECT u.id, u.timezone, u.locale,
                EXISTS (SELECT 1 FROM page_turn_people($2, ARRAY['page'], ARRAY[]::uuid[]) s WHERE s.user_id = u.id) AS opens
           FROM users u WHERE u.id = ANY ($1) AND u.disabled_at IS NULL",
    )
    .bind(accounts(&t.config))
    .bind(t.page_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    let mut told = 0;
    for p in people {
        // By the day it is where they live.
        let (today, hour) = local(now, &p.timezone)?;
        let n = order.now(today);
        let begun = order.starts(n).is_none_or(|d| d <= today);
        let theirs = line(&t.config, order.who(n)).and_then(user_of) == Some(p.id);
        let early = !at_once && order.every != Rhythm::Done && hour < FROM_HOUR;
        let key = turn_key(&order, n);
        if !theirs {
            // It was theirs, and they passed it: they are told if it comes back to them.
            sqlx::query(
                "UPDATE page_turn_notices SET told = NULL WHERE tile_id = $1 AND user_id = $2 AND told = $3",
            )
            .bind(t.id)
            .bind(p.id)
            .bind(&key)
            .execute(&mut **tx)
            .await
            .map_err(db_err)?;
        }
        if !theirs || !begun || early {
            continue;
        }
        // Once for each turn. Who does not want to know is told nothing, and nothing is made up for later.
        let wants: Option<bool> = sqlx::query_scalar(
            "INSERT INTO page_turn_notices AS k (tile_id, user_id, tenant_id, told)
             SELECT $1, u.id, u.tenant_id, $3 FROM users u WHERE u.id = $2
             ON CONFLICT (tile_id, user_id) DO UPDATE SET told = excluded.told
                WHERE k.told IS DISTINCT FROM excluded.told
             RETURNING NOT k.muted",
        )
        .bind(t.id)
        .bind(p.id)
        .bind(&key)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db_err)?;
        if wants != Some(true) {
            continue;
        }
        let words = texts(&p.locale);
        let duty = t.config["text"].as_str().unwrap_or_default();
        let after = Some(order.who(n + 1))
            .filter(|w| *w != order.who(n))
            .and_then(|w| line(&t.config, w)?["text"].as_str());
        let sent = notify_system(
            &mut **tx,
            New {
                user_id: p.id,
                kind: "turn.yours",
                title: fill(words.turn_yours, &[("duty", duty)]),
                body: Some(match after {
                    Some(name) => fill(words.turn_yours_after, &[("page", &t.page), ("name", name)]),
                    None => t.page.clone(),
                }),
                subject: if p.opens {
                    json!({ "kind": "page", "id": t.page_id })
                } else {
                    json!({})
                },
                priority: Priority::Normal,
                group_key: Some(format!("turn.yours:{}", t.id)),
                dedup_key: None,
            },
        )
        .await?;
        told += u64::from(sent.is_some());
    }
    Ok(told)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn found(all: &[(Uuid, &str, bool)]) -> Vec<Found> {
        all.iter()
            .map(|(user_id, name, grouped)| Found {
                user_id: *user_id,
                name: (*name).into(),
                grouped: *grouped,
            })
            .collect()
    }

    #[test]
    fn a_group_is_followed_and_the_turn_stays() {
        let [kim, sam, lee] = [1_u128, 2, 3].map(Uuid::from_u128);
        let was = json!({
            "text": "The bins", "every": "week", "each": 1, "with": ["page"],
            "turn": { "from": "2027-01-04", "first": line_id(kim) },
            "items": [
                { "id": line_id(kim), "text": "Kim", "user": kim, "group": true },
                { "id": line_id(sam), "text": "Sam", "user": sam },
                { "id": "gran", "text": "Gran" }
            ]
        });
        let today = bragnan_core::turns::day("2027-01-12").unwrap();
        let both = [(kim, "Kim", true), (sam, "Sam", false)];
        assert_eq!(followed(&was, &found(&both), today), None);
        // Somebody comes, and another one is called something else: it stays the turn of Sam.
        let three = [both[0], (sam, "Samuel", false), (lee, "Lee", true)];
        let now = followed(&was, &found(&three), today).unwrap();
        let names: Vec<&str> = now["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|i| i["text"].as_str().unwrap())
            .collect();
        assert_eq!(names, ["Kim", "Samuel", "Gran", "Lee"]);
        let order = Order::read(&now).unwrap();
        assert_eq!(order.who(order.now(today)), line_id(sam));
        // Whoever came with the group leaves with it; somebody chosen by name stays, and takes no turn until they are back.
        let now = followed(&was, &found(&[(lee, "Lee", true)]), today).unwrap();
        assert_eq!(
            now["items"][0],
            json!({ "id": line_id(sam), "text": "Sam", "user": sam, "gone": true })
        );
        let order = Order::read(&now).unwrap();
        assert_eq!(order.people, ["gran", &line_id(lee)]);
        assert_eq!(order.who(order.now(today)), "gran");
        let back = followed(&now, &found(&[(sam, "Sam", false), (lee, "Lee", true)]), today).unwrap();
        assert_eq!(
            back["items"][0],
            json!({ "id": line_id(sam), "text": "Sam", "user": sam })
        );
        let order = Order::read(&back).unwrap();
        assert_eq!(order.who(order.now(today)), "gran");
        // Nobody is left: nobody has the turn, until somebody is back.
        let mut alone = was.clone();
        alone["items"] = json!([was["items"][0]]);
        let nobody = followed(&alone, &[], today).unwrap();
        assert!(Order::read(&nobody).is_none());
        assert_eq!(followed(&nobody, &[], today), None);
        let back = followed(&nobody, &found(&[(kim, "Kim", true)]), today).unwrap();
        assert_eq!(back["items"], alone["items"]);
    }
}
