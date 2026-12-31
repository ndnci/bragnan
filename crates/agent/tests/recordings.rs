#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Recordings written down (ADR-0167), against PostgreSQL, with a sound that is only counted and the offline model.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use axum::extract::Query;
use axum::routing::{get, post};
use axum::{Json, Router};
use bragnan_agent::recordings::{self, Ears, Measured, Sound, Unheard, Writer};
use bragnan_agent::runs::{self, Run};
use bragnan_agent::voice::Means;
use bragnan_agent::voice_local::LocalVoice;
use bragnan_core::config::Mode;
use bragnan_core::redact::Secret;
use bragnan_db::{Db, Scope, sqlx, testing::fresh_db};
use bragnan_providers::BoxFuture;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

mod common;
use common::{env, run_job, seed};

/// Five minutes with a pause at each minute and a half; `fails_at` is the part that cannot be read.
struct Meeting {
    seconds: f64,
    cuts: AtomicUsize,
    fails_at: Option<usize>,
}

impl Sound for Meeting {
    fn measure<'a>(&'a self, _: &'a Path) -> BoxFuture<'a, Result<Measured, Unheard>> {
        Box::pin(async {
            Ok(Measured {
                seconds: self.seconds,
                silences: vec![(89.0, 91.0), (179.0, 181.0)],
            })
        })
    }

    fn cut<'a>(&'a self, _: &'a Path, from: f64, to: f64) -> BoxFuture<'a, Result<Vec<u8>, Unheard>> {
        Box::pin(async move {
            let n = self.cuts.fetch_add(1, Ordering::SeqCst);
            if self.fails_at == Some(n) {
                return Err(Unheard::Unreadable("the disk is gone".into()));
            }
            Ok(vec![0; (to - from) as usize])
        })
    }
}

fn meeting(seconds: f64, fails_at: Option<usize>) -> Arc<Meeting> {
    Arc::new(Meeting {
        seconds,
        cuts: AtomicUsize::new(0),
        fails_at,
    })
}

const SHA: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

async fn started(db: &Db, scope: Scope) -> Run {
    let job = run_job(db, scope, "Write down my meeting").await;
    let mut tx = db.scoped(scope).await.unwrap();
    runs::get(&mut tx, job.run_id).await.unwrap()
}

async fn write(
    db: &Db,
    scope: Scope,
    run: &Run,
    sound: &Arc<Meeting>,
    time: Duration,
) -> Result<(recordings::Transcript, Option<Unheard>), Unheard> {
    write_with(db, scope, run, sound, None, time).await
}

async fn write_with(
    db: &Db,
    scope: Scope,
    run: &Run,
    sound: &Arc<Meeting>,
    local: Option<LocalVoice>,
    time: Duration,
) -> Result<(recordings::Transcript, Option<Unheard>), Unheard> {
    let (envelope, cancel) = (env(), CancellationToken::new());
    let writer = Writer {
        db,
        envelope: &envelope,
        scope,
        run,
        step_id: None,
        cancel: &cancel,
    };
    Ears::new(sound.clone(), Means::new(Mode::Test, local))
        .write(writer, SHA, Path::new("/nowhere"), Instant::now() + time)
        .await
}

#[tokio::test]
async fn a_recording_is_written_down_once() {
    let db = fresh_db().await;
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", true).await;
    let run = started(&db, ada).await;
    let sound = meeting(300.0, None);
    let (t, stopped) = write(&db, ada, &run, &sound, Duration::from_secs(60))
        .await
        .unwrap();
    assert!(t.whole() && stopped.is_none());
    assert_eq!((t.seconds, t.lines.len()), (300, 3));
    assert!(
        t.text().starts_with("[00:00] ") && t.text().contains("\n\n[01:30] "),
        "{}",
        t.text()
    );

    // Asked again, nothing is read nor sent.
    let (again, _) = write(&db, ada, &run, &sound, Duration::from_secs(60))
        .await
        .unwrap();
    assert_eq!(again.id, t.id);
    assert_eq!(sound.cuts.load(Ordering::SeqCst), 3);

    // Somebody else has nothing of it.
    let eve = seed(&db, ada.tenant_id, "eve@example.test", false).await;
    let mut tx = db.scoped(eve).await.unwrap();
    assert!(recordings::get(&mut tx, eve, SHA).await.unwrap().is_none());
    let seen: i64 = sqlx::query_scalar("SELECT count(*) FROM transcripts")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(seen, 0);
}

