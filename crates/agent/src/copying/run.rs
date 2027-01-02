//! Follows a recipe: reads the pages of a service one after the other, and writes what they hold in the table.

use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

use bragnan_apis::http::Answer;
use bragnan_apis::store::{self, Connection};
use bragnan_apis::{Kind as ApiKind, Target};
use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{Db, Scope, Tx, db_err, sqlx, tries};
use bragnan_tables::guess::{self, DayOrder};
use bragnan_tables::import::{KINDS, Note};
use bragnan_tables::rows::{self, RowRequest, Saving};
use bragnan_tables::value::{Kind, MAX_LONG_TEXT};
use bragnan_tables::{Actor, Field};
use bragnan_ways_out::Tunnels;
use jiff::tz::TimeZone;
use serde_json::{Map, Value, json};
use time::OffsetDateTime;
use tokio::time::Instant;
use uuid::Uuid;

use super::recipe::{self, After, Column, Inside, Place, Recipe};
use super::{KIND, key, queue};
use crate::tools::apis::{Caller, MAX_ANSWER, Unsent};

/// Between two calls: a copy never asks a service for more than a person's own programs would.
const PAUSE: Duration = Duration::from_millis(350);
/// The same, once the service asked to slow down.
const SLOWEST: Duration = Duration::from_secs(5);
/// Waited for on the spot; longer, the job ends and another goes on later.
const SHORT_WAIT: u64 = 30;
/// Asked to wait this many times in a row for one page, on the spot.
const SHORT_WAITS: usize = 3;
/// A service that asks for more than this is not waited for.
const LONGEST_WAIT: u64 = 26 * 3600;
/// One job works this long; the next one goes on, so that others have their turn.
const SLICE: Duration = Duration::from_secs(4 * 60);
/// Rows written at once.
const BATCH: usize = 100;
/// The same when each takes a call of its own: less is read again after a cut.
const BATCH_INSIDE: usize = 10;
/// Pages read inside one thing.
const PAGES_INSIDE: usize = 20;
/// Read again from the start of the list this many times without anything new, when its place is not known there any more.
const MAX_RESTARTS: i32 = 2;
const MAX_NOTES: usize = 50;
const MAX_SAID: usize = 300;

/// What a copy needs of this server.
#[derive(Clone)]
pub struct Copier {
    pub envelope: bragnan_vault::Envelope,
    /// The private addresses an administrator allowed for APIs.
    pub private: Arc<Vec<String>>,
    pub tunnels: Option<Tunnels>,
}

/// Why a copy does not go on now.
#[derive(Debug, PartialEq, Eq)]
pub enum Trouble {
    /// It may go by itself.
    Later {
        code: &'static str,
        said: Option<String>,
        /// Not before, when the service says so.
        wait: Option<u64>,
    },
    /// Somebody has to do something.
    Stuck {
        code: &'static str,
        said: Option<String>,
    },
}

impl Trouble {
    pub fn later(code: &'static str, said: Option<String>) -> Self {
        Self::Later {
            code,
            said,
            wait: None,
        }
    }

    fn stuck(code: &'static str, said: Option<String>) -> Self {
        Self::Stuck { code, said }
    }
}

/// Either what is wrong with the service, or with this server.
#[derive(Debug)]
pub enum Cut {
    Trouble(Trouble),
    Error(Error),
}

impl From<Trouble> for Cut {
    fn from(t: Trouble) -> Self {
        Cut::Trouble(t)
    }
}

impl From<Error> for Cut {
    fn from(e: Error) -> Self {
        Cut::Error(e)
    }
}

/// Reads one service, never faster than it wants.
struct Reader<'a> {
    caller: Caller<'a>,
    connection: Connection,
    target: Target,
    pause: Duration,
}

/// What a service says of a refusal, in its own words.
fn said(answer: &Answer) -> Option<String> {
    let body: Option<Value> = serde_json::from_str(&answer.body).ok();
    let words = body
        .as_ref()
        .and_then(|b| {
            [
                "/message",
                "/error/message",
                "/error_description",
                "/errors/0/message",
                "/detail",
                "/error",
            ]
            .iter()
            .find_map(|p| b.pointer(p).and_then(Value::as_str))
        })
        .map(str::to_owned)
        .unwrap_or_else(|| format!("HTTP {}", answer.status));
    Some(words.chars().take(MAX_SAID).collect())
}

/// The seconds to wait, when an answer says that too much was asked.
fn too_much(answer: &Answer) -> Option<Option<u64>> {
    match answer.status {
        429 => Some(answer.retry_after),
        403 | 503 if answer.retry_after.is_some() => Some(answer.retry_after),
        _ => None,
    }
}

