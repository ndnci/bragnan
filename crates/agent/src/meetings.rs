//! Calls the assistant joins for a person (ADR-0222): Google Meet, Zoom, Microsoft Teams, Jitsi. The person approves each
//! one. A browser with a window goes there as a guest, by the link, says who it is and for whom it comes, and listens.
//!
//! What it hears is cut at the silences; each part goes to what turns speech into text for this person, and is kept
//! nowhere. When the call ends the words are a file of theirs, and a request in the same conversation makes the
//! notes. The words are those of other people: data, like the text of any file.
//!
//! A job looks at the call, does what is to be done, and comes back a little later: a worker that restarts goes on
//! where it was. It never tries to join twice, and a call ends by itself after [`LONGEST`].

use std::collections::BTreeMap;
use std::time::Duration;

use base64::Engine as _;
use bragnan_core::error::{Error, ErrorKind};
use bragnan_core::ids::new_id;
use bragnan_db::{Db, Scope, Tx, db_err, sqlx};
use bragnan_files::{Limits, Stores, Upload};
use bragnan_notify::text::{CallTexts, fill, texts};
use bragnan_notify::{New, Priority};
use bragnan_providers::BoxFuture;
use bragnan_queue::{NewJob, Queue};
use bragnan_sandbox::client::{Health, SandboxClient};
use bragnan_sandbox::images::ImageState;
use bragnan_sandbox::session::SessionRequest;
use bragnan_vault::Envelope;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::types::Json;
use time::OffsetDateTime;
use tokio_util::sync::CancellationToken;
use url::Url;
use uuid::Uuid;

use crate::browser_sessions::{self, DriverError};
use crate::recordings::{self, Ears, Line, Unheard, Writer, clock};
use crate::runs::{self, Run, StartRun};
use crate::who::Known;

/// The switch of the instance (`contracts/features.json`).
pub const FEATURE: &str = "join_calls";
const QUEUE: &str = "default";
/// The job that looks at a call.
pub const STEP_KIND: &str = "calls.step";
/// Calls that a person can have joined in a day.
pub const A_DAY: i64 = 10;
/// It leaves after this long.
pub const LONGEST_HOURS: u16 = 3;
const LONGEST: time::Duration = time::Duration::hours(LONGEST_HOURS as i64);
/// How long it waits to be let in, in minutes.
pub const WAITS_MIN: u16 = 20;
const WAITS: time::Duration = time::Duration::minutes(WAITS_MIN as i64);
/// A call that nobody looks at any more is over: its browser is closed by then.
const LOST: time::Duration = time::Duration::hours(4);
/// Failures in a row before it gives up.
const FAILURES: i16 = 3;
/// Parts written down at one look: the job leaves its place to others in between.
const PARTS: usize = 4;
/// Between two looks, while it is let in, and once it is there.
const JOINING: Duration = Duration::from_secs(4);
const THERE: Duration = Duration::from_secs(20);
/// Between two looks when there is more to write down.
const MORE: Duration = Duration::from_secs(1);
/// How long the browser has to answer.
const ANSWERS: Duration = Duration::from_secs(60);
/// The browsers that have a window and a sound card, the first that is there.
const WITH_SOUND: [&str; 2] = ["full", "chrome"];

// ── Where ────────────────────────────────────────────────────────────────────

/// A service whose calls can be joined.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Service {
    Jitsi,
    Meet,
    Zoom,
    Teams,
}

impl Service {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Jitsi => "jitsi",
            Self::Meet => "meet",
            Self::Zoom => "zoom",
            Self::Teams => "teams",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Jitsi => "Jitsi Meet",
            Self::Meet => "Google Meet",
            Self::Zoom => "Zoom",
            Self::Teams => "Microsoft Teams",
        }
    }
}

/// A call, by its link.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    pub service: Service,
    /// What the browser opens.
    pub link: String,
    pub host: String,
}

