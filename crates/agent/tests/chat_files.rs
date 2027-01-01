#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Voice messages, pictures and files sent from a chat app (ADR-0184), end to end against PostgreSQL, with
//! the stand-in for the chat apps' APIs and one for the voice service.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use axum::extract::Query;
use axum::routing::{get, post};
use axum::{Json, Router};
use bragnan_agent::chat;
use bragnan_agent::chat_files::{RECEIVE_KIND, Receiver};
use bragnan_agent::voice::Means;
use bragnan_agent::voice_local::LocalVoice;
use bragnan_channels::testing::{FakeChats, PNG};
use bragnan_channels::{Attached, Channel, Inbound, Kind, links};
use bragnan_core::config::{Dictation, DictationBy, Mode};
use bragnan_core::redact::Secret;
use bragnan_db::{Db, sqlx, testing::fresh_db};
use bragnan_files::{Limits, Stores};
use serde_json::{Value, json};
use uuid::Uuid;

mod common;
use common::{env, seed};

const CHAT: &str = "777";

struct World {
    db: Db,
    calls: FakeChats,
    receiver: Receiver,
    next: AtomicUsize,
}

/// A voice service with one model, which hears the same words each time.
async fn listener(heard: &'static str) -> LocalVoice {
    service(&["whisper-base"], move |_| heard.to_owned()).await
}

/// A voice service with these models: what it hears depends on the one that is asked.
async fn service(
    models: &[&str],
    hears: impl Fn(&str) -> String + Clone + Send + Sync + 'static,
) -> LocalVoice {
    let models: Vec<Value> = models
        .iter()
        .map(|id| {
            json!({ "id": id, "kind": "stt", "name": id, "languages": ["en"], "gender": null, "license": "MIT",
                "source": "", "size": 1, "installed": true, "receiving": null,
                "assessment": { "rating": "suited", "reasons": [] } })
        })
        .collect();
    let status = json!({
        "hardware": { "arch": "x64", "cores": 4, "memory_mb": 8000, "disk_free_mb": 9000, "gpu": false },
        "models": models, "loaded": null, "busy": 0 });
    let app = Router::new()
        .route("/v1/status", get(move || async move { Json(status) }))
        .route(
            "/v1/transcribe",
            post(move |Query(asked): Query<HashMap<String, String>>| async move {
                Json(json!({ "text": hears(&asked["model"]) }))
            }),
        );
    let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/", socket.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(socket, app).await.unwrap() });
    LocalVoice::at(&url, Secret::new("token".into())).unwrap()
}

/// Ada, with her Telegram chat linked.
async fn world(voice: Option<LocalVoice>, quota: Option<u64>) -> World {
    let db = fresh_db().await;
    let calls = FakeChats::start().await;
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
    let dir = std::env::temp_dir().join(format!("bragnan-chat-files-{}", Uuid::now_v7()));
    std::fs::create_dir_all(&dir).unwrap();
    let receiver = Receiver {
        db: db.clone(),
        clients: calls.clients(),
        stores: Stores::new(env(), dir),
        limits: Limits {
            default_quota: quota,
            scanning: false,
        },
        envelope: env(),
        voice: Means::new(Mode::Test, voice),
    };
    let w = World {
        db,
        calls,
        receiver,
        next: AtomicUsize::new(1),
    };
    let mut tx = w.db.scoped(ada).await.unwrap();
    let (code, _) = links::create_code(&mut tx, ada, Channel::TELEGRAM).await.unwrap();
    tx.commit().await.unwrap();
    w.words(&format!("/start {code}")).await;
    w.calls.clear();
    w
}

fn file(id: &str) -> Attached {
    Attached {
        id: id.into(),
        ..Attached::default()
    }
}

fn voice(id: &str) -> Attached {
    Attached {
        voice: true,
        ..file(id)
    }
}

impl World {
    async fn says(&self, from: &str, kind: Kind) {
        let inbound = Inbound {
            at: bragnan_channels::At::default(),
            update_id: self.next.fetch_add(1, Ordering::Relaxed).to_string(),
            from: from.into(),
            lang: None,
            kind,
        };
        chat::handle(&self.db, &self.receiver.clients, Channel::TELEGRAM, inbound)
            .await
            .unwrap();
    }

    async fn words(&self, text: &str) {
        let (name, text) = ("Ada".into(), text.into());
        self.says(CHAT, Kind::Text { name, text }).await;
    }

    async fn sends(&self, text: &str, files: Vec<Attached>) {
        let (name, text) = ("Ada".into(), text.into());
        self.says(CHAT, Kind::Files { name, text, files }).await;
    }