#[tokio::test]
async fn what_was_written_before_a_failure_is_kept_and_goes_on() {
    let db = fresh_db().await;
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", true).await;
    let run = started(&db, ada).await;

    // Nothing at all: the reason.
    let e = write(&db, ada, &run, &meeting(300.0, Some(0)), Duration::from_secs(60)).await;
    assert!(matches!(e, Err(Unheard::Unreadable(_))));

    let (t, stopped) = write(&db, ada, &run, &meeting(300.0, Some(1)), Duration::from_secs(60))
        .await
        .unwrap();
    assert!(!t.whole() && matches!(stopped, Some(Unheard::Unreadable(_))));
    assert_eq!((t.lines.len(), t.written()), (1, 90));

    // The two parts that are left, and no more.
    let rest = meeting(300.0, None);
    let (t, stopped) = write(&db, ada, &run, &rest, Duration::from_secs(60))
        .await
        .unwrap();
    assert!(t.whole() && stopped.is_none());
    assert_eq!((t.lines.len(), rest.cuts.load(Ordering::SeqCst)), (3, 2));
}

#[tokio::test]
async fn what_is_too_long_is_refused_before_anything_is_sent() {
    let db = fresh_db().await;
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", true).await;
    let run = started(&db, ada).await;
    let sound = meeting(recordings::MAX_SECONDS + 1.0, None);
    let e = write(&db, ada, &run, &sound, Duration::from_secs(60)).await;
    assert!(matches!(e, Err(Unheard::TooLong)));
    assert_eq!(sound.cuts.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn the_words_leave_with_the_last_file_that_has_them() {
    let db = fresh_db().await;
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", true).await;
    let run = started(&db, ada).await;
    write(&db, ada, &run, &meeting(60.0, None), Duration::from_secs(60))
        .await
        .unwrap();
    let left = async || -> i64 {
        sqlx::query_scalar("SELECT count(*) FROM transcripts")
            .fetch_one(db.system())
            .await
            .unwrap()
    };
    let (backend, workspace): (Uuid, Uuid) = {
        let backend = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO storage_backends (id, tenant_id, kind, label) VALUES ($1, $2, 'local', 'Test')",
        )
        .bind(backend)
        .bind(ada.tenant_id)
        .execute(db.system())
        .await
        .unwrap();
        (backend, run.workspace_id)
    };
    let mut files = Vec::new();
    for name in ["a.mp3", "b.mp3"] {
        let id = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO files (id, tenant_id, workspace_id, name, mime, size, sha256)
             VALUES ($1, $2, $3, $4, 'audio/mpeg', 1, $5)",
        )
        .bind(id)
        .bind(ada.tenant_id)
        .bind(workspace)
        .bind(name)
        .bind(SHA)
        .execute(db.system())
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO file_versions (id, tenant_id, file_id, version, backend_id, object_key, size, sha256, mime)
             VALUES ($1, $2, $3, 1, $4, $5, 1, $6, 'audio/mpeg')",
        )
        .bind(Uuid::now_v7())
        .bind(ada.tenant_id)
        .bind(id)
        .bind(backend)
        .bind(format!("test/{id}"))
        .bind(SHA)
        .execute(db.system())
        .await
        .unwrap();
        files.push(id);
    }
    for (file, still) in files.into_iter().zip([1, 0]) {
        sqlx::query("DELETE FROM files WHERE id = $1")
            .bind(file)
            .execute(db.system())
            .await
            .unwrap();
        assert_eq!(left().await, still);
    }
}

const ADA: [f32; 3] = [1.0, 0.1, 0.0];
const BOB: [f32; 3] = [0.0, 1.0, 0.1];

