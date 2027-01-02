//! What an answer reads from an API, and what its buttons send to one (ADR-0138).
//!
//! The page of an answer names a view the answer holds, never an address: the server finds it in the
//! answer as it was written, calls the person's connection with their key, and gives back the values
//! the view shows, nothing else of what the API answered. What was read is kept with the request, so an
//! old answer still shows something, and so opening it again does not always ask.
//!
//! - Reading only reads (`tools::apis` decides, as for the assistant), and follows the person's rule for
//!   [`apis::READ`]: when they want to be asked, the view waits for them to press.
//! - Sending is always a press of the person, asked for once per button with where it goes, every time
//!   for a deletion. Only the values of the form's own fields leave.
//! - An API that fails is left alone longer and longer: nothing here tries again by itself, a page does
//!   and is told to wait.

use std::collections::BTreeSet;

use bragnan_apis::store::{self, Connection};
use bragnan_apps::page;
use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{AuditEntry, Db, Scope, Tx, db_err, sqlx};
use bragnan_notify::readings::part;
use bragnan_providers::BoxFuture;
use bragnan_vault::Envelope;
use bragnan_views::live;
use serde_json::{Map, Value, json};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::policy::{self, Decision};
use crate::tools::apis::{self, Caller, MAX_ANSWER, Unsent};

/// Seconds an answer keeps what it read, when it does not say.
const KEEP: i32 = 300;
/// The least it is kept for visitors.
const KEEP_FOR_VISITORS: i32 = 300;
/// Views and buttons remembered for one request.
const MOST_PARTS: i64 = 80;
/// Largest data kept for one view.
const MAX_DATA: usize = 256 * 1024;
/// Two readings of the same view are at least this far apart.
const APART: Duration = Duration::seconds(5);
/// Live views of an answer read as soon as it is written.
const READ_AT_ONCE: usize = 8;

/// Why a view is read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    /// The answer is opened: what was kept will do.
    Opened,
    /// It is on screen for a while.
    Again,
    /// The person asks for it.
    Pressed,
    /// Somebody without an account opens the page of an app (ADR-0202): what was kept a few minutes ago will do,
    /// whatever the view says, however many they are.
    Visited,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = LiveState)]
pub enum State {
    /// There is data to show; it may be old, see the problem.
    Ready,
    /// The API has nothing to show.
    Empty,
    /// The person decides first whether it is read.
    Ask,
    /// Somebody else is reading it: ask again in a moment.
    Reading,
    /// Nothing was ever read.
    Failed,
}

/// A live view as a page shows it.
#[derive(Debug, Clone)]
pub struct Shown {
    pub state: State,
    pub data: Option<Value>,
    pub read_at: Option<OffsetDateTime>,
    pub keep: i32,
    pub every: i32,
    /// The connection it reads, when there is one of that name.
    pub api: Option<(Uuid, String)>,
    /// `GET /orders`
    pub asks: String,
    /// Why the last reading failed: a stable code.
    pub problem: Option<String>,
    /// The same, in words for the assistant that wrote the view.
    pub why: Option<String>,
}

/// A press on a button that sends.
pub struct Press<'a> {
    pub name: &'a str,
    pub body: &'a Value,
    /// The card it is on, when it is on one.
    pub item: Option<usize>,
    pub action: usize,
    pub values: &'a Map<String, Value>,
    /// When the data the page shows was read: another list may be under the same place now.
    pub read_at: Option<OffsetDateTime>,
    /// The person was told where it goes, and agreed.
    pub approve: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = PressState)]
pub enum PressState {
    Done,
    /// The person says yes first.
    Ask,
    Failed,
}

/// What came of a press.
#[derive(Debug, Clone)]
pub struct Pressed {
    pub state: PressState,
    pub api: Option<(Uuid, String)>,
    pub asks: String,
    /// The labels of the fields whose values leave.
    pub fields: Vec<String>,
    /// It is asked every time.
    pub every_time: bool,
    pub problem: Option<String>,
    /// What the API said of a refusal, in its own words.
    pub said: Option<String>,
    /// What the assistant wrote for when it is done.
    pub done: Option<String>,
}