    /// Does the jobs of the worker, the first one first, as it would after the wait.
    async fn work(&self) -> usize {
        let jobs: Vec<Value> = sqlx::query_scalar(
            "UPDATE jobs SET status = 'succeeded' WHERE kind = $1 AND status = 'queued' RETURNING payload",
        )
        .bind(RECEIVE_KIND)
        .fetch_all(self.db.system())
        .await
        .unwrap();
        let mut ids: Vec<(Uuid, Uuid, Option<Uuid>)> = jobs
            .iter()
            .map(|j| {
                let id = |k: &str| j[k].as_str().unwrap().parse().unwrap();
                let place = j["place_id"].as_str().map(|p| p.parse().unwrap());
                (id("id"), id("link_id"), place)
            })
            .collect();
        ids.sort();
        for (id, link, place) in &ids {
            self.receiver.receive(*id, *link, *place).await.unwrap();
        }
        ids.len()
    }

    /// What was asked in each request, with the names of its files.
    async fn requests(&self) -> Vec<(String, Vec<String>)> {
        let rows: Vec<(Uuid, String)> = sqlx::query_as("SELECT m.id, m.content FROM runs r JOIN messages m ON m.id = r.input_message_id ORDER BY r.created_at, r.id")
            .fetch_all(self.db.system())
            .await
            .unwrap();
        let mut out = Vec::new();
        for (message, input) in rows {
            let names: Vec<String> = sqlx::query_scalar(
                "SELECT f.name FROM message_attachments a JOIN files f ON f.id = a.file_id WHERE a.message_id = $1
                 ORDER BY f.name",
            )
            .bind(message)
            .fetch_all(self.db.system())
            .await
            .unwrap();
            out.push((input, names));
        }
        out
    }

    async fn waiting(&self) -> i64 {
        sqlx::query_scalar("SELECT count(*) FROM chat_received")
            .fetch_one(self.db.system())
            .await
            .unwrap()
    }
}

#[tokio::test]
async fn a_voice_message_is_heard_shown_and_answered() {
    let w = world(Some(listener("what is on my agenda?").await), None).await;
    w.sends("", vec![voice("voice-1")]).await;
    assert!(w.requests().await.is_empty(), "the worker fetches it first");
    assert_eq!(w.work().await, 1);
    assert_eq!(w.requests().await, [("what is on my agenda?".to_owned(), vec![])]);
    // What was understood is shown, and the recording is not kept.
    assert_eq!(w.calls.texts(), ["🎙️ « what is on my agenda? »"]);
    let files: i64 = sqlx::query_scalar("SELECT count(*) FROM files")
        .fetch_one(w.db.system())
        .await
        .unwrap();
    assert_eq!((files, w.waiting().await), (0, 0));
}

#[tokio::test]
async fn a_voice_message_is_written_down_by_what_was_chosen_for_everyone() {
    let means = service(&["parakeet-ultra", "whisper-small"], str::to_owned).await;
    let mut w = world(Some(means), None).await;
    let mut heard = Vec::new();
    // Nobody chose: the best model of this server. An administrator chose one: that one.
    for model in [None, Some("whisper-small".to_owned())] {
        if model.is_some() {
            w.receiver.voice.everyone = Dictation {
                by: DictationBy::Server,
                model,
                ..Dictation::default()
            };
        }
        w.sends("", vec![voice("voice-1")]).await;
        assert_eq!(w.work().await, 1);
        heard.push(w.calls.texts().pop().unwrap());
        w.calls.clear();
    }
    assert_eq!(heard, ["🎙️ « parakeet-ultra »", "🎙️ « whisper-small »"]);
}

#[tokio::test]
async fn an_album_and_the_words_after_it_are_one_request() {
    let w = world(None, None).await;
    let plan = Attached {
        name: Some("plan.png".into()),
        ..file("photo-1")
    };
    w.sends("Compare these", vec![plan]).await;
    w.sends("", vec![file("photo-2")]).await;
    w.words("and say which is best").await;
    assert_eq!(w.work().await, 2, "the second job finds nothing left");
    let asked = w.requests().await;
    assert_eq!(asked.len(), 1, "{asked:?}");
    assert_eq!(asked[0].0, "Compare these\nand say which is best");
    assert_eq!(asked[0].1.len(), 2);
    assert!(asked[0].1[0].starts_with("photo-") && asked[0].1[0].ends_with(".png"));
    assert_eq!(asked[0].1[1], "plan.png");
    // They are in a folder of their own, made once.
    let folders: Vec<(String, i64)> = sqlx::query_as(
        "SELECT d.name, count(*) FROM files f JOIN folders d ON d.id = f.folder_id GROUP BY d.id, d.name",
    )
    .fetch_all(w.db.system())
    .await
    .unwrap();
    assert_eq!(folders, [("From chats".to_owned(), 2)]);
    // The next words are a request of their own.
    w.words("thank you").await;
    assert_eq!(w.requests().await.len(), 2);
}

