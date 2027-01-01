#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The day read again at night (ADR-0256): what the person said and nobody noted is kept with their words, or put to them;
//! it can be taken back; what is private is never read; a model that always fails is asked once a night.

mod common;

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use axum::extract::State;
use axum::{Router, body::Body, http::StatusCode, response::IntoResponse, response::Response, routing::post};
use bragnan_agent::learning::Learner;
use bragnan_agent::memory::Embedders;
use bragnan_agent::memory_night::{self, Allowed, Night};
use bragnan_agent::providers::{self, NewProvider};
use bragnan_agent::routing::{self, Profile, RouteOwner};
use bragnan_agent::runs::{self, StartRun};
use bragnan_agent::topic_titles;
use bragnan_core::config::{Learning, Mode};
use bragnan_db::testing::fresh_db;
use bragnan_db::{Db, Scope, sqlx};
use bragnan_identity::preferences::PreferencesUpdate;
use bragnan_memory::contexts;
use bragnan_memory::finds::{self, Find};
use bragnan_memory::store::{self, NewMemory};
use serde_json::{Value, json};
use time::OffsetDateTime;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

/// What the models were asked, and what they answer.
#[derive(Clone, Default)]
struct Model {
    light: Arc<Mutex<Vec<String>>>,
    main: Arc<AtomicUsize>,
    down: Arc<AtomicUsize>,
    says: Arc<Mutex<String>>,
}

fn answer(words: &str) -> Response<Body> {
    let one = json!({ "choices": [{ "delta": { "content": words }, "finish_reason": "stop" }] });
    let usage = json!({ "choices": [], "usage": { "prompt_tokens": 100, "completion_tokens": 10 } });
    Response::builder()
        .header("content-type", "text/event-stream")
        .body(Body::from(format!(
            "data: {one}\n\ndata: {usage}\n\ndata: [DONE]\n\n"
        )))
        .unwrap()
}

async fn serve(model: Model) -> String {
    let app = Router::new()
        .route(
            "/light/v1/chat/completions",
            post(|State(m): State<Model>, body: String| async move {
                m.light.lock().unwrap().push(body);
                let says = m.says.lock().unwrap().clone();
                answer(&says)
            }),
        )
        .route(
            "/main/v1/chat/completions",
            post(|State(m): State<Model>| async move {
                m.main.fetch_add(1, Ordering::SeqCst);
                let says = m.says.lock().unwrap().clone();
                answer(&says)
            }),
        )
        .route(
            "/down/v1/chat/completions",
            post(|State(m): State<Model>| async move {
                m.down.fetch_add(1, Ordering::SeqCst);
                (StatusCode::BAD_REQUEST, "no").into_response()
            }),
        )
        .with_state(model);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    base
}

struct World {
    db: Db,
    ada: Scope,
    bob: Scope,
    base: String,
    model: Model,
}

impl World {
    async fn new() -> Self {
        let db = fresh_db().await;
        let tenant = Uuid::now_v7();
        let model = Model::default();
        let w = World {
            ada: common::seed(&db, tenant, "ada@example.test", true).await,
            bob: common::seed(&db, tenant, "bob@example.test", false).await,
            base: serve(model.clone()).await,
            db,
            model,
        };
        // Everybody is known since the day before yesterday.
        finds::due(w.db.system(), OffsetDateTime::now_utc() - time::Duration::days(2))
            .await
            .unwrap();
        w
    }

