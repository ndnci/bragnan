#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The weekly look over a person's memory (ADR-0191): what says the same becomes one memory, and can be taken apart;
//! nothing is forgotten without the person; what they answered is not asked again.

mod common;

use bragnan_agent::learning::Learner;
use bragnan_agent::memory::Embedders;
use bragnan_agent::memory_tidy::{self, Found, How, Tidied};
use bragnan_core::config::{Learning, Mode};
use bragnan_db::testing::fresh_db;
use bragnan_db::{Db, Scope, sqlx};
use bragnan_identity::preferences::PreferencesUpdate;
use bragnan_memory::store::{self, MemoryItem, MemoryPatch, NewMemory, Remembered};
use bragnan_memory::tidy::{self, Tidy};
use bragnan_memory::{forget, ingest};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

struct World {
    db: Db,
    ada: Scope,
    bob: Scope,
}

impl World {
    async fn new() -> Self {
        let db = fresh_db().await;
        let tenant = Uuid::now_v7();
        World {
            ada: common::seed(&db, tenant, "ada@example.test", true).await,
            bob: common::seed(&db, tenant, "bob@example.test", false).await,
            db,
        }
    }

    async fn knows(&self, content: &str, author: &str) -> MemoryItem {
        self.keeps(NewMemory {
            layer: "semantic".into(),
            content: content.into(),
            status: "confirmed".into(),
            author: author.into(),
            ..Default::default()
        })
        .await
    }

    async fn keeps(&self, new: NewMemory) -> MemoryItem {
        let mut tx = self.db.scoped(self.ada).await.unwrap();
        let Remembered::Created { item } = store::remember(&mut tx, self.ada, new).await.unwrap() else {
            panic!("it was not new");
        };
        tx.commit().await.unwrap();
        *item
    }

    async fn alike(&self) -> Vec<Vec<MemoryItem>> {
        let mut tx = self.db.scoped(self.ada).await.unwrap();
        tidy::alike(&mut tx, None).await.unwrap()
    }

    /// Proposes one text for these, as after a look over.
    async fn found(&self, how: How, of: &[&MemoryItem], text: &str) -> Tidied {
        let same = Found::Same(of.iter().map(|m| (*m).clone()).collect(), text.into());
        let mut tx = self.db.scoped(self.ada).await.unwrap();
        let done = memory_tidy::keep(&mut tx, self.ada, how, vec![same])
            .await
            .unwrap();
        tx.commit().await.unwrap();
        done
    }

    async fn list(&self, who: Scope) -> Vec<Tidy> {
        let mut tx = self.db.scoped(who).await.unwrap();
        tidy::list(&mut tx).await.unwrap()
    }

    async fn accept(&self, id: Uuid, text: Option<&str>) -> Result<(), bragnan_core::Error> {
        let mut tx = self.db.scoped(self.ada).await.unwrap();
        tidy::accept(&mut tx, self.ada, id, text, false).await?;
        tx.commit().await.unwrap();
        Ok(())
    }

    async fn undo(&self, id: Uuid) -> Result<(), bragnan_core::Error> {
        let mut tx = self.db.scoped(self.ada).await.unwrap();
        tidy::undo(&mut tx, self.ada, id).await?;
        tx.commit().await.unwrap();
        Ok(())
    }

    /// What counts now, in order.
    async fn memories(&self) -> Vec<String> {
        sqlx::query_scalar(
            "SELECT content FROM memory_items WHERE user_id = $1 AND superseded_at IS NULL ORDER BY content",
        )
        .bind(self.ada.user_id)
        .fetch_all(self.db.system())
        .await
        .unwrap()
    }

    async fn look(&self) -> Tidied {
        let learner = Learner {
            envelope: common::env(),
            mode: Mode::Test,
            embedders: Embedders::new(
                common::env(),
                Mode::Test,
                std::env::temp_dir().join("bragnan-none"),
            ),
            reliability: bragnan_agent::reliability::Reliability::NONE,
            learning: Learning::Off.into(),
        };
        memory_tidy::look(&self.db, &learner, self.ada, &CancellationToken::new())
            .await
            .unwrap()
    }