#[derive(sqlx::FromRow)]
struct Row {
    approved_at: Option<OffsetDateTime>,
    keep_s: i32,
    every_s: i32,
    data: Option<Value>,
    read_at: Option<OffsetDateTime>,
    asked_at: Option<OffsetDateTime>,
    problem: Option<String>,
    failures: i32,
}

/// Reads and sends for one person.
#[derive(Clone, Copy)]
pub struct Live<'a> {
    pub db: &'a Db,
    pub scope: Scope,
    pub envelope: &'a Envelope,
    /// Addresses on private networks an administrator allowed for APIs.
    pub private: &'a [String],
    /// The service of the ways out, when the instance has it (ADR-0137).
    pub tunnels: Option<&'a bragnan_ways_out::Tunnels>,
}

/// What holds the views: an answer to the person, or the page of an app they installed (ADR-0139).
#[derive(Debug, Clone, Copy)]
pub enum Place<'a> {
    Run(Uuid),
    App(&'a str),
}

impl<'a> Place<'a> {
    fn run(self) -> Option<Uuid> {
        match self {
            Place::Run(id) => Some(id),
            Place::App(_) => None,
        }
    }

    fn app(self) -> Option<&'a str> {
        match self {
            Place::Run(_) => None,
            Place::App(id) => Some(id),
        }
    }
}

/// One row of `answer_live`: `$1` its request or `$2` its app, and `$3` which view or button.
const ONE: &str = "part = $3 AND (run_id = $1 OR (app_id = $2 AND user_id = app_user()))";

fn whole(source: &Value, key: &str) -> Option<i32> {
    source[key].as_i64().and_then(|n| i32::try_from(n).ok())
}

/// How long an API that failed is left alone.
fn left_alone(failures: i32) -> Duration {
    let doubled = 1i64 << (failures.clamp(1, 8) - 1);
    Duration::seconds((30 * doubled).min(3600))
}

/// A problem: its code, and words for the assistant.
pub(crate) type Problem = (String, String);

fn unsent(why: Unsent) -> Result<Problem, Error> {
    Ok(match why {
        Unsent::Invalid(m) => ("invalid".into(), m),
        Unsent::NotReady(code, m) => (code.into(), m),
        Unsent::Unanswered(f, host) => {
            let code = match f.code() {
                "login_needed" | "empty_key" | "not_a_header" | "not_exchanged" => "no_key",
                code => code,
            };
            (code.into(), f.message(&host))
        }
        Unsent::OnTheWay(code, e) => (code.into(), e.told()),
        Unsent::Error(e) => return Err(e),
    })
}

/// What the status of an answer means for whoever looks at the page.
fn refused(status: u16) -> Option<&'static str> {
    match status {
        200..=299 => None,
        401 | 403 => Some("unauthorized"),
        404 => Some("not_found"),
        429 => Some("rate_limited"),
        500.. => Some("unreachable"),
        _ => Some("refused"),
    }
}

/// What an API says when it refuses, where APIs say it.
fn said(body: &str) -> Option<String> {
    let body: Value = serde_json::from_str(body).ok()?;
    [
        "/message",
        "/error/message",
        "/errors/0/message",
        "/detail",
        "/title",
        "/error",
    ]
    .iter()
    .find_map(|p| body.pointer(p)?.as_str())
    .map(|s| s.trim().chars().take(300).collect::<String>())
    .filter(|s| !s.is_empty())
}

/// A refusal that comes with a status of 200, where an API speaks JSON-RPC, with what it says of it.
fn rpc_refused(body: &str) -> Option<Option<String>> {
    let answer = serde_json::from_str(body).ok()?;
    bragnan_apis::connect::rpc_error(&answer).map(|_| said(body))
}

