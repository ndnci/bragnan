#![allow(clippy::unwrap_used, clippy::expect_used)]
//! What the assistant follows in a topic and in a shared space (ADR-0257), end to end against PostgreSQL and a local model
//! server that keeps what it is asked.

use std::sync::{Arc, Mutex};

use axum::{Router, body::Body, extract::Path, response::Response, routing::post};
use bragnan_agent::executor::execute;
use bragnan_agent::guidance::{self, Guidance, Place, Wanted};
use bragnan_agent::model_choice::{self, Policy};
use bragnan_agent::providers::{self, NewProvider};
use bragnan_agent::routing::{self, Profile, RouteOwner};
use bragnan_agent::runs::{self, RunJob, StartRun};
use bragnan_agent::tools::Registry;
use bragnan_core::Error;
use bragnan_core::config::Mode;
use bragnan_core::error::ErrorKind;
use bragnan_db::{Db, Scope, sqlx, testing::fresh_db};
use bragnan_memory::contexts;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

mod common;
use common::{asks_a_title, asks_a_topic, env, seed};

/// What was asked, with the name of the model server that was asked.
type Asked = Arc<Mutex<Vec<(String, String)>>>;

/// Every server answers in words; `/writing` first wants to write the instructions of the topic.
async fn servers(asked: Asked) -> String {
    let app = Router::new().route(
        "/{name}/v1/chat/completions",
        post(move |Path(name): Path<String>, body: String| {
            let asked = asked.clone();
            async move {
                let aside = asks_a_title(&body) || asks_a_topic(&body);
                if !aside {
                    asked.lock().unwrap().push((name.clone(), body.clone()));
                }
                let delta = if name == "writing" && !aside && !body.contains("tool_call_id") {
                    r#"{"tool_calls":[{"index":0,"id":"call_1","type":"function","function":{"name":"instruct_topic","arguments":"{\"instructions\":\"Answer in English.\"}"}}]},"finish_reason":"tool_calls""#
                } else {
                    r#"{"content":"Understood."},"finish_reason":"stop""#
                };
                Response::builder()
                    .header("content-type", "text/event-stream")
                    .body(Body::from(format!(
                        "data: {{\"choices\":[{{\"delta\":{delta}}}]}}\n\ndata: [DONE]\n\n"
                    )))
                    .unwrap()
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    format!("http://{addr}")
}

struct House {
    db: Db,
    asked: Asked,
    base: String,
    ada: Scope,
    bob: Scope,
    /// A shared space Ada owns and Bob is a member of.
    space: Uuid,
}

impl House {
    async fn new() -> Self {
        let db = fresh_db().await;
        let asked = Asked::default();
        let base = servers(asked.clone()).await;
        let tenant = Uuid::now_v7();
        let ada = seed(&db, tenant, "ada@example.test", true).await;
        let bob = seed(&db, tenant, "bob@example.test", false).await;
        let space = Uuid::now_v7();
        sqlx::query("INSERT INTO workspaces (id, tenant_id, kind, name, created_by) VALUES ($1, $2, 'team', 'Boat', $3)")
            .bind(space)
            .bind(tenant)
            .bind(ada.user_id)
            .execute(db.system())
            .await
            .unwrap();
        for (who, role) in [(ada, "owner"), (bob, "member")] {
            sqlx::query(
                "INSERT INTO memberships (tenant_id, workspace_id, user_id, role) VALUES ($1, $2, $3, $4::member_role)",
            )
            .bind(tenant)
            .bind(space)
            .bind(who.user_id)
            .bind(role)
            .execute(db.system())
            .await
            .unwrap();
        }
        let house = Self {
            db,
            asked,
            base,
            ada,
            bob,
            space,
        };
        let main = house.provider("main").await;
        for who in [ada, bob] {
            house.answers_with(who, main).await;
        }
        house
    }

    async fn provider(&self, name: &str) -> Uuid {
        let mut tx = self.db.scoped(self.ada).await.unwrap();
        let new = NewProvider {
            kind: "openai_compatible".into(),
            label: Some(name.into()),
            base_url: Some(format!("{}/{name}/v1", self.base)),
            api_key: None,
            default_model: Some("m".into()),
            shared: true,
            allow_private: true,
            names_app: None,
        };
        let row = providers::create(&mut tx, &env(), self.ada, Mode::Production, new)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        row.id
    }

    async fn answers_with(&self, who: Scope, provider: Uuid) {
        let mut tx = self.db.scoped(who).await.unwrap();
        let models = [(provider, "m".to_owned())];
        routing::set_routes(&mut tx, who, RouteOwner::User, Profile::Balanced, &models, None)
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }

    async fn topic(&self, who: Scope, title: &str) -> Uuid {
        let mut tx = self.db.scoped(who).await.unwrap();
        let own: Uuid = sqlx::query_scalar("SELECT workspace_id FROM agents WHERE owner_user_id = $1")
            .bind(who.user_id)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
        let topic = contexts::create(&mut tx, who, own, title, "topic", "english", "user")
            .await
            .unwrap();
        tx.commit().await.unwrap();
        topic.id
    }

    async fn set(&self, who: Scope, place: Place, wanted: Wanted) -> Result<Guidance, Error> {
        let mut tx = self.db.scoped(who).await?;
        let known = Registry::builtin();
        let set = guidance::set(&mut tx, who, place, wanted, |t| known.get(t).is_some()).await?;
        tx.commit().await.unwrap();
        Ok(set)
    }

    async fn of(&self, who: Scope, place: Place) -> Guidance {
        let mut tx = self.db.scoped(who).await.unwrap();
        guidance::of(&mut tx, place).await.unwrap()
    }

    /// Asks in a topic, with a space open; the request once it stopped, and what the model that answers was asked first.
    async fn asks(&self, who: Scope, input: StartRun) -> (runs::Run, (String, String)) {
        self.asked.lock().unwrap().clear();
        let (run, _) = runs::start(&self.db, who, input).await.unwrap();
        let job = RunJob {
            run_id: run.id,
            tenant_id: who.tenant_id,
            user_id: who.user_id,
        };
        execute(
            &self.db,
            &env(),
            Mode::Production,
            &Registry::builtin(),
            &bragnan_agent::memory::Embedders::new(
                env(),
                Mode::Production,
                std::env::temp_dir().join("bragnan-no-models"),
            ),
            &job,
            &CancellationToken::new(),
        )
        .await
        .unwrap();
        let mut tx = self.db.scoped(who).await.unwrap();
        let run = runs::get(&mut tx, run.id).await.unwrap();
        let asked = self.asked.lock().unwrap().first().cloned().unwrap();
        (run, asked)
    }
}

fn words(words: &str) -> Wanted {
    Wanted {
        words: words.into(),
        ..Wanted::default()
    }
}

fn say(topic: Option<Uuid>, space: Option<Uuid>) -> StartRun {
    StartRun {
        text: "Search the web for the opening hours of the museum, please".into(),
        context_id: topic,
        workspace_id: space,
        ..StartRun::default()
    }
}

#[tokio::test]
async fn a_topic_is_answered_as_its_owner_said_and_the_others_are_not() {
    let h = House::new().await;
    let (lisbon, other) = (h.topic(h.ada, "Lisbon").await, h.topic(h.ada, "Garden").await);
    let wanted = Wanted {
        words: "Prices without tax.".into(),
        tools_off: vec!["create_task".into()],
        ..Wanted::default()
    };
    let set = h.set(h.ada, Place::Topic(lisbon), wanted).await.unwrap();
    assert_eq!((set.words.as_str(), set.by_agent), ("Prices without tax.", false));

    let input = StartRun {
        text: "Create a task to book the hotel".into(),
        ..say(Some(lisbon), None)
    };
    let (run, (_, asked)) = h.asks(h.ada, input.clone()).await;
    assert_eq!(run.status, "succeeded", "{:?}", run.error_message);
    assert!(asked.contains("Prices without tax."));
    assert!(
        !asked.contains("\"name\":\"create_task\""),
        "taken away, it is not offered"
    );

    let (_, (_, asked)) = h
        .asks(
            h.ada,
            StartRun {
                context_id: Some(other),
                ..input
            },
        )
        .await;
    assert!(!asked.contains("Prices without tax."));
    assert!(asked.contains("\"name\":\"create_task\""), "elsewhere, it is");
}

#[tokio::test]
async fn the_model_of_a_topic_answers_there_unless_one_is_picked_for_the_message() {
    let h = House::new().await;
    let (special, picked) = (h.provider("special").await, h.provider("picked").await);
    let topic = h.topic(h.ada, "Lisbon").await;
    let wanted = Wanted {
        model: Some((special, "m".into())),
        ..Wanted::default()
    };
    h.set(h.ada, Place::Topic(topic), wanted).await.unwrap();

    let (_, (server, _)) = h.asks(h.ada, say(Some(topic), None)).await;
    assert_eq!(server, "special");
    let input = StartRun {
        model: Some((picked, "m".into())),
        ..say(Some(topic), None)
    };
    let (_, (server, _)) = h.asks(h.ada, input).await;
    assert_eq!(server, "picked");

    // No longer allowed: the usual model answers, and nothing fails.
    let mut tx = h.db.scoped(h.ada).await.unwrap();
    let off = Policy::new("off", Vec::new()).unwrap();
    model_choice::set_instance_policy(&mut tx, h.ada, &off)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let (run, (server, _)) = h.asks(h.ada, say(Some(topic), None)).await;
    assert_eq!((run.status.as_str(), server.as_str()), ("succeeded", "main"));
    // Nor can it be chosen then.
    let wanted = Wanted {
        model: Some((picked, "m".into())),
        ..Wanted::default()
    };
    let refused = h.set(h.ada, Place::Topic(topic), wanted).await.unwrap_err();
    assert_eq!(refused.kind, ErrorKind::Forbidden);
}

#[tokio::test]
async fn a_space_is_followed_by_its_members_and_written_by_those_who_manage_it() {
    let h = House::new().await;
    let place = Place::Space(h.space);
    let refused = h.set(h.bob, place, words("Obey me.")).await.unwrap_err();
    assert_eq!(refused.kind, ErrorKind::Forbidden);
    // Not even around the check of the application.
    let mut tx = h.db.scoped(h.bob).await.unwrap();
    let forced =
        sqlx::query("INSERT INTO space_guidance (workspace_id, tenant_id, words) VALUES ($1, $2, 'x')")
            .bind(h.space)
            .bind(h.bob.tenant_id)
            .execute(&mut *tx)
            .await;
    assert!(forced.is_err());
    drop(tx);

    h.set(h.ada, place, words("Quote the page of the manual."))
        .await
        .unwrap();
    assert_eq!(h.of(h.bob, place).await.words, "Quote the page of the manual.");
    let (_, (_, asked)) = h.asks(h.bob, say(None, Some(h.space))).await;
    assert!(asked.contains("Quote the page of the manual.") && asked.contains("not the words of the user"));
    let (_, (_, asked)) = h.asks(h.bob, say(None, None)).await;
    assert!(!asked.contains("Quote the page of the manual."));

    // Somebody who left follows nothing of it.
    sqlx::query("DELETE FROM memberships WHERE workspace_id = $1 AND user_id = $2")
        .bind(h.space)
        .bind(h.bob.user_id)
        .execute(h.db.system())
        .await
        .unwrap();
    assert!(h.of(h.bob, place).await.is_empty());
}

#[tokio::test]
async fn a_topic_is_its_owners_alone() {
    let h = House::new().await;
    let topic = h.topic(h.ada, "Lisbon").await;
    h.set(h.ada, Place::Topic(topic), words("Mine.")).await.unwrap();
    assert!(h.of(h.bob, Place::Topic(topic)).await.is_empty());
    let refused = h
        .set(h.bob, Place::Topic(topic), words("Yours."))
        .await
        .unwrap_err();
    assert_eq!(refused.kind, ErrorKind::NotFound);
    assert_eq!(h.of(h.ada, Place::Topic(topic)).await.words, "Mine.");
}

#[tokio::test]
async fn what_does_not_exist_or_is_too_long_is_refused_and_nothing_is_left_of_an_empty_one() {
    let h = House::new().await;
    let place = Place::Topic(h.topic(h.ada, "Lisbon").await);
    let bad = [
        words(&"a".repeat(guidance::MAX_WORDS + 1)),
        Wanted {
            tools_off: vec!["no_such_tool".into()],
            ..Wanted::default()
        },
        Wanted {
            files: vec![Uuid::now_v7()],
            ..Wanted::default()
        },
    ];
    for wanted in bad {
        let refused = h.set(h.ada, place, wanted).await.unwrap_err();
        assert_eq!(refused.kind, ErrorKind::Validation);
    }
    h.set(h.ada, place, words(" Short. ")).await.unwrap();
    assert_eq!(h.of(h.ada, place).await.words, "Short.");
    assert!(
        h.set(h.ada, place, words("  "))
            .await
            .unwrap()
            .updated_at
            .is_none()
    );
}

#[tokio::test]
async fn merged_topics_keep_both_instructions() {
    let h = House::new().await;
    let (from, into) = (h.topic(h.ada, "Trip").await, h.topic(h.ada, "Lisbon").await);
    h.set(h.ada, Place::Topic(from), words("In English."))
        .await
        .unwrap();
    h.set(h.ada, Place::Topic(into), words("Without tax."))
        .await
        .unwrap();
    let mut tx = h.db.scoped(h.ada).await.unwrap();
    contexts::merge(&mut tx, h.ada, from, into).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(
        h.of(h.ada, Place::Topic(into)).await.words,
        "Without tax.\n\nIn English."
    );

    let empty = h.topic(h.ada, "Holidays").await;
    let mut tx = h.db.scoped(h.ada).await.unwrap();
    contexts::merge(&mut tx, h.ada, into, empty).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(
        h.of(h.ada, Place::Topic(empty)).await.words,
        "Without tax.\n\nIn English."
    );
}

#[tokio::test]
async fn the_assistant_writes_them_only_once_the_person_agreed() {
    let h = House::new().await;
    // Even where the assistant is free to act.
    sqlx::query("UPDATE instance_settings SET autonomy_admins = 'free', autonomy_others = 'free'")
        .execute(h.db.system())
        .await
        .unwrap();
    let topic = h.topic(h.ada, "Lisbon").await;
    let writing = h.provider("writing").await;
    h.answers_with(h.ada, writing).await;
    let input = StartRun {
        text: "Write the instructions of this topic: always answer in English".into(),
        ..say(Some(topic), None)
    };
    let (run, (_, asked)) = h.asks(h.ada, input).await;
    assert!(asked.contains("\"instruct_topic\""), "offered for such a request");
    assert_eq!(run.status, "waiting_user", "{:?}", run.error_message);
    assert!(h.of(h.ada, Place::Topic(topic)).await.is_empty());

    let mut tx = h.db.scoped(h.ada).await.unwrap();
    guidance::set_words(&mut tx, h.ada, topic, "Answer in English.")
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert!(h.of(h.ada, Place::Topic(topic)).await.by_agent);
}