impl<'a> Reader<'a> {
    async fn new(x: &'a Copier, db: &'a Db, scope: Scope, connection: Uuid) -> Result<Reader<'a>, Cut> {
        let mut tx = db.scoped(scope).await?;
        let found = store::get(&mut tx, connection).await;
        tx.commit().await.map_err(db_err)?;
        let connection = match found {
            Ok(c) => c,
            Err(e) if e.kind == ErrorKind::NotFound => {
                return Err(Trouble::stuck("not_connected", None).into());
            }
            Err(e) => return Err(e.into()),
        };
        let caller = Caller {
            db,
            scope,
            envelope: &x.envelope,
            private: &x.private,
            tunnels: x.tunnels.as_ref(),
            most: MAX_ANSWER,
            for_the_home: false,
        };
        let target = caller.target(&connection).map_err(unsent)?;
        Ok(Reader {
            caller,
            connection,
            target,
            pause: PAUSE,
        })
    }

    async fn read(&mut self, call: &Value) -> Result<Value, Cut> {
        // What is copied is read, whatever the connection may change.
        if !self.caller.reads(&self.target, call).map_err(unsent)? {
            return Err(Trouble::stuck("refused", Some("This call does not only read.".into())).into());
        }
        let mut waits = 0;
        loop {
            tokio::time::sleep(self.pause).await;
            let answer = self
                .caller
                .send(&self.connection, &self.target, call)
                .await
                .map_err(unsent)?;
            if let Some(wait) = too_much(&answer) {
                self.pause = (self.pause * 2).min(SLOWEST);
                waits += 1;
                let wait = wait.unwrap_or(5);
                if wait <= SHORT_WAIT && waits <= SHORT_WAITS {
                    tokio::time::sleep(Duration::from_secs(wait)).await;
                    continue;
                }
                return Err(if wait > LONGEST_WAIT {
                    Trouble::stuck("rate_limited", said(&answer))
                } else {
                    Trouble::Later {
                        code: "rate_limited",
                        said: said(&answer),
                        wait: Some(wait),
                    }
                }
                .into());
            }
            return self.understood(&answer).map_err(Into::into);
        }
    }

    fn understood(&self, answer: &Answer) -> Result<Value, Trouble> {
        match answer.status {
            200..=299 => {}
            401 | 403 => return Err(Trouble::stuck("key_refused", said(answer))),
            408 | 500.. => return Err(Trouble::later("unreachable", said(answer))),
            _ => return Err(Trouble::stuck("refused", said(answer))),
        }
        if answer.truncated {
            return Err(Trouble::stuck(
                "unexpected_answer",
                Some("The answer is too large: ask for smaller pages.".into()),
            ));
        }
        let body: Value = serde_json::from_str(&answer.body)
            .map_err(|_| Trouble::stuck("unexpected_answer", Some("The answer is not JSON.".into())))?;
        if self.target.kind == ApiKind::Graphql && body.get("data").is_none_or(Value::is_null) {
            return Err(Trouble::stuck("refused", said(answer)));
        }
        Ok(body)
    }

    /// The text of what one thing holds.
    async fn inside(&mut self, inside: &Inside, id: &str) -> Result<String, Cut> {
        let mut call = Map::new();
        let safe: String = bragnan_net::Url::parse("https://x.invalid/")
            .ok()
            .and_then(|mut u| {
                u.path_segments_mut().ok()?.pop().push(id);
                Some(u.path().trim_start_matches('/').to_owned())
            })
            .unwrap_or_default();
        call.insert("path".into(), json!(inside.path.replace("{id}", &safe)));
        if let Some(query) = &inside.query {
            call.insert("query".into(), Value::Object(query.clone()));
        }
        let mut place = inside.next.as_ref().and_then(recipe::Next::start);
        let mut lines: Vec<String> = Vec::new();
        for _ in 0..PAGES_INSIDE {
            let call = recipe::call_at(&call, inside.next.as_ref(), place.as_ref(), &self.target.base_url)
                .map_err(|code| Trouble::stuck(code, None))?;
            let answer = match self.read(&call).await {
                // It was deleted meanwhile, or this key does not see it: its other columns are copied all the same.
                Err(Cut::Trouble(Trouble::Stuck { code: "refused", .. })) => break,
                other => other?,
            };
            let parts = things(&answer, &inside.items)?;
            for part in parts {
                let line = inside.from.iter().find_map(|p| {
                    let all: String = recipe::at(part, p).into_iter().filter_map(recipe::text).collect();
                    (!all.is_empty()).then_some(all)
                });
                lines.extend(line);
            }
            let after = inside
                .next
                .as_ref()
                .map_or(After::End, |n| n.after(place.as_ref(), &answer, parts.len()));
            match after {
                After::Page(next) if Some(&next) != place.as_ref() => place = Some(next),
                _ => break,
            }
        }
        Ok(lines.join("\n"))
    }
}