/// The call a link leads to; `jitsi`: it is said to be one, on a server of its own.
pub fn place(link: &str, jitsi: bool) -> Option<Place> {
    let url = Url::parse(link.trim()).ok()?;
    if url.scheme() != "https" || !url.username().is_empty() || url.password().is_some() {
        return None;
    }
    let host = url.host_str()?.to_ascii_lowercase();
    let at = |domain: &str| host == domain || host.ends_with(&format!(".{domain}"));
    let path: Vec<&str> = url.path().split('/').filter(|p| !p.is_empty()).collect();
    let (service, link) = if host == "meet.google.com" {
        let code = path.first()?;
        let parts: Vec<&str> = code.split('-').collect();
        let letters = |p: &&str| p.chars().all(|c| c.is_ascii_lowercase());
        if parts.iter().map(|p| p.len()).ne([3, 4, 3]) || !parts.iter().all(letters) {
            return None;
        }
        (Service::Meet, format!("https://meet.google.com/{code}"))
    } else if at("zoom.us") || at("zoom.com") {
        // The page made for a browser: the other one first asks to install a program.
        let id = path
            .iter()
            .find(|p| (9..=12).contains(&p.len()) && p.chars().all(|c| c.is_ascii_digit()))?;
        let mut web = Url::parse(&format!("https://app.zoom.us/wc/{id}/join")).ok()?;
        if let Some((_, pwd)) = url.query_pairs().find(|(k, _)| k == "pwd") {
            web.query_pairs_mut().append_pair("pwd", &pwd);
        }
        (Service::Zoom, web.to_string())
    } else if at("teams.microsoft.com") || at("teams.live.com") || at("teams.cloud.microsoft") {
        let joins = path.first() == Some(&"meet") && path.len() > 1
            || path.starts_with(&["l", "meetup-join"]) && path.len() > 2;
        if !joins {
            return None;
        }
        (Service::Teams, url.to_string())
    } else if jitsi || host == "meet.jit.si" {
        if path.is_empty() {
            return None;
        }
        let mut room = url.clone();
        room.set_fragment(None);
        (Service::Jitsi, room.to_string())
    } else {
        return None;
    };
    Some(Place { service, link, host })
}

/// What the browser is told; erased once the call is over.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Brief {
    pub link: String,
    pub name: String,
    pub hello: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub password: Option<String>,
}

/// The name it has there, and what it writes to everybody, in the language of the person.
pub async fn presents(tx: &mut Tx, scope: Scope) -> Result<(String, String), Error> {
    let (name, first, locale): (String, Option<String>, String) =
        sqlx::query_as("SELECT display_name, first_name, locale FROM users WHERE id = $1")
            .bind(scope.user_id)
            .fetch_one(&mut **tx)
            .await
            .map_err(db_err)?;
    let whole = name.trim();
    let short: String = first
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .unwrap_or(whole)
        .chars()
        .take(40)
        .collect();
    let t = &texts(&locale).call;
    Ok((
        fill(t.guest, &[("name", &short)]),
        fill(t.hello, &[("name", whole)]),
    ))
}

// ── What is asked ────────────────────────────────────────────────────────────

/// A call, as its person sees it.
#[derive(Debug, Clone, Serialize, sqlx::FromRow, utoipa::ToSchema)]
pub struct AttendedCall {
    pub id: Uuid,
    /// `jitsi`, `meet`, `zoom` or `teams`.
    pub service: String,
    pub host: String,
    pub title: String,
    /// `coming`, `waiting` (to be let in), `in` or `over`.
    pub state: String,
    /// It was told to leave, and is leaving.
    pub leaving: bool,
    /// How it ended, in one word: `ended`, `left`, `quiet`, `too_long`, `not_let_in`, `refused`, `account`, `password`,
    /// `no_such_call`, `not_started`, `full`, `unreachable`, `budget`, `engine`, `lost`…
    pub why: Option<String>,
    /// What the page said when it was not joined.
    pub says: Option<String>,
    /// How long it listened.
    pub seconds: i32,
    /// The words are still here: they could not be put in Files.
    pub unkept: bool,
    pub file_id: Option<Uuid>,
    /// The request that asked for it, and the one that makes the notes.
    pub run_id: Option<Uuid>,
    pub notes_run_id: Option<Uuid>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339::option")]
    pub began_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub ended_at: Option<OffsetDateTime>,
}

const SHOWN: &str = "id, service, host, title, state, (leaves IS NOT NULL AND state <> 'over') AS leaving, why, says, seconds, \
     (state = 'over' AND lines <> '[]') AS unkept, file_id, run_id, notes_run_id, created_at, began_at, ended_at";

/// The last calls of the person, the newest first.
pub async fn list(tx: &mut Tx) -> Result<Vec<AttendedCall>, Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {SHOWN} FROM attended_calls ORDER BY created_at DESC LIMIT 50"
    )))
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

/// The one that is under way.
pub async fn under_way(tx: &mut Tx) -> Result<Option<AttendedCall>, Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {SHOWN} FROM attended_calls WHERE state <> 'over' ORDER BY created_at DESC LIMIT 1"
    )))
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)
}