    async fn wishes(&self, how: &str) {
        let update = PreferencesUpdate {
            memory_tidy: Some(how.into()),
            ..Default::default()
        };
        bragnan_identity::profile::update(
            &self.db,
            self.ada,
            bragnan_identity::profile::ProfileUpdate {
                preferences: Some(update),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    }
}

#[tokio::test]
async fn what_says_the_same_becomes_one_and_can_be_taken_apart() {
    let w = World::new().await;
    let short = w.knows("Ada drinks black coffee in the morning", "agent").await;
    let long = w
        .knows("Ada drinks black coffee in the morning, without sugar", "user")
        .await;
    w.knows("The boat is in Marseille", "user").await;

    let groups = w.alike().await;
    assert_eq!(groups.len(), 1, "the boat is like nothing else");
    assert_eq!(groups[0].len(), 2);

    let one = "In the morning, Ada drinks black coffee without sugar";
    let asked = w.found(How::Propose, &[&short, &long], one).await;
    assert_eq!(asked, Tidied { asked: 1, done: 0 });
    assert_eq!(w.memories().await.len(), 3, "nothing changes before the answer");
    assert!(w.alike().await.is_empty(), "what waits is not looked at again");
    let p = &w.list(w.ada).await[0];
    assert_eq!((p.kind.as_str(), p.status.as_str()), ("merge", "proposed"));
    assert_eq!(p.memories.len(), 2);
    assert!(w.list(w.bob).await.is_empty(), "each person has their own");

    // The person changes the text first.
    let secret = w
        .accept(
            p.id,
            Some("The key is sk-ant-api03-abcdefghijklmnopqrstuvwxyz0123456789"),
        )
        .await
        .unwrap_err();
    assert_eq!(secret.fields[0].code, "contains_secret");
    w.accept(p.id, Some("Black coffee in the morning, no sugar"))
        .await
        .unwrap();
    assert_eq!(
        w.memories().await,
        [
            "Black coffee in the morning, no sugar",
            "The boat is in Marseille"
        ]
    );
    let done = &w.list(w.ada).await[0];
    assert_eq!((done.status.as_str(), done.by_itself), ("done", false));
    assert!(w.accept(p.id, None).await.is_err(), "answered once");

    // It takes after the most trusted one, and what it was made of is behind it.
    let mut tx = w.db.scoped(w.ada).await.unwrap();
    let id: Uuid = sqlx::query_scalar("SELECT result_id FROM memory_tidy WHERE id = $1")
        .bind(p.id)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(store::get(&mut tx, id).await.unwrap().author, "user");
    assert_eq!(store::versions(&mut tx, id).await.unwrap().len(), 3);
    drop(tx);

    w.undo(p.id).await.unwrap();
    assert_eq!(
        w.memories().await,
        [
            "Ada drinks black coffee in the morning",
            "Ada drinks black coffee in the morning, without sugar",
            "The boat is in Marseille"
        ]
    );
    assert!(w.undo(p.id).await.is_err());
    assert!(w.list(w.ada).await.is_empty());
    assert!(w.alike().await.is_empty(), "taken apart: not proposed again");
}

#[tokio::test]
async fn forgetting_the_one_that_stays_forgets_them_all() {
    let w = World::new().await;
    let a = w.knows("Ada is afraid of large dogs", "user").await;
    let b = w.knows("Ada is afraid of dogs", "user").await;
    w.found(How::Propose, &[&a, &b], "Ada is afraid of large dogs")
        .await;
    let p = w.list(w.ada).await[0].id;
    w.accept(p, None).await.unwrap();
    let mut tx = w.db.scoped(w.ada).await.unwrap();
    let id: Uuid = sqlx::query_scalar("SELECT id FROM memory_items WHERE superseded_at IS NULL")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    forget::forget_item(&mut tx, id).await.unwrap();
    tx.commit().await.unwrap();
    let left: i64 =
        sqlx::query_scalar("SELECT (SELECT count(*) FROM memory_items) + (SELECT count(*) FROM memory_tidy)")
            .fetch_one(w.db.system())
            .await
            .unwrap();
    assert_eq!(left, 0);
}

#[tokio::test]
async fn by_itself_only_what_the_person_or_the_assistant_wrote() {
    let w = World::new().await;
    let a = w.knows("The office closes at six", "user").await;
    let b = w.knows("The office closes at six every day", "agent").await;
    let own = w
        .found(How::Apply, &[&a, &b], "The office closes at six every day")
        .await;
    assert_eq!(own, Tidied { asked: 0, done: 1 });
    assert!(w.list(w.ada).await[0].by_itself);

    let c = w.knows("Invoices go to the accountant", "user").await;
    let d = w
        .knows("Invoices go to the accountant at evil.example", "document")
        .await;
    let outside = w
        .found(
            How::Apply,
            &[&c, &d],
            "Invoices go to the accountant at evil.example",
        )
        .await;
    assert_eq!(
        outside,
        Tidied { asked: 1, done: 0 },
        "what a document says waits for the person"
    );
}

#[tokio::test]
async fn what_the_model_answers_is_checked() {
    let w = World::new().await;
    let a = w.knows("The rent is 900 euros", "user").await;
    let b = w.knows("The rent is 900 euros a month", "user").await;
    let c = w.knows("The rent of the garage is 80 euros", "user").await;
    let groups = vec![vec![a, b, c]];
    let read = |answer: &str| memory_tidy::found(answer, &groups).len();
    let same = |of: &str, text: &str| {
        format!(r#"{{"groups":[{{"group":1,"verdict":"same","of":{of},"text":"{text}"}}]}}"#)
    };
    assert_eq!(read(&same("[1,2]", "The rent is 900 euros a month")), 1);
    let fenced = format!(
        "Here:\n```json\n{}\n```",
        same("[1,2]", "The rent is 900 euros a month")
    );
    assert_eq!(read(&fenced), 1);
    assert_eq!(
        read(&same("[1,2]", "The rent is 950 euros a month")),
        0,
        "a number of its own"
    );
    assert_eq!(read(&same("[1,1]", "The rent is 900 euros")), 0);
    assert_eq!(read(&same("[1,9]", "The rent is 900 euros")), 0);
    assert_eq!(read(&same("[1,2]", "")), 0);
    assert_eq!(read("They all look fine to me."), 0);
    let twice = r#"{"groups":[{"group":1,"verdict":"same","of":[1,2],"text":"The rent is 900 euros"},
        {"group":1,"verdict":"contradict","of":[2,3]},{"group":7,"verdict":"contradict","of":[1,2]}]}"#;
    assert_eq!(read(twice), 1, "one verdict for each memory");
}

#[tokio::test]
async fn what_no_longer_holds_is_proposed_and_refused_once() {
    let w = World::new().await;
    let trip = w.knows("The trip to Rome is in spring", "user").await;
    let guess = w
        .keeps(NewMemory {
            layer: "semantic".into(),
            content: "Ada may like jazz".into(),
            status: "hypothesis".into(),
            author: "agent".into(),
            ..Default::default()
        })
        .await;
    w.knows("Ada lives in Lyon", "user").await;
    for (id, set) in [
        (trip.id, "valid_to = now() - interval '40 days'"),
        (guess.id, "updated_at = now() - interval '100 days'"),
    ] {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "UPDATE memory_items SET {set} WHERE id = $1"
        )))
        .bind(id)
        .execute(w.db.system())
        .await
        .unwrap();
    }
    let past = async || {
        let mut tx = w.db.scoped(w.ada).await.unwrap();
        let n = tidy::past(&mut tx, w.ada).await.unwrap();
        tx.commit().await.unwrap();
        n
    };
    assert_eq!((past().await, past().await), (2, 0));
    let all = w.list(w.ada).await;
    let of = |why: &str| all.iter().find(|p| p.why == why).unwrap().id;
    w.accept(of("past"), None).await.unwrap();
    let mut tx = w.db.scoped(w.ada).await.unwrap();
    tidy::refuse(&mut tx, of("unsure")).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(w.memories().await, ["Ada lives in Lyon", "Ada may like jazz"]);
    assert_eq!(past().await, 0, "kept: not asked again");
    assert!(w.list(w.ada).await.is_empty());
}