/// Why nothing was sent, or nothing came back.
fn unsent(why: Unsent) -> Cut {
    match why {
        Unsent::Error(e) => Cut::Error(e),
        Unsent::Invalid(m) => Trouble::stuck("refused", Some(cut(&m))).into(),
        Unsent::NotReady("no_key", _) => Trouble::stuck("key_refused", None).into(),
        Unsent::NotReady(..) => Trouble::stuck("not_connected", None).into(),
        Unsent::Unanswered(f, host) => Trouble::later("unreachable", Some(cut(&f.message(&host)))).into(),
        Unsent::OnTheWay(..) => Trouble::later("unreachable", None).into(),
    }
}

fn cut(words: &str) -> String {
    words.chars().take(MAX_SAID).collect()
}

fn things<'v>(answer: &'v Value, at: &str) -> Result<&'v Vec<Value>, Trouble> {
    answer.pointer(at).and_then(Value::as_array).ok_or_else(|| {
        let keys: Vec<&str> = answer
            .as_object()
            .map(|o| o.keys().take(20).map(String::as_str).collect())
            .unwrap_or_default();
        Trouble::stuck(
            "unexpected_answer",
            Some(cut(&format!(
                "No list at {at:?}. The answer holds: {}",
                keys.join(", ")
            ))),
        )
    })
}

/// How the person writes days, and where they live.
struct Habits {
    order: DayOrder,
    zone: TimeZone,
}

async fn habits(tx: &mut Tx) -> Result<Habits, Error> {
    let (locale, zone): (String, String) =
        sqlx::query_as("SELECT locale, timezone FROM users WHERE id = app_user()")
            .fetch_one(&mut **tx)
            .await
            .map_err(db_err)?;
    Ok(Habits {
        order: guess::usual(&locale, &zone),
        zone: TimeZone::get(&zone).unwrap_or(TimeZone::UTC),
    })
}

/// A cell that could not be kept as it was.
#[derive(Debug, PartialEq, Eq)]
struct Lost {
    column: String,
    value: Option<String>,
    code: &'static str,
}

/// What a column is given, from the parts found for it.
fn cell(
    field: &Field,
    column: &Column,
    parts: &[&Value],
    habits: &Habits,
) -> Result<Option<Value>, &'static str> {
    let texts: Vec<String> = parts.iter().copied().filter_map(recipe::text).collect();
    if texts.is_empty() {
        return Ok(None);
    }
    match (field.kind, parts) {
        // The choices it lacks are added with the rows.
        (Kind::Tags, _) => Ok(Some(json!(texts))),
        (Kind::Choice, _) if texts[0].chars().count() > 80 => Err("too_long"),
        (Kind::Choice, _) => Ok(Some(json!(texts[0]))),
        // A number or a yes of the service is one already: no habit of writing is guessed.
        (_, [one @ (Value::Number(_) | Value::Bool(_))]) => {
            bragnan_tables::value::read(field, one).map(|v| v.map(|_| (*one).clone()))
        }
        _ => {
            let all = texts.join(column.join.as_deref().unwrap_or(", "));
            guess::read(field, &all, habits.order, &habits.zone)
        }
    }
}

/// The cells of one thing.
fn cells(
    recipe: &Recipe,
    fields: &[Field],
    thing: &Value,
    text: Option<&str>,
    habits: &Habits,
) -> (Map<String, Value>, Vec<Lost>) {
    let mut out = Map::new();
    let mut lost = Vec::new();
    let mut keep =
        |field: &Field, read: Result<Option<Value>, &'static str>, value: Option<String>| match read {
            Ok(Some(v)) => {
                out.insert(field.key.clone(), v);
            }
            Ok(None) => {}
            Err(code) => lost.push(Lost {
                column: field.name.clone(),
                // What looks like a secret is not repeated.
                value: value.filter(|_| code != "contains_secret"),
                code,
            }),
        };
    for column in &recipe.columns {
        // A column that was deleted meanwhile takes nothing.
        let Some(field) = bragnan_tables::find(fields, &column.into) else {
            continue;
        };
        let parts = recipe::at(thing, &column.from);
        let first = parts.first().and_then(|v| recipe::text(v));
        keep(
            field,
            cell(field, column, &parts, habits),
            first.map(|v| v.chars().take(80).collect()),
        );
    }
    if let (Some(inside), Some(text)) = (&recipe.inside, text)
        && let Some(field) = bragnan_tables::find(fields, &inside.into)
        && !text.is_empty()
    {
        let short: String = text.chars().take(MAX_LONG_TEXT).collect();
        if short.len() < text.len() {
            keep(field, Err("too_long"), None);
        }
        keep(
            field,
            guess::read(field, &short, habits.order, &habits.zone),
            None,
        );
    }
    (out, lost)
}