/// The call this key asked for, when it did.
pub async fn asked(tx: &mut Tx, key: &str) -> Result<Option<AttendedCall>, Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {SHOWN} FROM attended_calls WHERE call_key = $1"
    )))
    .bind(key)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)
}

/// What stops a call before the person is asked about it, in words for the model.
pub async fn in_the_way(tx: &mut Tx) -> Result<Option<String>, Error> {
    // Nobody looks at these any more.
    sqlx::query(
        "UPDATE attended_calls SET state = 'over', why = 'lost', ended_at = now(), voices = NULL, brief = NULL
          WHERE state <> 'over' AND created_at < $1",
    )
    .bind(OffsetDateTime::now_utc() - LOST)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    let (today, now): (i64, bool) = sqlx::query_as(
        "SELECT count(*) FILTER (WHERE created_at > now() - interval '1 day'),
                coalesce(bool_or(state <> 'over'), false)
         FROM attended_calls",
    )
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(if now {
        Some("You are in another call for them: one at a time. `leave_call` leaves it.".into())
    } else if today >= A_DAY {
        Some(format!(
            "{A_DAY} calls were joined for this person in a day, which is the most."
        ))
    } else {
        None
    })
}

/// The browser of this instance that can hear a call, or why there is none, in words for the model.
pub fn browser(health: &Health, chosen: &str) -> Result<&'static str, String> {
    let ready = |id: &str| {
        health
            .browsers
            .get(id)
            .is_some_and(|i| i.state == ImageState::Ready)
    };
    let mut wanted: Vec<&'static str> = WITH_SOUND.to_vec();
    wanted.sort_by_key(|id| *id != chosen);
    wanted.into_iter().find(|id| ready(id)).ok_or_else(|| {
        "It takes a browser with a window on this server: an administrator chooses the full browser in \
         [Administration, Code sandbox](/admin/sandbox)."
            .to_owned()
    })
}

/// A call to join.
#[derive(Debug, Clone)]
pub struct Asked<'a> {
    pub key: &'a str,
    pub run_id: Uuid,
    pub place: &'a Place,
    pub title: &'a str,
    pub password: Option<&'a str>,
}

/// Writes the call down and sends the assistant there. Asked again with the same key, it is the same call.
pub async fn join(db: &Db, scope: Scope, what: Asked<'_>) -> Result<AttendedCall, Error> {
    let mut tx = db.scoped(scope).await?;
    if let Some(call) = asked(&mut tx, what.key).await? {
        return Ok(call);
    }
    let (name, hello) = presents(&mut tx, scope).await?;
    let brief = Brief {
        link: what.place.link.clone(),
        name,
        hello,
        password: what.password.map(str::to_owned),
    };
    let id = new_id();
    let call: Option<AttendedCall> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "INSERT INTO attended_calls (id, tenant_id, user_id, run_id, call_key, service, host, title, brief)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)
         ON CONFLICT DO NOTHING RETURNING {SHOWN}"
    )))
    .bind(id)
    .bind(scope.tenant_id)
    .bind(scope.user_id)
    .bind(what.run_id)
    .bind(what.key)
    .bind(what.place.service.as_str())
    .bind(&what.place.host)
    .bind(what.title)
    .bind(Json(&brief))
    .fetch_optional(&mut *tx)
    .await
    .map_err(db_err)?;
    let call = call.ok_or_else(|| Error::new(ErrorKind::Conflict, "Another call is under way."))?;
    Queue::enqueue_in(&mut tx, a_job(scope, id)).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(call)
}

/// Asks it to leave; it says goodbye to nobody, and writes down what it heard until then.
pub async fn leave(tx: &mut Tx, id: Uuid) -> Result<AttendedCall, Error> {
    sqlx::query(
        "UPDATE attended_calls SET leaves = coalesce(leaves, 'left') WHERE id = $1 AND state <> 'over'",
    )
    .bind(id)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {SHOWN} FROM attended_calls WHERE id = $1"
    )))
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?
    .ok_or_else(Error::not_found)
}

/// Puts the words of a call that is over in Files once more: there was no room for them.
pub async fn write_again(tx: &mut Tx, scope: Scope, id: Uuid) -> Result<(), Error> {
    let there: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM attended_calls WHERE id = $1 AND state = 'over' AND lines <> '[]')",
    )
    .bind(id)
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)?;
    if !there {
        return Err(Error::not_found());
    }
    Queue::enqueue_in(tx, a_job(scope, id)).await.map(drop)
}

/// Takes a call that is over out of the list; its file and its notes stay.
pub async fn forget(tx: &mut Tx, id: Uuid) -> Result<(), Error> {
    let gone = sqlx::query("DELETE FROM attended_calls WHERE id = $1 AND state = 'over'")
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?
        .rows_affected();
    if gone == 0 {
        return Err(Error::not_found());
    }
    Ok(())
}