impl Live<'_> {
    fn caller(&self) -> Caller<'_> {
        Caller {
            db: self.db,
            scope: self.scope,
            envelope: self.envelope,
            private: self.private,
            tunnels: self.tunnels,
            most: MAX_ANSWER,
            for_the_home: false,
        }
    }

    /// The view is one an answer to the person holds, or the page of their app, word for word.
    async fn known(&self, place: Place<'_>, name: &str, body: &Value) -> Result<(), Error> {
        let texts = match place {
            Place::Run(run) => {
                let mut tx = self.db.scoped(self.scope).await?;
                let answers: Vec<String> = sqlx::query_scalar(
                    "SELECT m.content FROM messages m JOIN runs r ON r.id = m.run_id
                     WHERE r.id = $1 AND r.user_id = app_user() AND m.role = 'agent'",
                )
                .bind(run)
                .fetch_all(&mut *tx)
                .await
                .map_err(db_err)?;
                tx.commit().await.map_err(db_err)?;
                answers
            }
            Place::App(id) => vec![page::installed(self.db, self.scope, id).await?.markdown],
        };
        if texts.iter().any(|t| live::holds(t, name, body)) {
            Ok(())
        } else {
            Err(Error::not_found())
        }
    }

    /// The connection of the person behind a name: that of an answer is one of theirs, that of an app is
    /// the one they chose for it.
    async fn connection(
        &self,
        tx: &mut Tx,
        place: Place<'_>,
        api: &str,
    ) -> Result<Option<Connection>, Error> {
        let Place::App(app) = place else {
            return store::by_slug(tx, api).await;
        };
        let chosen: Option<Uuid> = sqlx::query_scalar(
            "SELECT connection_id FROM app_connections WHERE app_id = $1 AND name = $2 AND user_id = app_user()",
        )
        .bind(app)
        .bind(api)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db_err)?;
        match chosen {
            Some(id) => store::get(tx, id).await.map(Some),
            None => Ok(None),
        }
    }

    /// What is kept of a view, or of a button, made when it is new.
    async fn row(&self, tx: &mut Tx, place: Place<'_>, part: &[u8], source: &Value) -> Result<Row, Error> {
        sqlx::query(
            "INSERT INTO answer_live (run_id, app_id, user_id, part, tenant_id, keep_s, every_s)
             SELECT $1, $2, CASE WHEN $2::text IS NULL THEN NULL ELSE app_user() END, $3, $4, $5, $6
             WHERE (SELECT count(*) FROM answer_live
                    WHERE run_id = $1 OR (app_id = $2 AND user_id = app_user())) < $7
             ON CONFLICT DO NOTHING",
        )
        .bind(place.run())
        .bind(place.app())
        .bind(part)
        .bind(self.scope.tenant_id)
        .bind(whole(source, "keep").unwrap_or(KEEP))
        .bind(whole(source, "every").unwrap_or(0))
        .bind(MOST_PARTS)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
        sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT approved_at, keep_s, every_s, data, read_at, asked_at, problem, failures
             FROM answer_live WHERE {ONE}"
        )))
        .bind(place.run())
        .bind(place.app())
        .bind(part)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db_err)?
        .ok_or_else(Error::not_found)
    }

    async fn approve(&self, tx: &mut Tx, place: Place<'_>, part: &[u8]) -> Result<(), Error> {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "UPDATE answer_live SET approved_at = now() WHERE {ONE}"
        )))
        .bind(place.run())
        .bind(place.app())
        .bind(part)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
        Ok(())
    }

    /// A live view of an answer of the person: what was kept, or read now.
    pub async fn show(
        &self,
        place: Place<'_>,
        name: &str,
        body: &Value,
        why: Why,
        approve: bool,
    ) -> Result<Shown, Error> {
        self.known(place, name, body).await?;
        self.read(place, name, body, why, approve).await
    }

    /// The same for a view the caller found itself in what the person keeps there.
    pub(crate) async fn read(
        &self,
        place: Place<'_>,
        name: &str,
        body: &Value,
        why: Why,
        approve: bool,
    ) -> Result<Shown, Error> {
        let source = live::source(body).ok_or_else(Error::not_found)?;
        let part = part(&[&json!(name), body]);
        let now = OffsetDateTime::now_utc();
        let mut tx = self.db.scoped(self.scope).await?;
        let mut row = self.row(&mut tx, place, &part, source).await?;
        if approve {
            self.approve(&mut tx, place, &part).await?;
            row.approved_at = Some(now);
        }
        let connection = self
            .connection(&mut tx, place, source["api"].as_str().unwrap_or_default())
            .await?;
        let shown = |row: &Row, state: Option<State>| Shown {
            state: state.unwrap_or(match (&row.data, row.read_at) {
                (Some(_), _) => State::Ready,
                (None, Some(_)) => State::Empty,
                (None, None) => State::Failed,
            }),
            data: row.data.clone(),
            read_at: row.read_at,
            keep: row.keep_s,
            every: row.every_s,
            api: connection.as_ref().map(|c| (c.id, c.name.clone())),
            asks: live::asks(source),
            problem: row.problem.clone(),
            why: None,
        };
        let since = |at: Option<OffsetDateTime>| at.map(|at| now - at);
        let keep = match why {
            Why::Opened => row.keep_s,
            Why::Visited => row.keep_s.max(KEEP_FOR_VISITORS),
            Why::Again | Why::Pressed => 0,
        };
        let kept = since(row.read_at)
            .is_some_and(|age| row.problem.is_none() && age < Duration::seconds(keep.into()));
        let too_soon = row.failures > 0
            && why != Why::Pressed
            && since(row.asked_at).is_some_and(|age| age < left_alone(row.failures));
        if kept || too_soon {
            tx.commit().await.map_err(db_err)?;
            return Ok(shown(&row, None));
        }
        match policy::decide(&mut tx, self.scope, &apis::READ_DEF).await? {
            Decision::Allow => {}
            // What the page of an app reads and sends was accepted when it was installed.
            Decision::Ask if row.approved_at.is_some() || place.app().is_some() => {}
            Decision::Ask => {
                tx.commit().await.map_err(db_err)?;
                return Ok(shown(&row, Some(State::Ask)));
            }
            Decision::Deny(words) => {
                tx.commit().await.map_err(db_err)?;
                row.problem = Some("not_allowed".into());
                return Ok(Shown {
                    why: Some(words),
                    ..shown(&row, None)
                });
            }
        }
        let mine = sqlx::query(sqlx::AssertSqlSafe(format!(
            "UPDATE answer_live SET asked_at = now()
             WHERE {ONE} AND (asked_at IS NULL OR asked_at < now() - make_interval(secs => $4))"
        )))
        .bind(place.run())
        .bind(place.app())
        .bind(&part)
        .bind(APART.as_seconds_f64())
        .execute(&mut *tx)
        .await
        .map_err(db_err)?
        .rows_affected()
            == 1;
        tx.commit().await.map_err(db_err)?;
        if !mine {
            let state = (row.read_at.is_none() && row.failures == 0).then_some(State::Reading);
            return Ok(shown(&row, state));
        }
        // A list that was there once may be left out by its API when it is empty.
        let first = row.read_at.is_none();
        let found = self.fetch(connection.as_ref(), name, body, source, first).await?;
        let mut tx = self.db.scoped(self.scope).await?;
        let why = match found {
            Ok(data) => {
                (row.data, row.read_at, row.problem) = (data, Some(now), None);
                None
            }
            Err((code, words)) => {
                row.problem = Some(code);
                Some(words)
            }
        };
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "UPDATE answer_live SET data = $4, read_at = $5, problem = $6,
                    failures = CASE WHEN $6::text IS NULL THEN 0 ELSE LEAST(failures + 1, 100) END
             WHERE {ONE}"
        )))
        .bind(place.run())
        .bind(place.app())
        .bind(&part)
        .bind(&row.data)
        .bind(row.read_at)
        .bind(&row.problem)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
        tx.commit().await.map_err(db_err)?;
        Ok(Shown {
            why,
            ..shown(&row, None)
        })
    }

    /// Reads an API once: what it answered, or why there is nothing. `asks`: the same in a few words, `GET /orders`.
    pub(crate) async fn asked(
        &self,
        c: &Connection,
        told: &Value,
        asks: &str,
    ) -> Result<Result<Value, Problem>, Error> {
        self.asked_up_to(c, told, asks, MAX_ANSWER).await
    }

    /// The same, for what may be longer: `most` bytes.
    pub(crate) async fn asked_up_to(
        &self,
        c: &Connection,
        told: &Value,
        asks: &str,
        most: usize,
    ) -> Result<Result<Value, Problem>, Error> {
        let problem = |code: &str, words: String| Ok(Err((code.to_owned(), words)));
        let caller = Caller {
            most,
            ..self.caller()
        };
        // Boxed: the type of a request is so deep that what holds this one could not be compiled.
        let answer: BoxFuture<'_, _> = Box::pin(async {
            let target = caller.target(c)?;
            if !caller.reads(&target, told)? {
                return Err(Unsent::Invalid("a source only reads".into()));
            }
            caller.send(c, &target, told).await
        });
        let answer = match answer.await {
            Ok(answer) => answer,
            Err(why) => return Ok(Err(unsent(why)?)),
        };
        if let Some(code) = refused(answer.status) {
            let words = said(&answer.body).unwrap_or_default();
            return problem(code, format!("{asks} answered {}: {words}", answer.status));
        }
        if answer.truncated {
            return problem(
                "too_large",
                "the answer of the API is too large: ask for less".into(),
            );
        }
        let Ok(value) = serde_json::from_str::<Value>(&answer.body) else {
            return problem("not_json", "the API did not answer with JSON".into());
        };
        if told["graphql"].is_string() && value["data"].is_null() && !value["errors"].is_null() {
            return problem("refused", said(&answer.body).unwrap_or_default());
        }
        if let Some(why) = rpc_refused(&answer.body) {
            return problem("refused", why.unwrap_or_default());
        }
        Ok(Ok(value))
    }

    /// Sends to a system of a home one of the orders its devices take: why it was not done, and what it said of it.
    pub(crate) async fn sent(
        &self,
        c: &Connection,
        told: &Value,
    ) -> Result<Result<(), (String, Option<String>)>, Error> {
        let caller = Caller {
            for_the_home: true,
            ..self.caller()
        };
        let answer: BoxFuture<'_, _> = Box::pin(async { caller.send(c, &caller.target(c)?, told).await });
        Ok(match answer.await {
            Err(why) => Err((unsent(why)?.0, None)),
            Ok(answer) => match refused(answer.status) {
                None => match rpc_refused(&answer.body) {
                    Some(why) => Err(("refused".into(), why)),
                    None => Ok(()),
                },
                // It answers, and could not do it.
                Some("unreachable") if answer.status == 500 => Err(("refused".into(), said(&answer.body))),
                Some(code) => Err((code.into(), said(&answer.body))),
            },
        })
    }

    /// Reads the API once, and fills the view with what it answered.
    async fn fetch(
        &self,
        connection: Option<&Connection>,
        name: &str,
        body: &Value,
        source: &Value,
        first: bool,
    ) -> Result<Result<Option<Value>, Problem>, Error> {
        let problem = |code: &str, words: String| Ok(Err((code.to_owned(), words)));
        let Some(c) = connection else {
            let api = source["api"].as_str().unwrap_or_default();
            return problem("no_connection", format!("no connected API is named {api}"));
        };
        let value = match self.asked(c, &live::as_told(source), &live::asks(source)).await? {
            Ok(value) => value,
            Err(why) => return Ok(Err(why)),
        };
        match live::fill(name, body, &value) {
            Ok(Some(data)) if data.to_string().len() > MAX_DATA => problem(
                "too_large",
                "there is too much to show: ask for less, or lower most".into(),
            ),
            Ok(None) if first => match live::no_list(body, &value) {
                Some(why) => problem("misfit", why),
                None => Ok(Ok(None)),
            },
            Ok(data) => Ok(Ok(data)),
            Err(wrong) => problem(
                "misfit",
                format!("filled with what {} answered, {wrong}", live::asks(source)),
            ),
        }
    }

    /// How long a view keeps what it read, and how often it is read again on screen, in seconds.
    pub async fn settle(
        &self,
        place: Place<'_>,
        name: &str,
        body: &Value,
        keep: i32,
        every: i32,
    ) -> Result<(), Error> {
        if !(0..=604_800).contains(&keep) {
            return Err(Error::field("keep", "out_of_range"));
        }
        if every != 0 && !(30..=86_400).contains(&every) {
            return Err(Error::field("every", "out_of_range"));
        }
        self.known(place, name, body).await?;
        let source = live::source(body).ok_or_else(Error::not_found)?;
        let part = part(&[&json!(name), body]);
        let mut tx = self.db.scoped(self.scope).await?;
        self.row(&mut tx, place, &part, source).await?;
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "UPDATE answer_live SET keep_s = $4, every_s = $5 WHERE {ONE}"
        )))
        .bind(place.run())
        .bind(place.app())
        .bind(&part)
        .bind(keep)
        .bind(every)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
        tx.commit().await.map_err(db_err)
    }

    /// The person presses a button of an answer that sends to an API.
    pub async fn press(&self, place: Place<'_>, press: Press<'_>) -> Result<Pressed, Error> {
        self.known(place, press.name, press.body).await?;
        let name = json!(press.name);
        let mut tx = self.db.scoped(self.scope).await?;
        // The buttons of a live view are those of the data the page shows.
        let source = live::source(press.body);
        let data = if let Some(source) = source {
            let row = self
                .row(&mut tx, place, &part(&[&name, press.body]), source)
                .await?;
            let same = |at: OffsetDateTime| {
                press
                    .read_at
                    .is_some_and(|p| (p - at).abs() < Duration::MILLISECOND)
            };
            match row.data.filter(|_| row.read_at.is_some_and(same)) {
                Some(data) => data,
                None => {
                    return Err(Error::new(
                        ErrorKind::Conflict,
                        "What this shows has changed. Look at it again before you press.",
                    ));
                }
            }
        } else {
            press.body.clone()
        };
        let holder = match press.item {
            Some(i) => &data["items"][i],
            None => &data,
        };
        let call = &holder["actions"][press.action]["call"];
        if !call.is_object() {
            return Err(Error::not_found());
        }
        let (values, fields) = given(&data, call, press.values)?;
        // Told before the values are in: a body whose only value was left empty is still sent.
        let sent = live::with_fields(&live::as_told(call), &values)
            .map_err(|m| Error::new(ErrorKind::Validation, m))?;
        // Every card of a live view has the same button: it is agreed to once.
        let which = json!([source.is_none().then_some(press.item).flatten(), press.action]);
        let button = part(&[&json!("press"), &name, press.body, &which]);
        let row = self.row(&mut tx, place, &button, &Value::Null).await?;
        let connection = self
            .connection(&mut tx, place, call["api"].as_str().unwrap_or_default())
            .await?;
        let every_time = call["method"] == "DELETE";
        let result = |state: PressState, problem: Option<String>| Pressed {
            state,
            api: connection.as_ref().map(|c| (c.id, c.name.clone())),
            asks: live::asks(call),
            fields: fields.clone(),
            every_time,
            problem,
            said: None,
            done: None,
        };
        let failed = |code: &str| Ok(result(PressState::Failed, Some(code.to_owned())));
        // What the person or their role forbids the assistant stays so when it writes the button.
        if let Decision::Deny(_) = policy::decide(&mut tx, self.scope, &apis::WRITE_DEF).await? {
            tx.commit().await.map_err(db_err)?;
            return failed("not_allowed");
        }
        let Some(c) = &connection else {
            tx.commit().await.map_err(db_err)?;
            return failed("no_connection");
        };
        let caller = self.caller();
        let target = match caller.target(c) {
            Ok(target) => target,
            Err(why) => {
                tx.commit().await.map_err(db_err)?;
                return failed(&unsent(why)?.0);
            }
        };
        // Said before the person agrees to anything: it would be refused after.
        if !caller.reads(&target, &sent).unwrap_or(false) {
            let code = match apis::only_by_its_devices(c, &target, &sent) {
                Some(_) => Some("home_only"),
                None => (!c.allow_changes).then_some("read_only"),
            };
            if let Some(code) = code {
                tx.commit().await.map_err(db_err)?;
                return failed(code);
            }
        }
        if press.approve {
            self.approve(&mut tx, place, &button).await?;
        } else if (row.approved_at.is_none() && place.app().is_none()) || every_time {
            tx.commit().await.map_err(db_err)?;
            return Ok(result(PressState::Ask, None));
        }
        tx.commit().await.map_err(db_err)?;

        let answer = caller.send(c, &target, &sent).await;
        let status = answer.as_ref().ok().map(|a| a.status);
        let mut tx = self.db.scoped(self.scope).await?;
        let entry = AuditEntry {
            tenant_id: Some(self.scope.tenant_id),
            actor_type: "user",
            actor_id: Some(self.scope.user_id),
            action: "answer.sent",
            target_type: Some("api"),
            target_id: Some(c.id.to_string()),
            outcome: if status.is_some_and(|s| refused(s).is_none()) {
                "success"
            } else {
                "failure"
            },
            ip: None,
            request_id: None,
            // Where it went and which fields left, never their values.
            metadata: json!({
                "api": c.slug, "asks": live::asks(call), "fields": values.keys().collect::<Vec<_>>(),
                "status": status, "run_id": place.run(), "app_id": place.app(),
            }),
        };
        bragnan_db::audit(&mut tx, entry).await?;
        tx.commit().await.map_err(db_err)?;
        let answer = match answer {
            Ok(answer) => answer,
            Err(why) => return failed(&unsent(why)?.0),
        };
        let graphql_refused = call["graphql"].is_string()
            && serde_json::from_str::<Value>(&answer.body).is_ok_and(|b| !b["errors"].is_null());
        let rpc_refused = rpc_refused(&answer.body).is_some();
        let problem = refused(answer.status).or((graphql_refused || rpc_refused).then_some("refused"));
        Ok(match problem {
            Some(code) => Pressed {
                said: said(&answer.body),
                ..result(PressState::Failed, Some(code.into()))
            },
            None => Pressed {
                done: call["done"].as_str().map(str::to_owned),
                ..result(PressState::Done, None)
            },
        })
    }
}