/// Whether a copy can fill these columns; in words for the assistant.
pub fn fits(recipe: &Recipe, fields: &[Field]) -> Result<(), String> {
    let into = recipe
        .columns
        .iter()
        .map(|c| (&c.into, false))
        .chain(recipe.inside.iter().map(|i| (&i.into, true)));
    let mut seen: HashSet<&str> = HashSet::new();
    for (said, long) in into {
        let Some(field) = bragnan_tables::find(fields, said) else {
            let names: Vec<&str> = fields.iter().map(|f| f.key.as_str()).collect();
            return Err(format!(
                "The table has no column “{said}”. It has: {}.",
                names.join(", ")
            ));
        };
        if !KINDS.contains(&field.kind) || (long && field.kind != Kind::LongText) {
            return Err(format!(
                "“{said}” is a {} column: {}.",
                field.kind.as_str(),
                if long {
                    "the text of each thing goes in a long_text one"
                } else {
                    "a copy cannot fill it"
                }
            ));
        }
        if !seen.insert(&field.key) {
            return Err(format!("“{said}” is filled twice."));
        }
    }
    Ok(())
}

/// What a recipe gives, before anything is written.
#[derive(Debug)]
pub struct Sample {
    /// How many things the first page has.
    pub on_page: usize,
    pub total: Option<i64>,
    /// Whether there is another page.
    pub more: bool,
    pub rows: Vec<Map<String, Value>>,
    /// Column, value and why, of what these rows would lose.
    pub lost: Vec<String>,
}

/// Reads the first page and says what its first things become.
pub async fn sample(
    x: &Copier,
    db: &Db,
    scope: Scope,
    connection: Uuid,
    recipe: &Recipe,
    fields: &[Field],
) -> Result<Sample, Cut> {
    let mut reader = Reader::new(x, db, scope, connection).await?;
    let place = recipe.next.as_ref().and_then(recipe::Next::start);
    let call = recipe
        .call_at(place.as_ref(), &reader.target.base_url)
        .map_err(|code| Trouble::stuck(code, None))?;
    let answer = reader.read(&call).await?;
    let all = things(&answer, &recipe.items)?;
    let mut tx = db.scoped(scope).await?;
    let habits = habits(&mut tx).await?;
    tx.commit().await.map_err(db_err)?;
    let mut sample = Sample {
        on_page: all.len(),
        total: counted(recipe, &answer),
        more: recipe
            .next
            .as_ref()
            .is_some_and(|n| n.after(place.as_ref(), &answer, all.len()) != After::End),
        rows: Vec::new(),
        lost: Vec::new(),
    };
    for thing in all.iter().take(3) {
        let id = name(recipe, thing).ok_or_else(|| {
            Trouble::stuck(
                "unexpected_answer",
                Some(format!("Nothing at {} in a thing of the list.", recipe.id)),
            )
        })?;
        let text = match &recipe.inside {
            Some(inside) => Some(reader.inside(inside, &id).await?),
            None => None,
        };
        let (cells, lost) = cells(recipe, fields, thing, text.as_deref(), &habits);
        sample.rows.push(cells);
        sample.lost.extend(
            lost.into_iter()
                .map(|l| format!("{}: {} ({})", l.column, l.value.unwrap_or_default(), l.code)),
        );
    }
    Ok(sample)
}

fn counted(recipe: &Recipe, answer: &Value) -> Option<i64> {
    recipe
        .total
        .as_deref()
        .and_then(|p| answer.pointer(p))
        .and_then(Value::as_i64)
        .filter(|n| *n >= 0)
}

fn name(recipe: &Recipe, thing: &Value) -> Option<String> {
    thing
        .pointer(&recipe.id)
        .and_then(recipe::text)
        .map(|s| s.chars().take(300).collect())
}

type Found = (Uuid, Uuid, Option<Uuid>, Option<Uuid>, Value, Option<Value>);