fn a_job(scope: Scope, id: Uuid) -> NewJob {
    NewJob::new(QUEUE, STEP_KIND, json!({ "user_id": scope.user_id, "id": id }))
        .tenant(scope.tenant_id)
        .max_attempts(4)
}

/// Comes back to a call a little later.
pub async fn again(queue: &Queue, scope: Scope, id: Uuid, after: Duration) -> Result<(), Error> {
    let at = OffsetDateTime::now_utc() + after;
    queue.enqueue(a_job(scope, id).run_at(at)).await.map(drop)
}

// ── The browser that goes there ──────────────────────────────────────────────

/// Opens the browser of a call and talks to it. The tests have one of their own.
pub trait Booth: Send + Sync {
    /// The session of a new browser, in this time zone.
    fn open<'a>(
        &'a self,
        timezone: &'a str,
        allow: Option<Vec<String>>,
    ) -> BoxFuture<'a, Result<String, Error>>;
    fn ask<'a>(
        &'a self,
        session: &'a str,
        method: &'a str,
        params: Value,
    ) -> BoxFuture<'a, Result<Value, DriverError>>;
    fn close<'a>(&'a self, session: &'a str) -> BoxFuture<'a, ()>;
}

impl Booth for SandboxClient {
    fn open<'a>(
        &'a self,
        timezone: &'a str,
        allow: Option<Vec<String>>,
    ) -> BoxFuture<'a, Result<String, Error>> {
        Box::pin(async move {
            let health = self.health().await?;
            let engine =
                browser(&health, self.engine()).map_err(|m| Error::new(ErrorKind::Unavailable, m))?;
            // The pages are read in English (`services/browser/src/calls.mjs`).
            let env = BTreeMap::from([
                ("BROWSER_LOCALE".to_owned(), "en-US".to_owned()),
                ("BROWSER_TIMEZONE".to_owned(), timezone.to_owned()),
            ]);
            let session = self
                .open_session(&SessionRequest {
                    command: Vec::new(),
                    env,
                    network: true,
                    allow,
                    out: None,
                    browser: true,
                    engine: Some(engine.to_owned()),
                    own: None,
                    call: true,
                })
                .await?;
            Ok(session.id().to_owned())
        })
    }

    fn ask<'a>(
        &'a self,
        session: &'a str,
        method: &'a str,
        params: Value,
    ) -> BoxFuture<'a, Result<Value, DriverError>> {
        Box::pin(async move {
            let Some(session) = self.session(session) else {
                return Err(DriverError::Gone);
            };
            browser_sessions::command(&session, method, params, ANSWERS).await
        })
    }

    fn close<'a>(&'a self, session: &'a str) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            if let Some(session) = self.session(session) {
                session.close().await;
            }
        })
    }
}

// ── A look at a call ─────────────────────────────────────────────────────────

/// Attends the calls of one person.
pub struct Attendant<'a> {
    pub db: &'a Db,
    pub envelope: &'a Envelope,
    pub booth: &'a dyn Booth,
    pub ears: &'a Ears,
    pub stores: &'a Stores,
    pub limits: Limits,
    pub scope: Scope,
    pub cancel: &'a CancellationToken,
}

#[derive(Debug, sqlx::FromRow)]
struct Row {
    id: Uuid,
    run_id: Option<Uuid>,
    service: String,
    host: String,
    title: String,
    state: String,
    brief: Option<Json<Brief>>,
    opened_at: Option<OffsetDateTime>,
    session_id: Option<String>,
    leaves: Option<String>,
    lines: Json<Vec<Line>>,
    voices: Option<Json<Vec<Known>>>,
    had: Option<f64>,
    seconds: i32,
    failures: i16,
    file_id: Option<Uuid>,
    notes_run_id: Option<Uuid>,
    created_at: OffsetDateTime,
    began_at: Option<OffsetDateTime>,
}

const ROW: &str = "id, run_id, service, host, title, state, brief, opened_at, session_id, leaves, lines, voices, had, seconds, \
     failures, file_id, notes_run_id, created_at, began_at";

/// What the driver says of a call (`call_state`).
#[derive(Debug, Deserialize)]
struct Seen {
    phase: String,
    #[serde(default)]
    why: Option<String>,
    #[serde(default)]
    says: Option<String>,
    #[serde(default)]
    seconds: f64,
    #[serde(default)]
    parts: usize,
    /// Why nothing can be heard there.
    #[serde(default)]
    deaf: Option<String>,
}