/// The values of the form's fields this call sends, checked, with the labels of those fields.
fn given(
    form: &Value,
    call: &Value,
    values: &Map<String, Value>,
) -> Result<(Map<String, Value>, Vec<String>), Error> {
    let sent = call.to_string();
    let mut wrong = Vec::new();
    let (mut kept, mut labels) = (Map::new(), Vec::new());
    for field in form["fields"].as_array().into_iter().flatten() {
        let Some(name) = field["name"].as_str() else {
            continue;
        };
        let value = values.get(name).filter(|v| match v {
            Value::Null => false,
            Value::String(s) => !s.trim().is_empty(),
            Value::Array(a) => !a.is_empty(),
            _ => true,
        });
        match value {
            Some(v) if !fits(field, v) => wrong.push((name.to_owned(), "invalid")),
            None if field["required"] == true => wrong.push((name.to_owned(), "required")),
            Some(v) if mentions(&sent, name) => {
                kept.insert(name.to_owned(), v.clone());
                labels.push(field["label"].as_str().unwrap_or(name).to_owned());
            }
            _ => {}
        }
    }
    match wrong.first() {
        Some((name, code)) => Err(Error::field(name, code)),
        None => Ok((kept, labels)),
    }
}

/// Whether a call holds `{{name}}`.
fn mentions(call: &str, name: &str) -> bool {
    call.split("{{")
        .skip(1)
        .filter_map(|rest| rest.split_once("}}"))
        .any(|(held, _)| held.trim() == name)
}