/// Goes on with a copy, when `turn` is still the one that may. What is wrong is written on the copy; an error is of this
/// server, and the job is tried again.
pub async fn go_on(x: &Copier, db: &Db, id: Uuid, turn: i32) -> Result<(), Error> {
    let found: Option<Found> = sqlx::query_as(
        "SELECT tenant_id, user_id, connection_id, table_id, recipe, place FROM data_copies
         WHERE id = $1 AND status = 'running' AND turn = $2",
    )
    .bind(id)
    .bind(turn)
    .fetch_optional(db.system())
    .await
    .map_err(db_err)?;
    let Some((tenant_id, user_id, connection, table, recipe, place)) = found else {
        return Ok(());
    };
    let scope = Scope { tenant_id, user_id };
    let work = Work {
        x,
        db,
        scope,
        id,
        turn,
        recipe: serde_json::from_value(recipe).map_err(Error::internal)?,
    };
    let mut place: Option<Place> = place
        .map(serde_json::from_value)
        .transpose()
        .map_err(Error::internal)?;
    let end = match (connection, table) {
        (None, _) => Err(Trouble::stuck("not_connected", None).into()),
        (_, None) => Err(Trouble::stuck("table_gone", None).into()),
        (Some(connection), Some(table)) => work.pages(connection, table, &mut place).await,
    };
    match end {
        Ok(()) => Ok(()),
        // The place in the list is not known there any more, now or since the last time: the list is read from its
        // start, a limited number of times, without what is here.
        Err(Cut::Trouble(Trouble::Stuck {
            code: "refused",
            said,
        })) if matches!(place, Some(Place::Cursor(_) | Place::Address(_))) => {
            if work.start_over().await? {
                Ok(())
            } else {
                trouble(db, scope, id, Some(turn), Trouble::stuck("refused", said)).await
            }
        }
        Err(Cut::Trouble(t)) => trouble(db, scope, id, Some(turn), t).await,
        Err(Cut::Error(e)) => Err(e),
    }
}

/// Writes on a copy why it does not go on, and when it will by itself.
pub async fn trouble(db: &Db, scope: Scope, id: Uuid, turn: Option<i32>, why: Trouble) -> Result<(), Error> {
    let (code, said, wait) = match why {
        Trouble::Stuck { code, said } => (code, said, None),
        Trouble::Later { code, said, wait } => {
            let last = tries::failed(db.system(), &key(id), code, tries::SERVICE).await?;
            let next = tries::next_at(db.system(), &key(id)).await?;
            let asked = wait.map(|s| OffsetDateTime::now_utc() + Duration::from_secs(s));
            (code, said, next.filter(|_| !last).max(asked.filter(|_| !last)))
        }
    };
    let mut tx = db.scoped(scope).await?;
    let now: Option<(i32, String, Option<Uuid>)> = sqlx::query_as(
        "UPDATE data_copies SET status = CASE WHEN $3::timestamptz IS NULL THEN 'stuck' ELSE 'running' END,
             resume_at = $3, error_code = $4, error_said = $5, turn = turn + 1, updated_at = now()
         WHERE id = $1 AND status = 'running' AND ($2::integer IS NULL OR turn = $2) RETURNING turn, service, table_id",
    )
    .bind(id)
    .bind(turn)
    .bind(wait)
    .bind(code)
    .bind(said.map(|s| cut(&s)))
    .fetch_optional(&mut *tx)
    .await
    .map_err(db_err)?;
    if let Some((turn, service, table)) = now {
        if wait.is_some() {
            queue(&mut tx, scope.tenant_id, id, turn, wait).await?;
        } else {
            tell(&mut tx, scope, id, turn, &service, table).await?;
        }
        tracing::info!(copy = %id, code, waits = wait.is_some(), "a copy of data does not go on now");
    }
    tx.commit().await.map_err(db_err)?;
    if wait.is_none() {
        // The person has it on their own screen, with its button: nothing for the administrators.
        tries::forget(db.system(), &key(id)).await?;
    }
    Ok(())
}

/// Tells the person that a copy waits for them.
async fn tell(
    tx: &mut Tx,
    scope: Scope,
    id: Uuid,
    turn: i32,
    service: &str,
    table: Option<Uuid>,
) -> Result<(), Error> {
    let locale: String = sqlx::query_scalar("SELECT locale FROM users WHERE id = $1")
        .bind(scope.user_id)
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)?;
    let t = bragnan_notify::text::texts(&locale);
    bragnan_notify::notify(
        tx,
        bragnan_notify::New {
            user_id: scope.user_id,
            kind: "import.copy",
            title: bragnan_notify::text::fill(t.copy_title, &[("name", service)]),
            body: Some(t.copy_body.into()),
            // The copy is shown above the rows it fills.
            subject: match table {
                Some(table) => json!({ "kind": "table", "id": table }),
                None => json!({ "kind": "settings", "id": "import" }),
            },
            priority: bragnan_notify::Priority::Normal,
            group_key: Some(format!("copy:{id}")),
            dedup_key: Some(format!("copy:{id}:{turn}")),
        },
    )
    .await?;
    Ok(())
}

