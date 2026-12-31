#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Calls the assistant joins (ADR-0222), against PostgreSQL, with a browser that is only told and the offline model.

mod common;

use std::collections::VecDeque;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use base64::Engine as _;
use bragnan_agent::browser_sessions::DriverError;
use bragnan_agent::meetings::{self, Asked, Attendant, AttendedCall, Booth};
use bragnan_agent::recordings::{Ears, Measured, Sound, Unheard};
use bragnan_agent::voice::Means;
use bragnan_core::config::Mode;
use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::testing::fresh_db;
use bragnan_db::{Db, Scope, sqlx};
use bragnan_files::{Limits, Stores};
use bragnan_providers::BoxFuture;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use common::{env, run_job, seed};

/// Nothing here is a recording.
struct NoFile;

impl Sound for NoFile {
    fn measure<'a>(&'a self, _: &'a Path) -> BoxFuture<'a, Result<Measured, Unheard>> {
        Box::pin(async { Err(Unheard::Unreadable("no file".into())) })
    }
    fn cut<'a>(&'a self, _: &'a Path, _: f64, _: f64) -> BoxFuture<'a, Result<Vec<u8>, Unheard>> {
        Box::pin(async { Err(Unheard::Unreadable("no file".into())) })
    }
}

/// A browser in a call: where it says it is, and what it heard that nobody took yet.
#[derive(Default)]
struct Room {
    phase: &'static str,
    why: Option<&'static str>,
    parts: VecDeque<f64>,
    opened: usize,
    closed: usize,
    joined: Option<Value>,
    opens: bool,
    gone: bool,
}

#[derive(Default)]
struct There(Mutex<Room>);

impl There {
    fn new(phase: &'static str, parts: &[f64]) -> Self {
        Self(Mutex::new(Room {
            phase,
            parts: parts.iter().copied().collect(),
            opens: true,
            ..Room::default()
        }))
    }
    fn change(&self, f: impl FnOnce(&mut Room)) {
        f(&mut self.0.lock().unwrap());
    }
    fn is<T>(&self, f: impl FnOnce(&Room) -> T) -> T {
        f(&self.0.lock().unwrap())
    }
}

impl Booth for There {
    fn open<'a>(&'a self, _: &'a str, _: Option<Vec<String>>) -> BoxFuture<'a, Result<String, Error>> {
        Box::pin(async {
            let mut room = self.0.lock().unwrap();
            room.opened += 1;
            if room.opens {
                Ok("booth".to_owned())
            } else {
                Err(Error::new(ErrorKind::Unavailable, "No room for a browser."))
            }
        })
    }

    fn ask<'a>(
        &'a self,
        session: &'a str,
        method: &'a str,
        params: Value,
    ) -> BoxFuture<'a, Result<Value, DriverError>> {
        Box::pin(async move {
            assert_eq!(session, "booth");
            let mut room = self.0.lock().unwrap();
            if room.gone {
                return Err(DriverError::Gone);
            }
            Ok(match method {
                "call_join" => {
                    room.joined = Some(params);
                    json!({})
                }
                "call_state" => {
                    json!({ "phase": room.phase, "why": room.why, "seconds": 130.4, "parts": room.parts.len() })
                }
                "call_sound" => {
                    if params["had"]
                        .as_f64()
                        .is_some_and(|had| room.parts.front() == Some(&had))
                    {
                        room.parts.pop_front();
                    }
                    let sound = base64::engine::general_purpose::STANDARD.encode(b"RIFF....WAVE");
                    match room.parts.front() {
                        Some(at) => json!({ "at": at, "seconds": 60.0, "sound": sound }),
                        None => json!({}),
                    }
                }
                "call_leave" => {
                    room.phase = "over";
                    room.why = Some("left");
                    json!({})
                }
                other => panic!("unknown: {other}"),
            })
        })
    }

    fn close<'a>(&'a self, _: &'a str) -> BoxFuture<'a, ()> {
        Box::pin(async { self.0.lock().unwrap().closed += 1 })
    }
}