#[tokio::test]
async fn what_cannot_be_taken_is_said_and_the_rest_goes_on() {
    let w = world(None, None).await;
    let big = Attached {
        size: Some(50 * 1024 * 1024),
        ..file("film")
    };
    w.sends("look", vec![big, voice("voice-1"), file("photo-1")])
        .await;
    w.work().await;
    let said = w.calls.texts().join("\n");
    assert!(said.contains("20 MB"), "{said}");
    assert!(said.contains("/account/voice"), "{said}");
    let asked = w.requests().await;
    assert_eq!((asked[0].0.as_str(), asked[0].1.len()), ("look", 1));

    // A voice message alone that nothing can hear starts nothing.
    w.sends("", vec![voice("voice-2")]).await;
    w.work().await;
    assert_eq!((w.requests().await.len(), w.waiting().await), (1, 0));
}

#[tokio::test]
async fn a_full_storage_and_too_many_files_are_said() {
    let w = world(None, Some(PNG.len() as u64 * 100)).await;
    let many: Vec<Attached> = (0..bragnan_agent::runs::MAX_ATTACHMENTS + 2)
        .map(|i| file(&format!("photo-{i}")))
        .collect();
    w.sends("", many).await;
    w.work().await;
    let asked = w.requests().await;
    assert_eq!(asked[0].1.len(), bragnan_agent::runs::MAX_ATTACHMENTS);
    assert!(w.calls.texts()[0].contains('2'), "{:?}", w.calls.texts());

    let w = world(None, Some(PNG.len() as u64 - 1)).await;
    w.sends("", vec![file("photo-1")]).await;
    w.work().await;
    assert!(w.requests().await.is_empty());
    assert_eq!(w.calls.texts().len(), 1);
}

#[tokio::test]
async fn a_chat_that_is_not_linked_leaves_nothing() {
    let w = world(None, None).await;
    let (name, text, files) = ("Eve".into(), String::new(), vec![file("photo-1")]);
    w.says("666", Kind::Files { name, text, files }).await;
    assert!(w.calls.texts()[0].contains("not linked"));
    assert_eq!((w.work().await, w.waiting().await), (0, 0));
}

#[tokio::test]
async fn a_job_started_again_finds_what_it_had_taken_and_nobody_else_sees_it() {
    let w = world(None, None).await;
    w.sends("one", vec![file("photo-1")]).await;
    let (id, link): (Uuid, Uuid) = sqlx::query_as("SELECT id, link_id FROM chat_received")
        .fetch_one(w.db.system())
        .await
        .unwrap();
    // Taken by a worker that stopped before the end.
    sqlx::query("UPDATE chat_received SET taken_by = id")
        .execute(w.db.system())
        .await
        .unwrap();
    // Words sent meanwhile do not wait for it.
    w.words("two").await;
    assert_eq!(w.requests().await.len(), 1);

    let bob = seed(&w.db, Uuid::now_v7(), "bob@example.test", false).await;
    let mut tx = w.db.scoped(bob).await.unwrap();
    let seen: i64 = sqlx::query_scalar("SELECT count(*) FROM chat_received")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(seen, 0);
    drop(tx);

    w.receiver.receive(id, link, None).await.unwrap();
    let asked = w.requests().await;
    assert_eq!(
        (asked.len(), asked[1].0.as_str(), asked[1].1.len()),
        (2, "one", 1)
    );
    assert_eq!(w.waiting().await, 0);
}

#[tokio::test]
async fn words_sent_while_the_files_are_taken_are_never_lost() {
    let w = Arc::new(world(None, None).await);
    for i in 0..8 {
        w.sends("", vec![file("photo-1")]).await;
        let other = w.clone();
        let words = tokio::spawn(async move { other.words(&format!("words {i}")).await });
        w.work().await;
        words.await.unwrap();
        w.work().await;
        // Done at once: only a few requests of a person work at the same time.
        sqlx::query("UPDATE runs SET status = 'succeeded', finished_at = now()")
            .execute(w.db.system())
            .await
            .unwrap();
    }
    assert_eq!(w.waiting().await, 0);
    let asked: Vec<String> = w.requests().await.into_iter().map(|r| r.0).collect();
    for i in 0..8 {
        assert!(
            asked.iter().any(|a| a.contains(&format!("words {i}"))),
            "{asked:?}"
        );
    }
}