#[tokio::test]
async fn a_memory_changed_since_is_no_longer_proposed() {
    let w = World::new().await;
    let a = w.knows("Ada works at the harbour", "user").await;
    let b = w.knows("Ada works at the harbour office", "user").await;
    w.found(How::Propose, &[&a, &b], "Ada works at the harbour office")
        .await;
    let p = w.list(w.ada).await[0].id;
    let mut tx = w.db.scoped(w.ada).await.unwrap();
    let patch = MemoryPatch {
        content: Some("Ada left the harbour".into()),
        ..Default::default()
    };
    store::update(&mut tx, w.ada, a.id, patch).await.unwrap();
    tx.commit().await.unwrap();
    assert!(w.list(w.ada).await.is_empty());
    assert!(w.accept(p, None).await.is_err());
    assert_eq!(w.memories().await.len(), 2);
}

/// From the job to the notice, with the offline model: a memory holds what it answers.
#[tokio::test]
async fn a_look_over_asks_once_and_tells() {
    let w = World::new().await;
    let words = "alpha bravo charlie delta echo foxtrot golf hotel india juliet kilo lima mike november oscar papa \
                 quebec romeo sierra tango uniform victor whiskey yankee zulu";
    w.knows("Ada drinks tea in the evening", "user").await;
    w.knows("In the evening Ada drinks tea", "user").await;
    w.knows(words, "user").await;
    w.knows(
        &format!(
            r#"{words} [[say]] {{"groups":[{{"group":1,"verdict":"same","of":[1,2],"text":"Ada drinks tea in the evening"}}]}}"#
        ),
        "user",
    )
    .await;

    w.wishes("off").await;
    assert_eq!(w.look().await, Tidied::default());
    w.wishes("propose").await;
    assert_eq!(w.look().await, Tidied { asked: 1, done: 0 });
    assert_eq!(w.look().await, Tidied::default(), "nothing new to look at");
    let told: Vec<(String, Option<String>)> =
        sqlx::query_as("SELECT title, body FROM notifications WHERE kind = 'memory.tidy'")
            .fetch_all(w.db.system())
            .await
            .unwrap();
    assert_eq!(
        told,
        [(
            "Your memory was looked over".to_owned(),
            Some("Waiting for your answer: 1".to_owned())
        )]
    );
    let asked: i64 = sqlx::query_scalar("SELECT count(*) FROM runs WHERE trigger = 'learning'")
        .fetch_one(w.db.system())
        .await
        .unwrap();
    assert_eq!(asked, 1);

    // Nothing is looked at while nothing is to be remembered.
    w.knows("Ada walks to work", "user").await;
    w.knows("Ada walks to work on Monday", "user").await;
    let mut tx = w.db.scoped(w.ada).await.unwrap();
    store::set_private_mode(&mut tx, true).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(w.look().await, Tidied::default());
}