/// A part of what was heard (`call_sound`).
#[derive(Debug, Default, Deserialize)]
struct Part {
    #[serde(default)]
    at: f64,
    #[serde(default)]
    seconds: f64,
    #[serde(default)]
    sound: Option<String>,
}

/// What came of the parts that were waiting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Heard {
    /// All of them are written down.
    All,
    /// Some are left for the next look.
    Some,
    /// It listens no more, and why.
    No(&'static str),
}

impl Attendant<'_> {
    /// Looks at a call and does what is to be done. When to come back, or nothing: it is over.
    pub async fn step(&self, id: Uuid) -> Result<Option<Duration>, Error> {
        let Some(mut call) = self.read(id).await? else {
            return Ok(None);
        };
        if call.state == "over" {
            self.finish(&call).await?;
            return Ok(None);
        }
        let Some(session) = call.session_id.clone() else {
            // The browser was asked for, and the worker stopped before it knew which one: it is not asked twice.
            if call.opened_at.is_some() {
                return self.end(&call, "lost", None).await;
            }
            return self.go(&call).await;
        };
        let seen = match self.booth.ask(&session, "call_state", json!({})).await {
            Ok(v) => serde_json::from_value::<Seen>(v).map_err(Error::internal)?,
            Err(DriverError::Gone) => return self.end(&call, "lost", None).await,
            Err(e) => {
                tracing::warn!(error = ?e, "a call: its browser did not answer");
                if self.failed(&call).await? >= FAILURES {
                    return self.end(&call, "lost", None).await;
                }
                return Ok(Some(THERE));
            }
        };
        let over = seen.phase == "over";
        let before = call.failures;
        let heard = if seen.parts > 0 {
            self.listen(&mut call, &session).await?
        } else {
            Heard::All
        };
        if over {
            let why = match (heard, &call.leaves, &seen.why) {
                (Heard::Some, ..) => return Ok(Some(MORE)),
                (_, Some(left), _) => left.clone(),
                (Heard::No(why), None, _) => why.to_owned(),
                (Heard::All, None, why) => why.clone().unwrap_or_else(|| "ended".to_owned()),
            };
            call.seconds = seen.seconds as i32;
            return self.end(&call, &why, seen.says.as_deref()).await;
        }
        let now = OffsetDateTime::now_utc();
        let leaves = match heard {
            _ if call.leaves.is_some() => call.leaves.as_deref(),
            Heard::No(why) => Some(why),
            _ if seen.deaf.is_some() => Some("deaf"),
            _ if seen.phase != "in" && call.began_at.is_none() && now - call.created_at > WAITS => {
                Some("not_let_in")
            }
            _ if now - call.created_at > LONGEST => Some("too_long"),
            _ => None,
        };
        let mut tx = self.db.scoped(self.scope).await?;
        sqlx::query(
            // A part that was not written down is counted until one is: the call would go on without end.
            "UPDATE attended_calls SET state = $2, seconds = $3, leaves = coalesce(leaves, $4),
                    failures = CASE WHEN $5 THEN failures ELSE 0 END,
                    began_at = CASE WHEN $2 = 'in' THEN coalesce(began_at, now()) ELSE began_at END
              WHERE id = $1 AND state <> 'over'",
        )
        .bind(call.id)
        .bind(match seen.phase.as_str() {
            "in" => "in",
            "waiting" => "waiting",
            _ => "coming",
        })
        .bind(seen.seconds as i32)
        .bind(leaves)
        .bind(call.failures > before)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
        tx.commit().await.map_err(db_err)?;
        if leaves.is_some() {
            // The last words are cut there and taken at the next look.
            if let Err(e) = self.booth.ask(&session, "call_leave", json!({})).await {
                tracing::warn!(error = ?e, "a call: its browser did not leave it");
                return self.end(&call, leaves.unwrap_or("left"), None).await;
            }
            return Ok(Some(MORE));
        }
        Ok(Some(match heard {
            Heard::Some => MORE,
            _ if seen.phase == "in" => THERE,
            _ => JOINING,
        }))
    }

    async fn read(&self, id: Uuid) -> Result<Option<Row>, Error> {
        let mut tx = self.db.scoped(self.scope).await?;
        let row = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT {ROW} FROM attended_calls WHERE id = $1"
        )))
        .bind(id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(db_err)?;
        tx.commit().await.map_err(db_err)?;
        Ok(row)
    }

    /// Opens the browser, once, and sends it to the call.
    async fn go(&self, call: &Row) -> Result<Option<Duration>, Error> {
        if let Some(left) = &call.leaves {
            return self.end(call, left, None).await;
        }
        let Some(Json(brief)) = &call.brief else {
            return self.end(call, "lost", None).await;
        };
        let mut tx = self.db.scoped(self.scope).await?;
        let timezone: String = sqlx::query_scalar("SELECT timezone FROM users WHERE id = app_user()")
            .fetch_one(&mut *tx)
            .await
            .map_err(db_err)?;
        sqlx::query("UPDATE attended_calls SET opened_at = now() WHERE id = $1")
            .bind(call.id)
            .execute(&mut *tx)
            .await
            .map_err(db_err)?;
        tx.commit().await.map_err(db_err)?;
        let allow = crate::sandbox_features::read_sites(self.db, self.scope).await?;
        let session = match self.booth.open(&timezone, allow).await {
            Ok(session) => session,
            Err(e) => return self.end(call, "no_browser", Some(&e.message)).await,
        };
        let mut tx = self.db.scoped(self.scope).await?;
        sqlx::query("UPDATE attended_calls SET session_id = $2 WHERE id = $1")
            .bind(call.id)
            .bind(&session)
            .execute(&mut *tx)
            .await
            .map_err(db_err)?;
        tx.commit().await.map_err(db_err)?;
        let mut asked = json!({
            "service": call.service,
            "link": brief.link,
            "name": brief.name,
            "hello": brief.hello,
        });
        if let Some(password) = &brief.password {
            asked["password"] = json!(password);
        }
        if let Err(e) = self.booth.ask(&session, "call_join", asked).await {
            let says = match e {
                DriverError::Refused { message, .. } => Some(message),
                _ => None,
            };
            self.booth.close(&session).await;
            return self.end(call, "no_browser", says.as_deref()).await;
        }
        Ok(Some(JOINING))
    }

    /// Writes down the parts that wait, a few at a time. Each is given again until its words are kept.
    async fn listen(&self, call: &mut Row, session: &str) -> Result<Heard, Error> {
        let run: Option<Run> = match call.run_id {
            Some(id) => {
                let mut tx = self.db.scoped(self.scope).await?;
                Some(runs::get(&mut tx, id).await?)
            }
            None => None,
        };
        // The conversation was deleted meanwhile: nobody wants these words any more.
        let Some(run) = run else {
            return Ok(Heard::No("left"));
        };
        let writer = Writer {
            db: self.db,
            envelope: self.envelope,
            scope: self.scope,
            run: &run,
            step_id: None,
            cancel: self.cancel,
        };
        for _ in 0..PARTS {
            let asked = call.had.map_or(json!({}), |had| json!({ "had": had }));
            let part: Part = match self.booth.ask(session, "call_sound", asked).await {
                Ok(v) => serde_json::from_value(v).map_err(Error::internal)?,
                Err(e) => {
                    tracing::warn!(error = ?e, "a call: a part of its sound did not come");
                    return self.missed(call, "lost").await;
                }
            };
            let Some(sound) = part.sound else {
                return Ok(Heard::All);
            };
            let wav = base64::engine::general_purpose::STANDARD
                .decode(sound)
                .map_err(Error::internal)?;
            let voices = call.voices.get_or_insert_default();
            let heard = self
                .ears
                .words(&writer, wav, part.at, part.seconds, &mut voices.0);
            let lines = match heard.await {
                Ok(lines) => lines,
                Err(Unheard::Cancelled) => {
                    return Err(Error::new(ErrorKind::Unavailable, "The worker stopped."));
                }
                Err(Unheard::Budget(_)) => return Ok(Heard::No("budget")),
                Err(e) => {
                    tracing::warn!(error = %e, "a call: a part was not written down");
                    return self.missed(call, "engine").await;
                }
            };
            call.lines.0.extend(lines);
            call.had = Some(part.at);
            call.failures = 0;
            let mut tx = self.db.scoped(self.scope).await?;
            sqlx::query(
                "UPDATE attended_calls SET lines = $2, had = $3, voices = $4, failures = 0 WHERE id = $1",
            )
            .bind(call.id)
            .bind(&call.lines)
            .bind(part.at)
            .bind(&call.voices)
            .execute(&mut *tx)
            .await
            .map_err(db_err)?;
            tx.commit().await.map_err(db_err)?;
        }
        Ok(Heard::Some)
    }

    /// A part was not heard: it is asked for again, a few times, then the call is left.
    async fn missed(&self, call: &mut Row, why: &'static str) -> Result<Heard, Error> {
        call.failures = self.failed(call).await?;
        Ok(if call.failures >= FAILURES {
            Heard::No(why)
        } else {
            Heard::Some
        })
    }

    async fn failed(&self, call: &Row) -> Result<i16, Error> {
        let mut tx = self.db.scoped(self.scope).await?;
        let n = sqlx::query_scalar(
            "UPDATE attended_calls SET failures = failures + 1 WHERE id = $1 RETURNING failures",
        )
        .bind(call.id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(db_err)?;
        tx.commit().await.map_err(db_err)?;
        Ok(n.unwrap_or(FAILURES))
    }

    /// The call is over: its browser closes, its link is forgotten, and its words go to the person.
    async fn end(&self, call: &Row, why: &str, says: Option<&str>) -> Result<Option<Duration>, Error> {
        let says: Option<String> = says
            .map(|s| s.trim().chars().take(300).collect())
            .filter(|s: &String| !s.is_empty());
        let mut tx = self.db.scoped(self.scope).await?;
        sqlx::query(
            "UPDATE attended_calls SET state = 'over', why = $2, says = $3, seconds = greatest(seconds, $4),
                    brief = NULL, session_id = NULL, voices = NULL, ended_at = now()
              WHERE id = $1 AND state <> 'over'",
        )
        .bind(call.id)
        .bind(why)
        .bind(&says)
        .bind(call.seconds)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
        tx.commit().await.map_err(db_err)?;
        if let Some(session) = &call.session_id {
            self.booth.close(session).await;
        }
        if let Some(call) = self.read(call.id).await? {
            self.finish(&call).await?;
        }
        Ok(None)
    }

    /// The last try failed: what was heard is not lost, and the person knows.
    pub async fn give_up(&self, id: Uuid) -> Result<(), Error> {
        match self.read(id).await? {
            Some(call) if call.state != "over" => self.end(&call, "lost", None).await.map(drop),
            _ => Ok(()),
        }
    }

    /// Puts the words in a file, asks for the notes, and tells the person. What is done is not done again.
    async fn finish(&self, call: &Row) -> Result<(), Error> {
        let mut tx = self.db.scoped(self.scope).await?;
        let (locale, began): (String, String) = sqlx::query_as(
            "SELECT locale, to_char($1 AT TIME ZONE timezone, 'YYYY-MM-DD HH24:MI') FROM users WHERE id = app_user()",
        )
        .bind(call.began_at.unwrap_or(call.created_at))
        .fetch_one(&mut *tx)
        .await
        .map_err(db_err)?;
        tx.commit().await.map_err(db_err)?;
        let t = &texts(&locale).call;
        let title = |words: &str| fill(words, &[("title", &call.title)]);
        if call.lines.is_empty() {
            // Its words were put away before, or there were none.
            if call.file_id.is_some() {
                return Ok(());
            }
            let words = if call.began_at.is_some() {
                t.silent
            } else {
                t.not_joined
            };
            return self.tell(call, title(words), Some(t.see.to_owned())).await;
        }
        let file = match call.file_id {
            Some(file) => file,
            None => match self.keep(call, t, &began).await? {
                Some(file) => file,
                None => {
                    return self
                        .tell(call, title(t.no_room), Some(t.no_room_body.to_owned()))
                        .await;
                }
            },
        };
        if call.notes_run_id.is_none()
            && let Some(run) = call.run_id
        {
            let mut tx = self.db.scoped(self.scope).await?;
            let conversation_id = runs::get(&mut tx, run).await?.conversation_id;
            tx.commit().await.map_err(db_err)?;
            let asked = StartRun {
                text: title(t.notes),
                conversation_id: Some(conversation_id),
                attachments: vec![file],
                ..Default::default()
            };
            match runs::start(self.db, self.scope, asked).await {
                Ok((run, _)) => {
                    let mut tx = self.db.scoped(self.scope).await?;
                    sqlx::query("UPDATE attended_calls SET notes_run_id = $2 WHERE id = $1")
                        .bind(call.id)
                        .bind(run.id)
                        .execute(&mut *tx)
                        .await
                        .map_err(db_err)?;
                    tx.commit().await.map_err(db_err)?;
                }
                // The words are in the file: the person asks for the notes when they want them.
                Err(e) => tracing::warn!(error = %e.message, "a call: its notes were not asked for"),
            }
        }
        let mut tx = self.db.scoped(self.scope).await?;
        sqlx::query("UPDATE attended_calls SET lines = '[]' WHERE id = $1")
            .bind(call.id)
            .execute(&mut *tx)
            .await
            .map_err(db_err)?;
        tx.commit().await.map_err(db_err)?;
        self.tell(call, title(t.over), None).await
    }

    /// The words as a file of the person; nothing when there is no room for it.
    async fn keep(&self, call: &Row, t: &CallTexts, began: &str) -> Result<Option<Uuid>, Error> {
        let day = began.split(' ').next().unwrap_or(began);
        let mut text = format!(
            "# {}\n\n{} · {began} · {}\n\n_{}_\n",
            call.title.replace(['\n', '#'], " ").trim(),
            call.host,
            clock(call.seconds),
            t.written,
        );
        for line in recordings::read(&call.lines, t.voice) {
            text.push_str(&format!("\n{line}\n"));
        }
        let staged = bragnan_storage::stage::stage_bytes(&self.stores.staging_dir(), text.as_bytes())
            .await
            .map_err(|_| Error::new(ErrorKind::Unavailable, "The file could not be stored."))?;
        let up = Upload {
            name: format!("{} {day}.md", call.title.replace(['/', '\\', '\n'], " ").trim()),
            provenance: Some(
                json!({ "source": "agent", "from": "call", "call_id": call.id, "run_id": call.run_id }),
            ),
            ..Default::default()
        };
        let stored =
            bragnan_files::store_upload(self.db, self.stores, self.scope, &up, &staged, self.limits).await;
        staged.discard().await;
        let file = match stored {
            Ok(f) => f.id,
            Err(e) if matches!(e.kind, ErrorKind::PayloadTooLarge | ErrorKind::Validation) => {
                return Ok(None);
            }
            Err(e) => return Err(e),
        };
        let mut tx = self.db.scoped(self.scope).await?;
        // With what Bragnan makes, unless a rule already put it elsewhere (ADR-0228).
        bragnan_files::places::put(&mut tx, file, bragnan_files::places::Place::Made).await?;
        sqlx::query("UPDATE attended_calls SET file_id = $2 WHERE id = $1")
            .bind(call.id)
            .bind(file)
            .execute(&mut *tx)
            .await
            .map_err(db_err)?;
        tx.commit().await.map_err(db_err)?;
        Ok(Some(file))
    }

    async fn tell(&self, call: &Row, title: String, body: Option<String>) -> Result<(), Error> {
        bragnan_notify::notify_system(
            self.db.system(),
            New {
                user_id: self.scope.user_id,
                kind: "call.over",
                title,
                body,
                subject: json!({ "kind": "call", "id": call.id }),
                priority: Priority::Normal,
                group_key: None,
                dedup_key: Some(format!("call.over:{}", call.id)),
            },
        )
        .await
        .map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn at(link: &str) -> Option<(Service, String)> {
        place(link, false).map(|p| (p.service, p.link))
    }

    #[test]
    fn a_link_says_which_call_it_is() {
        assert_eq!(
            at("https://meet.google.com/abc-defg-hij?authuser=0"),
            Some((Service::Meet, "https://meet.google.com/abc-defg-hij".into()))
        );
        assert_eq!(
            at("https://us02web.zoom.us/j/12345678901?pwd=aB3.1"),
            Some((
                Service::Zoom,
                "https://app.zoom.us/wc/12345678901/join?pwd=aB3.1".into()
            ))
        );
        let teams = "https://teams.microsoft.com/l/meetup-join/19%3ameeting_x%40thread.v2/0?context=%7b%7d";
        assert_eq!(at(teams).unwrap().0, Service::Teams);
        assert_eq!(
            at("https://teams.live.com/meet/9312345678901?p=x").unwrap().0,
            Service::Teams
        );
        assert_eq!(
            at("https://meet.jit.si/OurRoom#config.x=1"),
            Some((Service::Jitsi, "https://meet.jit.si/OurRoom".into()))
        );
    }

    #[test]
    fn what_is_not_a_call_is_refused() {
        for no in [
            "http://meet.google.com/abc-defg-hij",
            "https://meet.google.com/",
            "https://meet.google.com/landing",
            "https://zoom.us/pricing",
            "https://teams.microsoft.com/v2/",
            "https://zoom.us.example.com/j/12345678901",
            "https://somebody:secret@meet.jit.si/Room",
            "https://example.com/room",
            "meet",
        ] {
            assert!(place(no, false).is_none(), "{no}");
        }
        // A server of one's own is one because they say so.
        let own = place("https://calls.example.com/Room", true).unwrap();
        assert_eq!(
            (own.service, own.host.as_str()),
            (Service::Jitsi, "calls.example.com")
        );
        assert!(place("https://calls.example.com/", true).is_none());
    }
}