fn fits(field: &Value, value: &Value) -> bool {
    let options: BTreeSet<&str> = field["options"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    let chosen = |v: &Value| {
        v.as_str()
            .is_some_and(|s| options.contains(s) || (field["other"] == true && s.chars().count() <= 1_000))
    };
    let text = |most: usize| value.as_str().is_some_and(|s| s.chars().count() <= most);
    match field["type"].as_str().unwrap_or_default() {
        "text" => text(1_000),
        "long" => text(20_000),
        "date" => text(10),
        "number" | "rating" => value.is_number(),
        "switch" => value.is_boolean(),
        "select" | "radio" => chosen(value),
        "many" => value
            .as_array()
            .is_some_and(|all| all.len() <= 60 && all.iter().all(chosen)),
        _ => false,
    }
}

/// Reads the live views of an answer as soon as it is written: whoever opens it, or gets it in a chat,
/// finds them filled. Says which cannot be, for the model to correct.
pub async fn first_reading(
    live: Live<'_>,
    run: Uuid,
    answer: &str,
) -> Result<Vec<bragnan_views::Problem>, Error> {
    let mut wrong = Vec::new();
    for l in live::all(answer).into_iter().take(READ_AT_ONCE) {
        if bragnan_views::read(&l.name, &l.body.to_string()).is_err() {
            continue;
        }
        let shown = live
            .read(Place::Run(run), &l.name, &l.body, Why::Opened, false)
            .await?;
        let its_own = matches!(
            shown.problem.as_deref(),
            Some("invalid" | "no_connection" | "not_found" | "refused" | "too_large" | "not_json" | "misfit")
        );
        if let Some(why) = shown.why.filter(|_| its_own) {
            wrong.push(bragnan_views::Problem {
                range: l.range,
                name: l.name,
                why,
            });
        }
    }
    Ok(wrong)
}

/// An answer whose views name the connections as they are named, when what they wrote is close enough; and
/// those that name none, whether they read or send. Without any connection there is nothing to say.
pub async fn names_put_right(
    db: &Db,
    scope: Scope,
    answer: &str,
) -> Result<(String, Vec<bragnan_views::Problem>), Error> {
    if bragnan_views::page::apis(answer).is_empty() {
        return Ok((answer.to_owned(), Vec::new()));
    }
    let mut tx = db.scoped(scope).await?;
    let all = store::list(&mut tx).await?;
    tx.commit().await.map_err(db_err)?;
    let answer = bragnan_views::page::with_apis(answer, &|api| {
        store::meant(&all, api).map_or_else(|| api.to_owned(), |c| c.slug.clone())
    });
    if all.is_empty() {
        return Ok((answer, Vec::new()));
    }
    let known: Vec<&str> = all.iter().map(|c| c.slug.as_str()).collect();
    let wrong = bragnan_views::page::misnamed(&answer, &known);
    Ok((answer, wrong))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_api_that_fails_is_left_alone_longer_and_longer() {
        let waits: Vec<i64> = [1, 2, 3, 7, 8, 50].map(|n| left_alone(n).whole_seconds()).into();
        assert_eq!(waits, [30, 60, 120, 1920, 3600, 3600]);
    }

    #[test]
    fn a_form_gives_the_values_it_asked_for() {
        let form = json!({ "fields": [
            { "name": "email", "label": "Email", "type": "text", "required": true },
            { "name": "seats", "label": "Seats", "type": "number" },
            { "name": "room", "label": "Room", "type": "select", "options": ["A", "B"] },
            { "name": "note", "label": "Note", "type": "long" }
        ] });
        let call = json!({ "api": "crm", "path": "/x", "body": { "email": "{{email}}", "seats": "{{ seats }}", "room": "{{room}}" } });
        let give = |v: Value| given(&form, &call, v.as_object().unwrap_or(&Map::new()));
        let all =
            json!({ "email": "ada@example.test", "seats": 2, "room": "A", "note": "for me", "admin": true });
        // Neither what it does not send, nor what nobody asked.
        let Ok((values, labels)) = give(all) else {
            panic!("refused");
        };
        assert_eq!(
            Value::from(values),
            json!({ "email": "ada@example.test", "seats": 2, "room": "A" })
        );
        assert_eq!(labels, ["Email", "Seats", "Room"]);
        let code = |v: Value| {
            give(v)
                .err()
                .map(|e| (e.fields[0].field.clone(), e.fields[0].code.clone()))
        };
        assert!(code(json!({ "email": " " })).is_some_and(|(f, _)| f == "email"));
        for bad in [json!({ "seats": "two" }), json!({ "room": "C" })] {
            let mut bad = bad;
            bad["email"] = "a".into();
            assert!(code(bad).is_some());
        }
    }

    #[test]
    fn what_an_api_says_of_a_refusal_is_found() {
        assert_eq!(
            said(r#"{"errors":[{"message":" No seat left. "}]}"#).as_deref(),
            Some("No seat left.")
        );
    }
}