    async fn provider(&self, path: &str) -> Uuid {
        let mut tx = self.db.scoped(self.ada).await.unwrap();
        let row = providers::create(
            &mut tx,
            &common::env(),
            self.ada,
            Mode::Production,
            NewProvider {
                kind: "openai_compatible".into(),
                label: Some(path.into()),
                base_url: Some(format!("{}/{path}/v1", self.base)),
                api_key: None,
                default_model: Some("m".into()),
                shared: true,
                allow_private: true,
                names_app: None,
            },
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();
        row.id
    }

    async fn models(&self, main: &str, light: Option<&str>) {
        let main = (self.provider(main).await, "m".to_owned());
        let light = match light {
            Some(path) => Some((self.provider(path).await, "m".to_owned())),
            None => None,
        };
        let mut tx = self.db.scoped(self.ada).await.unwrap();
        routing::set_routes(
            &mut tx,
            self.ada,
            RouteOwner::User,
            Profile::Balanced,
            &[main],
            light.as_ref(),
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }

    /// Written by Ada an hour ago.
    async fn wrote(&self, text: &str) -> Uuid {
        let (run, _) = runs::start(
            &self.db,
            self.ada,
            StartRun {
                text: text.into(),
                ..Default::default()
            },
        )
        .await
        .unwrap();
        // It ended: a person has only so many requests at once.
        sqlx::query("UPDATE runs SET status = 'succeeded', finished_at = now() WHERE id = $1")
            .bind(run.id)
            .execute(self.db.system())
            .await
            .unwrap();
        sqlx::query_scalar(
            "UPDATE messages SET created_at = now() - interval '1 hour'
             WHERE id = (SELECT input_message_id FROM runs WHERE id = $1) RETURNING conversation_id",
        )
        .bind(run.id)
        .fetch_one(self.db.system())
        .await
        .unwrap()
    }

    fn says(&self, found: Value) {
        *self.model.says.lock().unwrap() = json!({ "found": found }).to_string();
    }

    fn learner(&self) -> Learner {
        Learner {
            envelope: common::env(),
            mode: Mode::Production,
            embedders: Embedders::new(
                common::env(),
                Mode::Test,
                std::env::temp_dir().join("bragnan-none"),
            ),
            reliability: bragnan_agent::reliability::Reliability::NONE,
            learning: Learning::Off.into(),
        }
    }

    async fn reread(&self, cents: u32) -> Night {
        memory_night::reread(
            &self.db,
            &self.learner(),
            self.ada,
            cents,
            &CancellationToken::new(),
        )
        .await
        .unwrap()
    }

    async fn list(&self, who: Scope) -> Vec<Find> {
        let mut tx = self.db.scoped(who).await.unwrap();
        finds::list(&mut tx).await.unwrap()
    }

    async fn memories(&self) -> Vec<String> {
        sqlx::query_scalar(
            "SELECT content FROM memory_items WHERE user_id = $1 AND superseded_at IS NULL ORDER BY content",
        )
        .bind(self.ada.user_id)
        .fetch_all(self.db.system())
        .await
        .unwrap()
    }

    async fn wishes(&self, preferences: PreferencesUpdate) {
        bragnan_identity::profile::update(
            &self.db,
            self.ada,
            bragnan_identity::profile::ProfileUpdate {
                preferences: Some(preferences),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    }
}

fn moved() -> Value {
    json!([{ "message": 1, "quote": "I moved to Lyon", "text": "Ada lives in Lyon", "layer": "profile",
             "key": "user.city", "sensitivity": "normal" }])
}

#[tokio::test]
async fn what_was_missed_is_kept_with_the_words_it_was_said_in_and_can_be_taken_back() {
    let w = World::new().await;
    w.models("main", Some("light")).await;
    let mut tx = w.db.scoped(w.ada).await.unwrap();
    store::remember(
        &mut tx,
        w.ada,
        NewMemory {
            layer: "profile".into(),
            content: "Ada lives in Paris".into(),
            fact_key: Some("user.city".into()),
            status: "inferred".into(),
            author: "agent".into(),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    w.wrote("I moved to Lyon last week, find me a doctor").await;
    w.says(moved());

    assert_eq!(w.reread(20).await, Night { kept: 1, asked: 0 });
    let asked = w.model.light.lock().unwrap().clone();
    assert_eq!(asked.len(), 1, "the light model reads");
    assert_eq!(w.model.main.load(Ordering::SeqCst), 0);
    assert!(asked[0].contains("find me a doctor") && asked[0].contains("[user.city] Ada lives in Paris"));
    assert_eq!(w.memories().await, ["Ada lives in Lyon"]);

    let kept = &w.list(w.ada).await[0];
    assert_eq!((kept.status.as_str(), kept.by_itself), ("kept", true));
    assert_eq!(kept.quote, "I moved to Lyon");
    assert_eq!(kept.instead_of.as_deref(), Some("Ada lives in Paris"));
    assert!(w.list(w.bob).await.is_empty(), "each person has their own");
    let told: Vec<(String, Option<String>)> =
        sqlx::query_as("SELECT title, body FROM notifications WHERE kind = 'memory.found'")
            .fetch_all(w.db.system())
            .await
            .unwrap();
    assert_eq!(told.len(), 1);
    assert!(told[0].1.as_deref().unwrap().ends_with(": 1"));

    // What the model answered is in the memory and nowhere else.
    let left: i64 = sqlx::query_scalar(
        "SELECT (SELECT count(*) FROM messages m JOIN runs r ON r.id = m.run_id WHERE r.trigger = 'memory')
              + (SELECT count(*) FROM run_turns t JOIN runs r ON r.id = t.run_id WHERE r.trigger = 'memory')
              + (SELECT count(*) FROM run_events e JOIN runs r ON r.id = e.run_id
                  WHERE r.trigger = 'memory' AND e.payload::text LIKE '%Lyon%')",
    )
    .fetch_one(w.db.system())
    .await
    .unwrap();
    assert_eq!(left, 0);

    // Read once: the next night has nothing to read.
    assert_eq!(w.reread(20).await, Night::default());
    assert_eq!(w.model.light.lock().unwrap().len(), 1);

    let mut tx = w.db.scoped(w.bob).await.unwrap();
    assert!(
        finds::undo(&mut tx, kept.id).await.is_err(),
        "not somebody else's"
    );
    drop(tx);
    let mut tx = w.db.scoped(w.ada).await.unwrap();
    finds::undo(&mut tx, kept.id).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(
        w.memories().await,
        ["Ada lives in Paris"],
        "what it replaced counts again"
    );
    assert!(w.list(w.ada).await.is_empty());
    w.wrote("I moved to Lyon, I said").await;
    assert_eq!(w.reread(20).await, Night::default(), "it is not learned again");
}

#[tokio::test]
async fn what_is_most_private_and_what_the_person_wants_to_see_first_waits_for_them() {
    let w = World::new().await;
    w.models("main", None).await;
    w.wrote("I am allergic to nuts, a recipe please").await;
    w.says(
        json!([{ "message": 1, "quote": "allergic to nuts", "text": "Ada is allergic to nuts",
                    "layer": "profile", "sensitivity": "sensitive" }]),
    );
    assert_eq!(w.reread(20).await, Night { kept: 0, asked: 1 });
    assert_eq!(
        w.model.main.load(Ordering::SeqCst),
        1,
        "without a light model, the main one reads"
    );
    assert!(w.memories().await.is_empty(), "nothing before the answer");
    let find = w.list(w.ada).await[0].id;
    let mut tx = w.db.scoped(w.ada).await.unwrap();
    finds::accept(&mut tx, w.ada, find, Some("Allergic to all nuts"))
        .await
        .unwrap();
    assert!(
        finds::accept(&mut tx, w.ada, find, None).await.is_err(),
        "answered once"
    );
    tx.commit().await.unwrap();
    assert_eq!(w.memories().await, ["Allergic to all nuts"]);

    w.wishes(PreferencesUpdate {
        memory_reread: Some("propose".into()),
        ..Default::default()
    })
    .await;
    w.wrote("I moved to Lyon").await;
    w.says(moved());
    assert_eq!(w.reread(20).await, Night { kept: 0, asked: 1 });
    let find = w.list(w.ada).await[0].id;
    let mut tx = w.db.scoped(w.ada).await.unwrap();
    finds::refuse(&mut tx, find).await.unwrap();
    tx.commit().await.unwrap();
    w.wrote("I moved to Lyon, really").await;
    assert_eq!(
        w.reread(20).await,
        Night::default(),
        "what was refused is not asked again"
    );
}

#[tokio::test]
async fn what_is_private_is_never_read_nor_what_was_written_while_it_was_off() {
    let w = World::new().await;
    w.models("main", None).await;
    w.says(moved());
    let private = w.wrote("I moved to Lyon in secret").await;
    sqlx::query("UPDATE conversations SET private = 'with_memory' WHERE id = $1")
        .bind(private)
        .execute(w.db.system())
        .await
        .unwrap();
    let program = w.wrote("I moved to Lyon, says a program").await;
    sqlx::query("UPDATE runs SET trigger = 'mcp' WHERE conversation_id = $1")
        .bind(program)
        .execute(w.db.system())
        .await
        .unwrap();
    assert_eq!(w.reread(20).await, Night::default());

    w.wishes(PreferencesUpdate {
        memory_reread: Some("off".into()),
        ..Default::default()
    })
    .await;
    w.wrote("I moved to Lyon while it was off").await;
    assert_eq!(w.reread(20).await, Night::default());
    w.wishes(PreferencesUpdate {
        memory_reread: Some("apply".into()),
        ..Default::default()
    })
    .await;
    assert_eq!(w.reread(20).await, Night::default());
    assert_eq!(
        w.model.main.load(Ordering::SeqCst),
        0,
        "nothing was sent to a model"
    );
}

/// ADR-0127: it foresees what could go on without end.
#[tokio::test]
async fn a_model_that_always_fails_is_asked_once_a_night() {
    let w = World::new().await;
    w.models("down", None).await;
    for n in 0..40 {
        w.wrote(&format!("Message {n}: {}", "word ".repeat(500))).await;
    }
    let allowed = Allowed {
        reread: true,
        tidy: true,
        daily_cents: 20,
    };
    let now = OffsetDateTime::now_utc();
    assert_eq!(finds::due(w.db.system(), now).await.unwrap().len(), 2);
    memory_night::night(&w.db, &w.learner(), w.ada, allowed, &CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(w.model.down.load(Ordering::SeqCst), 1);
    let due = finds::due(w.db.system(), now).await.unwrap();
    assert!(
        due.iter().all(|d| d.user_id != w.ada.user_id),
        "not again before the next night"
    );
    // A week later these messages are too old to be read.
    sqlx::query("UPDATE messages SET created_at = created_at - interval '8 days' WHERE user_id = $1")
        .bind(w.ada.user_id)
        .execute(w.db.system())
        .await
        .unwrap();
    w.reread(20).await;
    assert_eq!(w.model.down.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn nothing_is_read_once_the_day_has_cost_enough() {
    let w = World::new().await;
    w.models("main", None).await;
    w.says(json!([]));
    w.wrote("Hello").await;
    assert_eq!(w.reread(20).await, Night::default());
    assert_eq!(w.model.main.load(Ordering::SeqCst), 1);
    sqlx::query("UPDATE usage_records SET cost_micros = 60000 WHERE run_id IN (SELECT id FROM runs WHERE trigger = 'memory')")
        .execute(w.db.system())
        .await
        .unwrap();
    w.wrote("Hello again").await;
    // Six hundredths were spent: the person allows five, the instance twenty.
    w.wishes(PreferencesUpdate {
        memory_daily: Some(5),
        ..Default::default()
    })
    .await;
    w.reread(20).await;
    assert_eq!(w.model.main.load(Ordering::SeqCst), 1);
    w.wishes(PreferencesUpdate {
        memory_daily: Some(50),
        ..Default::default()
    })
    .await;
    w.reread(5).await;
    assert_eq!(
        w.model.main.load(Ordering::SeqCst),
        1,
        "never more than the instance allows"
    );
    w.reread(20).await;
    assert_eq!(w.model.main.load(Ordering::SeqCst), 2);
}

impl World {
    /// A topic the assistant opened by itself, with these requests in it.
    async fn topic(&self, title: &str, asked: &[&str]) -> Uuid {
        let mut tx = self.db.scoped(self.ada).await.unwrap();
        let ws = store::personal_workspace(&mut tx).await.unwrap();
        let topic = contexts::create(&mut tx, self.ada, ws, title, "topic", "english", "system")
            .await
            .unwrap();
        tx.commit().await.unwrap();
        for text in asked {
            let conversation = self.wrote(text).await;
            let message: Uuid = sqlx::query_scalar("SELECT id FROM messages WHERE conversation_id = $1")
                .bind(conversation)
                .fetch_one(self.db.system())
                .await
                .unwrap();
            let mut tx = self.db.scoped(self.ada).await.unwrap();
            contexts::attach_message(&mut tx, self.ada, message, topic.id, "system", json!({}))
                .await
                .unwrap();
            tx.commit().await.unwrap();
        }
        topic.id
    }

    async fn title(&self, id: Uuid) -> String {
        let mut tx = self.db.scoped(self.ada).await.unwrap();
        contexts::get(&mut tx, id).await.unwrap().title
    }

    async fn rename(&self, id: Uuid, title: &str) {
        let mut tx = self.db.scoped(self.ada).await.unwrap();
        let patch = contexts::ContextPatch {
            title: Some(title.into()),
            ..Default::default()
        };
        contexts::update(&mut tx, self.ada, id, patch, "user")
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }

    async fn titles(&self) -> Vec<topic_titles::Renamed> {
        let since = topic_titles::since("day", OffsetDateTime::now_utc());
        let never = CancellationToken::new();
        topic_titles::look(&self.db, &self.learner(), self.ada, since, &never)
            .await
            .unwrap()
    }
}

#[tokio::test]
async fn a_title_that_misleads_is_corrected_once_and_never_one_that_was_chosen() {
    let w = World::new().await;
    w.models("main", Some("light")).await;
    let songs = [
        "Put the new songs on the site",
        "Why is there no cover for the song?",
    ];
    let wrong = w.topic("Blue home page", &songs).await;
    let chosen = w.topic("Bikes", &["Which tyres?", "And the brakes?"]).await;
    w.rename(chosen, "My old bike").await;
    w.topic("Roses", &["How do I cut them?"]).await;
    *w.model.says.lock().unwrap() = r#"{"titles": [{"topic": 1, "title": "Songs on the site"}]}"#.into();

    let changed = w.titles().await;
    assert_eq!(changed.len(), 1);
    assert_eq!(w.title(wrong).await, "Songs on the site");
    let asked = w.model.light.lock().unwrap().clone();
    assert_eq!(
        (asked.len(), w.model.main.load(Ordering::SeqCst)),
        (1, 0),
        "one reading, by the light model"
    );
    assert!(asked[0].contains("Blue home page") && asked[0].contains("no cover for the song"));
    // Neither one the person named, nor one with a single request.
    assert!(
        !asked[0].contains("My old bike") && !asked[0].contains("Roses"),
        "{}",
        asked[0]
    );
    // They are told, and nothing of what was read stays.
    let told: String = sqlx::query_scalar("SELECT body FROM notifications WHERE user_id = $1")
        .bind(w.ada.user_id)
        .fetch_one(w.db.system())
        .await
        .unwrap();
    assert!(
        told.contains("Blue home page") && told.contains("Songs on the site"),
        "{told}"
    );

    // The night after, it is left alone: nothing is asked when nothing is left to look at.
    assert!(w.titles().await.is_empty());
    assert_eq!(w.model.light.lock().unwrap().len(), 1);

    // Turned off, nothing is looked at.
    w.topic("Green door", &["Paint the boat", "How long does the paint dry?"])
        .await;
    w.wishes(PreferencesUpdate {
        memory_tidy: Some("off".into()),
        ..Default::default()
    })
    .await;
    assert!(w.titles().await.is_empty());
    assert_eq!(w.model.light.lock().unwrap().len(), 1);
}