/// A voice service that hears Ada, then Bob, in every part; the first part is given Bob's print first.
async fn who_speaks(models: &[(&str, &str)], broken: bool) -> LocalVoice {
    let models: Vec<Value> = models
        .iter()
        .map(|(id, kind)| {
            json!({ "id": id, "kind": kind, "name": id, "languages": [], "gender": null, "license": "MIT", "source": "",
                "size": 1, "installed": true, "receiving": null, "assessment": { "rating": "suited", "reasons": [] } })
        })
        .collect();
    let status = json!({
        "hardware": { "arch": "x64", "cores": 4, "memory_mb": 8000, "disk_free_mb": 9000, "gpu": false },
        "models": models, "loaded": null, "busy": 0 });
    let asked = Arc::new(AtomicUsize::new(0));
    let heard = move || {
        let first = asked.fetch_add(1, Ordering::SeqCst) == 0;
        let (ada, bob) = if first { (1, 0) } else { (0, 1) };
        let mut voices = vec![ADA, BOB];
        voices.swap(ada, 0);
        (ada, bob, voices)
    };
    let again = heard.clone();
    let app = Router::new()
        .route("/v1/status", get(move || async move { Json(status) }))
        .route(
            "/v1/transcribe",
            post(
                move |Query(q): Query<std::collections::HashMap<String, String>>| async move {
                    if !q.contains_key("voices") {
                        return Ok(Json(json!({ "text": "Shall we begin? Yes." })));
                    }
                    if broken {
                        return Err(axum::http::StatusCode::INTERNAL_SERVER_ERROR);
                    }
                    let (ada, bob, voices) = heard();
                    Ok(Json(json!({ "voices": voices, "said": [
                    { "from": 0.0, "to": 40.0, "text": "Shall we begin?", "voice": ada },
                    { "from": 42.5, "to": 60.0, "text": "Yes.", "voice": bob },
                ] })))
                },
            ),
        )
        .route(
            "/v1/voices",
            post(move || async move {
                let (ada, bob, voices) = again();
                Json(json!({ "voices": voices, "turns": [
                    { "from": 0.0, "to": 40.0, "voice": ada },
                    { "from": 42.0, "to": 60.0, "voice": bob },
                ] }))
            }),
        );
    let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/", socket.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(socket, app).await.unwrap() });
    LocalVoice::at(&url, Secret::new("token".into())).unwrap()
}

async fn prints(db: &Db) -> Option<Value> {
    sqlx::query_scalar("SELECT voices FROM transcripts")
        .fetch_one(db.system())
        .await
        .unwrap()
}

#[tokio::test]
async fn each_voice_keeps_its_number_and_its_print_is_forgotten() {
    let db = fresh_db().await;
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", true).await;
    let run = started(&db, ada).await;
    let minute = Duration::from_secs(60);
    let who = who_speaks(&[("whisper-base", "stt"), ("voices-apart", "who")], false).await;

    // Stopped after its first part: the voices are kept for the ones that follow.
    let one = meeting(300.0, Some(1));
    let (t, _) = write_with(&db, ada, &run, &one, Some(who.clone()), minute)
        .await
        .unwrap();
    assert!(!t.whole());
    assert_eq!(prints(&db).await.unwrap().as_array().unwrap().len(), 2);

    let (t, _) = write_with(&db, ada, &run, &meeting(300.0, None), Some(who), minute)
        .await
        .unwrap();
    assert!(t.whole() && t.several_voices());
    let numbers: Vec<_> = t.lines.iter().map(|l| l.voice).collect();
    assert_eq!(numbers, [Some(1), Some(2)].repeat(3), "{}", t.text());
    assert!(
        t.text()
            .starts_with("[00:00] Voice 1: Shall we begin?\n\n[00:42] Voice 2: Yes.\n\n[01:30] Voice 1: "),
        "{}",
        t.text()
    );
    assert_eq!(prints(&db).await, None);
}

#[tokio::test]
async fn words_written_elsewhere_are_cut_where_another_voice_begins() {
    let db = fresh_db().await;
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", true).await;
    let run = started(&db, ada).await;
    // This server tells voices apart, and writes nothing down: the offline model does.
    let who = who_speaks(&[("voices-apart", "who")], false).await;
    let sound = meeting(60.0, None);
    let (t, stopped) = write_with(&db, ada, &run, &sound, Some(who), Duration::from_secs(60))
        .await
        .unwrap();
    assert!(t.whole() && stopped.is_none());
    let voices: Vec<_> = t.lines.iter().map(|l| (l.at.round() as i32, l.voice)).collect();
    assert_eq!(voices, [(0, Some(1)), (42, Some(2))]);
    // The part, then each of its two turns.
    assert_eq!(sound.cuts.load(Ordering::SeqCst), 3);
}

#[tokio::test]
async fn the_words_come_even_when_the_voices_cannot_be_told_apart() {
    let db = fresh_db().await;
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", true).await;
    let run = started(&db, ada).await;
    let who = who_speaks(&[("whisper-base", "stt"), ("voices-apart", "who")], true).await;
    let (t, stopped) = write_with(
        &db,
        ada,
        &run,
        &meeting(60.0, None),
        Some(who),
        Duration::from_secs(60),
    )
    .await
    .unwrap();
    assert!(t.whole() && stopped.is_none() && !t.several_voices());
    assert_eq!(t.text(), "[00:00] Shall we begin? Yes.");
}