struct World {
    db: Db,
    me: Scope,
    run: Uuid,
    stores: Arc<Stores>,
    ears: Ears,
}

const LINK: &str = "https://meet.google.com/abc-defg-hij";

impl World {
    async fn new() -> Self {
        let db = fresh_db().await;
        let me = seed(&db, Uuid::now_v7(), "ada@example.test", true).await;
        let run = run_job(&db, me, "Join my meeting").await.run_id;
        let dir = std::env::temp_dir().join(format!("bragnan-calls-{}", Uuid::now_v7()));
        std::fs::create_dir_all(&dir).unwrap();
        Self {
            stores: Stores::new(env(), dir),
            ears: Ears::new(Arc::new(NoFile), Means::new(Mode::Test, None)),
            db,
            me,
            run,
        }
    }

    async fn join(&self, key: &str) -> Result<AttendedCall, Error> {
        let place = meetings::place(LINK, false).unwrap();
        let asked = Asked {
            key,
            run_id: self.run,
            place: &place,
            title: "Weekly meeting",
            password: None,
        };
        meetings::join(&self.db, self.me, asked).await
    }

    /// One look of the job, with a quota of this many bytes.
    async fn look_with(
        &self,
        there: &There,
        id: Uuid,
        quota: Option<u64>,
    ) -> Result<Option<Duration>, Error> {
        let (envelope, cancel) = (env(), CancellationToken::new());
        Attendant {
            db: &self.db,
            envelope: &envelope,
            booth: there,
            ears: &self.ears,
            stores: &self.stores,
            limits: Limits {
                default_quota: quota,
                scanning: false,
            },
            scope: self.me,
            cancel: &cancel,
        }
        .step(id)
        .await
    }

    async fn look(&self, there: &There, id: Uuid) -> Option<Duration> {
        self.look_with(there, id, None).await.unwrap()
    }

    /// Looks until it is over; how many times.
    async fn to_the_end(&self, there: &There, id: Uuid) -> usize {
        for n in 1..40 {
            if self.look(there, id).await.is_none() {
                return n;
            }
        }
        panic!("the call never ends");
    }

    async fn call(&self, id: Uuid) -> AttendedCall {
        let mut tx = self.db.scoped(self.me).await.unwrap();
        let all = meetings::list(&mut tx).await.unwrap();
        all.into_iter().find(|c| c.id == id).unwrap()
    }

    async fn told(&self) -> Vec<String> {
        sqlx::query_scalar("SELECT title FROM notifications WHERE kind = 'call.over' ORDER BY created_at")
            .fetch_all(self.db.system())
            .await
            .unwrap()
    }

    async fn column(&self, id: Uuid, name: &str) -> Option<String> {
        sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT {name}::text FROM attended_calls WHERE id = $1"
        )))
        .bind(id)
        .fetch_one(self.db.system())
        .await
        .unwrap()
    }
}