struct Work<'a> {
    x: &'a Copier,
    db: &'a Db,
    scope: Scope,
    id: Uuid,
    turn: i32,
    recipe: Recipe,
}

/// Somebody stopped it, or made another job of it.
struct Gone;

impl Work<'_> {
    async fn pages(&self, connection: Uuid, table: Uuid, place: &mut Option<Place>) -> Result<(), Cut> {
        let started = Instant::now();
        let mut reader = Reader::new(self.x, self.db, self.scope, connection).await?;
        loop {
            let call = self
                .recipe
                .call_at(place.as_ref(), &reader.target.base_url)
                .map_err(|code| Trouble::stuck(code, None))?;
            let answer = reader.read(&call).await?;
            let all = things(&answer, &self.recipe.items)?;
            let size = if self.recipe.inside.is_some() {
                BATCH_INSIDE
            } else {
                BATCH
            };
            for some in all.chunks(size) {
                if self.some(&mut reader, table, some).await?.is_err() {
                    return Ok(());
                }
            }
            let after = self
                .recipe
                .next
                .as_ref()
                .map_or(After::End, |n| n.after(place.as_ref(), &answer, all.len()));
            let next = match after {
                After::End => None,
                After::Page(next) if Some(&next) == place.as_ref() => {
                    return Err(Trouble::stuck("goes_round", None).into());
                }
                After::Page(next) => Some(next),
            };
            let later = next.is_some() && started.elapsed() > SLICE;
            if !self
                .turned(next.as_ref(), counted(&self.recipe, &answer), later)
                .await?
            {
                return Ok(());
            }
            match next {
                Some(next) if !later => *place = Some(next),
                _ => return Ok(()),
            }
        }
    }

    /// Writes some things of a page: those that are not here yet.
    async fn some(
        &self,
        reader: &mut Reader<'_>,
        table: Uuid,
        some: &[Value],
    ) -> Result<Result<(), Gone>, Cut> {
        let mut named: Vec<(String, &Value)> = Vec::new();
        for thing in some {
            let id = name(&self.recipe, thing).ok_or_else(|| {
                Trouble::stuck(
                    "unexpected_answer",
                    Some(format!("Nothing at {} in a thing of the list.", self.recipe.id)),
                )
            })?;
            if named.iter().all(|(n, _)| *n != id) {
                named.push((id, thing));
            }
        }
        let ids: Vec<&str> = named.iter().map(|(n, _)| n.as_str()).collect();
        let here: Vec<String> = sqlx::query_scalar(
            "SELECT outside_id FROM data_copy_rows WHERE copy_id = $1 AND outside_id = ANY ($2)",
        )
        .bind(self.id)
        .bind(&ids)
        .fetch_all(self.db.system())
        .await
        .map_err(db_err)?;
        named.retain(|(n, _)| !here.contains(n));
        if named.is_empty() {
            return Ok(Ok(()));
        }
        let mut texts: Vec<Option<String>> = Vec::with_capacity(named.len());
        for (id, _) in &named {
            texts.push(match &self.recipe.inside {
                Some(inside) => Some(reader.inside(inside, id).await?),
                None => None,
            });
        }

        let mut tx = self.db.scoped(self.scope).await?;
        let Some(before) = self.mine(&mut tx).await? else {
            return Ok(Err(Gone));
        };
        // What is copied starts no automation.
        sqlx::query("SELECT set_config('bragnan.quiet', 'import', true)")
            .execute(&mut *tx)
            .await
            .map_err(db_err)?;
        let fields = bragnan_tables::fields(&mut tx, table).await?;
        let habits = habits(&mut tx).await?;
        let mut done = Written::default();
        let mut waiting: Vec<(&str, Map<String, Value>)> = Vec::new();
        for (i, ((id, thing), text)) in named.iter().zip(&texts).enumerate() {
            let at = usize::try_from(before).unwrap_or(0) + i + 1;
            let (cells, lost) = cells(&self.recipe, &fields, thing, text.as_deref(), &habits);
            done.emptied += i32::try_from(lost.len()).unwrap_or(i32::MAX);
            done.notes.extend(lost.into_iter().map(|l| Note {
                row: at,
                column: Some(l.column),
                value: l.value,
                code: l.code.into(),
            }));
            if cells.is_empty() {
                done.leave(at, id, "empty");
            } else {
                waiting.push((id, cells));
            }
        }
        self.write(
            &mut tx,
            table,
            waiting,
            usize::try_from(before).unwrap_or(0),
            &mut done,
        )
        .await?;
        done.notes.truncate(MAX_NOTES);
        let (outside, inside): (Vec<String>, Vec<Option<Uuid>>) = done.rows.into_iter().unzip();
        sqlx::query(
            "INSERT INTO data_copy_rows (copy_id, tenant_id, user_id, outside_id, row_id)
             SELECT $1, $2, $3, * FROM unnest($4::text[], $5::uuid[]) ON CONFLICT DO NOTHING",
        )
        .bind(self.id)
        .bind(self.scope.tenant_id)
        .bind(self.scope.user_id)
        .bind(&outside)
        .bind(&inside)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
        sqlx::query(
            "UPDATE data_copies SET copied = copied + $2, skipped = skipped + $3, emptied = emptied + $4, restarts = 0,
                 resume_at = NULL,
                 error_code = NULL, error_said = NULL, updated_at = now(),
                 notes = (SELECT coalesce(jsonb_agg(n.value ORDER BY n.ordinality), '[]'::jsonb)
                          FROM jsonb_array_elements(notes || $5) WITH ORDINALITY n WHERE n.ordinality <= $6)
             WHERE id = $1",
        )
        .bind(self.id)
        .bind(done.copied)
        .bind(done.skipped)
        .bind(done.emptied)
        .bind(serde_json::to_value(&done.notes).map_err(Error::internal)?)
        .bind(MAX_NOTES as i64)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
        tx.commit().await.map_err(db_err)?;
        tries::worked(self.db.system(), &key(self.id)).await?;
        Ok(Ok(()))
    }

    /// Those that are written together; when the table refuses them, one by one, without those it refuses.
    async fn write(
        &self,
        tx: &mut Tx,
        table: Uuid,
        waiting: Vec<(&str, Map<String, Value>)>,
        before: usize,
        done: &mut Written,
    ) -> Result<(), Cut> {
        if waiting.is_empty() {
            return Ok(());
        }
        point(tx, "SAVEPOINT batch").await?;
        let all = waiting.iter().map(|(_, c)| c.clone()).collect();
        match self.save(tx, table, all).await {
            Ok(rows) => {
                done.copied += i32::try_from(rows.len()).unwrap_or(i32::MAX);
                done.rows.extend(
                    waiting
                        .iter()
                        .zip(rows)
                        .map(|((id, _), row)| ((*id).to_owned(), Some(row))),
                );
                return Ok(());
            }
            Err(e) if refused(&e) => point(tx, "ROLLBACK TO SAVEPOINT batch").await?,
            Err(e) => return Err(of_the_table(e)),
        }
        for (i, (id, cells)) in waiting.into_iter().enumerate() {
            point(tx, "SAVEPOINT single").await?;
            match self.save(tx, table, vec![cells]).await {
                Ok(rows) => {
                    done.copied += 1;
                    done.rows.push((id.to_owned(), rows.first().copied()));
                }
                Err(e) if refused(&e) => {
                    point(tx, "ROLLBACK TO SAVEPOINT single").await?;
                    let code = e.fields.first().map_or("invalid", |f| &f.code).to_owned();
                    done.leave(before + i + 1, id, &code);
                }
                Err(e) => return Err(of_the_table(e)),
            }
        }
        Ok(())
    }

    async fn save(&self, tx: &mut Tx, table: Uuid, all: Vec<Map<String, Value>>) -> Result<Vec<Uuid>, Error> {
        let saved = rows::save(
            tx,
            Actor::user(self.scope.user_id),
            table,
            Saving {
                rows: all
                    .into_iter()
                    .map(|cells| RowRequest {
                        cells,
                        ..RowRequest::default()
                    })
                    .collect(),
                unique_by: None,
                add_choices: true,
            },
        )
        .await?;
        Ok(saved.created)
    }

    /// How many are behind it, when this job is still the one that goes on. Held until the end of the transaction.
    async fn mine(&self, tx: &mut Tx) -> Result<Option<i32>, Error> {
        sqlx::query_scalar(
            "SELECT copied + skipped FROM data_copies WHERE id = $1 AND status = 'running' AND turn = $2 FOR UPDATE",
        )
        .bind(self.id)
        .bind(self.turn)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db_err)
    }

    /// A page is read to its end. Without another one, the copy is done.
    async fn turned(&self, next: Option<&Place>, total: Option<i64>, later: bool) -> Result<bool, Error> {
        let mut tx = self.db.scoped(self.scope).await?;
        if self.mine(&mut tx).await?.is_none() {
            return Ok(false);
        }
        let turn: i32 = sqlx::query_scalar(
            "UPDATE data_copies SET pages = pages + 1, place = coalesce($2, place), total = coalesce($3, total),
                 status = CASE WHEN $2::jsonb IS NULL THEN 'done' ELSE status END,
                 turn = turn + $4, resume_at = NULL, error_code = NULL, error_said = NULL, updated_at = now()
             WHERE id = $1 RETURNING turn",
        )
        .bind(self.id)
        .bind(next.map(serde_json::to_value).transpose().map_err(Error::internal)?)
        .bind(total.and_then(|n| i32::try_from(n).ok()))
        .bind(i32::from(later))
        .fetch_one(&mut *tx)
        .await
        .map_err(db_err)?;
        if later {
            queue(&mut tx, self.scope.tenant_id, self.id, turn, None).await?;
        }
        if next.is_none() {
            crate::imports::better::copied(&mut tx, self.id).await?;
        }
        tx.commit().await.map_err(db_err)?;
        tries::worked(self.db.system(), &key(self.id)).await?;
        Ok(true)
    }

    /// Reads the list from its start. False when that was done already and nothing new came of it.
    async fn start_over(&self) -> Result<bool, Error> {
        let mut tx = self.db.scoped(self.scope).await?;
        let start = self.recipe.next.as_ref().and_then(recipe::Next::start);
        let turn: Option<i32> = sqlx::query_scalar(
            "UPDATE data_copies SET place = $3, pages = 0, turn = turn + 1, restarts = restarts + 1, updated_at = now()
             WHERE id = $1 AND status = 'running' AND turn = $2 AND pages > 0 AND restarts < $4 RETURNING turn",
        )
        .bind(self.id)
        .bind(self.turn)
        .bind(start.map(serde_json::to_value).transpose().map_err(Error::internal)?)
        .bind(MAX_RESTARTS)
        .fetch_optional(&mut *tx)
        .await
        .map_err(db_err)?;
        let Some(turn) = turn else { return Ok(false) };
        queue(&mut tx, self.scope.tenant_id, self.id, turn, None).await?;
        tx.commit().await.map_err(db_err)?;
        Ok(true)
    }
}