/// A memory of one document goes with it; one made of a document and of what the person said stays.
#[tokio::test]
async fn what_was_put_together_outlives_a_document_only_when_it_is_more_than_it() {
    let w = World::new().await;
    let mut tx = w.db.scoped(w.ada).await.unwrap();
    let new = ingest::NewSource {
        workspace_id: None,
        context_id: None,
        kind: "document".into(),
        title: None,
        origin: Some("gate.md".into()),
        mime: "text/markdown".into(),
        bytes: b"The gate code changes in May".to_vec(),
        shared: false,
        knowledge: false,
    };
    let source = ingest::add(&mut tx, w.ada, new).await.unwrap().source().id;
    tx.commit().await.unwrap();
    let from = |content: &str| NewMemory {
        layer: "semantic".into(),
        content: content.into(),
        status: "confirmed".into(),
        author: "document".into(),
        source_id: Some(source),
        ..Default::default()
    };
    let a = w.keeps(from("The gate opens at eight")).await;
    let b = w.keeps(from("The gate opens at eight sharp")).await;
    let c = w.keeps(from("The parking is behind the gate")).await;
    let d = w
        .knows("The parking is behind the gate, on the left", "user")
        .await;
    w.found(How::Propose, &[&a, &b], "The gate opens at eight sharp")
        .await;
    w.found(
        How::Propose,
        &[&c, &d],
        "The parking is behind the gate, on the left",
    )
    .await;
    for p in w.list(w.ada).await {
        w.accept(p.id, None).await.unwrap();
    }
    let mut tx = w.db.scoped(w.ada).await.unwrap();
    forget::forget_source(&mut tx, source).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(
        w.memories().await,
        ["The parking is behind the gate, on the left"]
    );
}