#[tokio::test]
async fn a_call_is_joined_heard_and_becomes_a_file_and_notes() {
    let w = World::new().await;
    let call = w.join("one").await.unwrap();
    // The same request asked again joins nothing twice; another call waits for its turn.
    assert_eq!(w.join("one").await.unwrap().id, call.id);
    assert_eq!(w.join("two").await.unwrap_err().kind, ErrorKind::Conflict);

    let there = There::new("coming", &[]);
    assert!(w.look(&there, call.id).await.is_some());
    let told = there.is(|r| r.joined.clone()).unwrap();
    assert_eq!(
        (told["service"].as_str(), told["link"].as_str()),
        (Some("meet"), Some(LINK))
    );
    assert!(told["name"].as_str().unwrap().contains("AI"), "{told}");
    assert!(told["hello"].as_str().unwrap().contains("takes notes"), "{told}");

    there.change(|r| r.phase = "waiting");
    w.look(&there, call.id).await;
    assert_eq!(w.call(call.id).await.state, "waiting");
    // More parts than one look writes down.
    there.change(|r| {
        r.phase = "in";
        r.parts = (0..6).map(|i| f64::from(i) * 60.0).collect();
    });
    w.look(&there, call.id).await;
    let now = w.call(call.id).await;
    assert_eq!(
        (now.state.as_str(), now.seconds, now.began_at.is_some()),
        ("in", 130, true)
    );

    there.change(|r| (r.phase, r.why) = ("over", Some("ended")));
    w.to_the_end(&there, call.id).await;
    let over = w.call(call.id).await;
    assert_eq!(
        (over.state.as_str(), over.why.as_deref()),
        ("over", Some("ended"))
    );
    assert!(!over.unkept);
    assert_eq!(there.is(|r| (r.opened, r.closed, r.parts.len())), (1, 1, 0));
    // Its link and its words are nowhere else than in the file.
    assert_eq!(w.column(call.id, "brief").await, None);
    assert_eq!(w.column(call.id, "lines").await.as_deref(), Some("[]"));

    let mut tx = w.db.scoped(w.me).await.unwrap();
    let (name, from, role): (String, String, Option<String>) = sqlx::query_as(
        "SELECT f.name, f.provenance ->> 'from', d.role FROM files f LEFT JOIN folders d ON d.id = f.folder_id
         WHERE f.id = $1",
    )
    .bind(over.file_id.unwrap())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert!(
        name.starts_with("Weekly meeting ") && name.ends_with(".md"),
        "{name}"
    );
    assert_eq!(from, "call");
    // With what Bragnan makes (ADR-0228).
    assert_eq!(role.as_deref(), Some("made"));
    // The notes are asked for in the conversation that sent it there.
    let same: bool = sqlx::query_scalar(
        "SELECT a.conversation_id = b.conversation_id FROM runs a, runs b WHERE a.id = $1 AND b.id = $2",
    )
    .bind(w.run)
    .bind(over.notes_run_id.unwrap())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert!(same);
    drop(tx);
    assert_eq!(w.told().await.len(), 1);

    // A job that comes back does nothing twice.
    assert!(w.look(&there, call.id).await.is_none());
    assert_eq!(w.call(call.id).await.notes_run_id, over.notes_run_id);
    assert_eq!((w.told().await.len(), there.is(|r| r.opened)), (1, 1));
    // The next one may go.
    assert!(w.join("two").await.is_ok());
}

#[tokio::test]
async fn it_leaves_when_told_and_keeps_what_was_said() {
    let w = World::new().await;
    let call = w.join("one").await.unwrap();
    let there = There::new("in", &[0.0, 60.0]);
    w.look(&there, call.id).await;
    let mut tx = w.db.scoped(w.me).await.unwrap();
    assert!(meetings::leave(&mut tx, call.id).await.unwrap().leaving);
    tx.commit().await.unwrap();
    w.to_the_end(&there, call.id).await;
    let over = w.call(call.id).await;
    assert_eq!(over.why.as_deref(), Some("left"));
    assert!(over.file_id.is_some());
}

#[tokio::test]
async fn a_call_that_cannot_be_joined_says_why_and_is_not_tried_again() {
    let w = World::new().await;
    // No browser can be opened: once, and no more.
    let call = w.join("one").await.unwrap();
    let there = There::new("coming", &[]);
    there.change(|r| r.opens = false);
    assert_eq!(w.to_the_end(&there, call.id).await, 1);
    let over = w.call(call.id).await;
    assert_eq!(
        (over.why.as_deref(), over.says.as_deref()),
        (Some("no_browser"), Some("No room for a browser."))
    );
    assert!(over.file_id.is_none() && over.notes_run_id.is_none());

    // Refused by the people there.
    let call = w.join("two").await.unwrap();
    let there = There::new("over", &[]);
    there.change(|r| r.why = Some("refused"));
    w.to_the_end(&there, call.id).await;
    assert_eq!(w.call(call.id).await.why.as_deref(), Some("refused"));

    // Its browser is gone: it is not opened again.
    let call = w.join("three").await.unwrap();
    let there = There::new("in", &[]);
    w.look(&there, call.id).await;
    there.change(|r| r.gone = true);
    assert_eq!(w.to_the_end(&there, call.id).await, 1);
    assert_eq!(
        (w.call(call.id).await.why.as_deref(), there.is(|r| r.opened)),
        (Some("lost"), 1)
    );
    assert_eq!(w.told().await.len(), 3);
}