#[derive(Default)]
struct Written {
    copied: i32,
    skipped: i32,
    emptied: i32,
    notes: Vec<Note>,
    rows: Vec<(String, Option<Uuid>)>,
}

impl Written {
    /// One that is not written, and that is not read again.
    fn leave(&mut self, at: usize, id: &str, code: &str) {
        self.skipped += 1;
        self.rows.push((id.to_owned(), None));
        self.notes.push(Note {
            row: at,
            column: None,
            value: None,
            code: code.into(),
        });
    }
}

async fn point(tx: &mut Tx, sql: &'static str) -> Result<(), Error> {
    sqlx::query(sql).execute(&mut **tx).await.map_err(db_err)?;
    Ok(())
}

fn is(e: &Error, code: &str) -> bool {
    e.fields.iter().any(|f| f.code == code)
}

/// What is wrong with a row, and not with the table or the server.
fn refused(e: &Error) -> bool {
    matches!(e.kind, ErrorKind::Validation | ErrorKind::Conflict) && !is(e, "table_full")
}

fn of_the_table(e: Error) -> Cut {
    match e.kind {
        ErrorKind::NotFound | ErrorKind::Forbidden => Trouble::stuck("table_gone", None).into(),
        ErrorKind::Conflict if is(&e, "table_full") => Trouble::stuck("table_full", None).into(),
        _ => Cut::Error(e),
    }
}

/// The last try of a job failed on this server: said on the copy, which goes on later by itself, a limited number of times.
pub async fn gave_up(db: &Db, id: Uuid, turn: i32) -> Result<(), Error> {
    let who: Option<(Uuid, Uuid)> =
        sqlx::query_as("SELECT tenant_id, user_id FROM data_copies WHERE id = $1 AND turn = $2")
            .bind(id)
            .bind(turn)
            .fetch_optional(db.system())
            .await
            .map_err(db_err)?;
    let Some((tenant_id, user_id)) = who else {
        return Ok(());
    };
    tracing::warn!(copy = %id, kind = KIND, "a copy of data failed on this server");
    trouble(
        db,
        Scope { tenant_id, user_id },
        id,
        Some(turn),
        Trouble::later("failed", None),
    )
    .await
}