#[tokio::test]
async fn nobody_lets_it_in_and_it_does_not_stay_for_ever() {
    let w = World::new().await;
    let call = w.join("one").await.unwrap();
    let there = There::new("waiting", &[]);
    w.look(&there, call.id).await;
    w.look(&there, call.id).await;
    assert_eq!(w.call(call.id).await.state, "waiting");
    let older = async |by: &str| {
        sqlx::query("UPDATE attended_calls SET created_at = created_at - $1::interval")
            .bind(by.to_owned())
            .execute(w.db.system())
            .await
            .unwrap();
    };
    older("21 minutes").await;
    w.to_the_end(&there, call.id).await;
    assert_eq!(w.call(call.id).await.why.as_deref(), Some("not_let_in"));

    // One that nobody looks at any more does not hold the next one back.
    let call = w.join("two").await.unwrap();
    older("5 hours").await;
    let mut tx = w.db.scoped(w.me).await.unwrap();
    assert!(meetings::in_the_way(&mut tx).await.unwrap().is_none());
    tx.commit().await.unwrap();
    assert_eq!(w.call(call.id).await.why.as_deref(), Some("lost"));
}

#[tokio::test]
async fn an_engine_that_always_fails_ends_the_call() {
    let w = World::new().await;
    // Outside of the demonstration, with no service of theirs: nothing turns speech into text.
    let call = w.join("one").await.unwrap();
    let there = There::new("in", &[0.0]);
    w.look(&there, call.id).await;
    let deaf = Ears::new(Arc::new(NoFile), Means::new(Mode::Production, None));
    let w = World { ears: deaf, ..w };
    let looks = w.to_the_end(&there, call.id).await;
    assert!(looks <= 5, "{looks} looks");
    let over = w.call(call.id).await;
    assert_eq!(over.why.as_deref(), Some("engine"));
    assert!(over.file_id.is_none());
}

#[tokio::test]
async fn words_without_room_wait_until_there_is_some() {
    let w = World::new().await;
    let call = w.join("one").await.unwrap();
    let there = There::new("in", &[0.0]);
    w.look(&there, call.id).await;
    w.look(&there, call.id).await;
    there.change(|r| r.phase = "over");
    while w.look_with(&there, call.id, Some(1)).await.unwrap().is_some() {}
    let over = w.call(call.id).await;
    assert!(over.unkept && over.file_id.is_none() && over.notes_run_id.is_none());

    let mut tx = w.db.scoped(w.me).await.unwrap();
    meetings::write_again(&mut tx, w.me, call.id).await.unwrap();
    tx.commit().await.unwrap();
    assert!(w.look(&there, call.id).await.is_none());
    let kept = w.call(call.id).await;
    assert!(!kept.unkept && kept.file_id.is_some() && kept.notes_run_id.is_some());
    let mut tx = w.db.scoped(w.me).await.unwrap();
    assert!(meetings::write_again(&mut tx, w.me, call.id).await.is_err());
}

#[tokio::test]
async fn a_call_is_seen_by_its_person_alone() {
    let w = World::new().await;
    let call = w.join("one").await.unwrap();
    let eve = seed(&w.db, w.me.tenant_id, "eve@example.test", false).await;
    let mut tx = w.db.scoped(eve).await.unwrap();
    assert!(meetings::list(&mut tx).await.unwrap().is_empty());
    assert!(meetings::leave(&mut tx, call.id).await.is_err());
    assert!(meetings::in_the_way(&mut tx).await.unwrap().is_none());
    drop(tx);
    // It goes out of the list only once it is over.
    let mut tx = w.db.scoped(w.me).await.unwrap();
    assert!(meetings::forget(&mut tx, call.id).await.is_err());
    assert!(meetings::in_the_way(&mut tx).await.unwrap().is_some());
}
