#![allow(clippy::unwrap_used, clippy::expect_used)]
// cspell:ignore chiffr
//! Talking to the assistant from Telegram, WhatsApp and Zulip (C-002), end to end against PostgreSQL,
//! the real executor with the offline model, and the stand-in for the chat apps' APIs
//! (`bragnan_channels::testing`) that records every call.

use bragnan_agent::chat;
use bragnan_agent::executor::execute;
use bragnan_agent::runs::{self, RunJob};
use bragnan_agent::tools::Registry;
use bragnan_channels::links;
use bragnan_channels::places::{self, At, Named};
use bragnan_channels::testing::FakeChats;
use bragnan_channels::{Channel, Clients, Inbound, Kind};
use bragnan_core::config::Mode;
use bragnan_db::{Db, Scope, sqlx, testing::fresh_db};
use bragnan_tasks::{Actor, Fields, NewTask};
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

mod common;
use common::{env, seed};

fn sent(calls: &FakeChats, method: &str) -> Vec<Value> {
    calls.sent(method)
}

fn texts(calls: &FakeChats) -> Vec<String> {
    calls.texts()
}

/// What somebody writes in their own chat, which Telegram names after them.
fn text(id: u32, from: &str, text: &str) -> Inbound {
    Inbound {
        at: At {
            sender: Some(from.into()),
            ..At::default()
        },
        update_id: id.to_string(),
        from: from.into(),
        lang: None,
        kind: Kind::Text {
            name: "Ada".into(),
            text: text.into(),
        },
    }
}

async fn code(db: &Db, scope: Scope, channel: Channel) -> String {
    let mut tx = db.scoped(scope).await.unwrap();
    let (code, _) = links::create_code(&mut tx, scope, channel).await.unwrap();
    tx.commit().await.unwrap();
    code
}

async fn run_once(db: &Db, scope: Scope, run_id: Uuid) {
    execute(
        db,
        &env(),
        Mode::Test,
        &Registry::builtin(),
        &bragnan_agent::memory::Embedders::new(
            env(),
            Mode::Test,
            std::env::temp_dir().join("bragnan-no-models"),
        ),
        &RunJob {
            run_id,
            tenant_id: scope.tenant_id,
            user_id: scope.user_id,
        },
        &CancellationToken::new(),
    )
    .await
    .unwrap();
}

async fn chat_run(db: &Db) -> Uuid {
    sqlx::query_scalar("SELECT run_id FROM chat_runs ORDER BY created_at DESC LIMIT 1")
        .fetch_one(db.system())
        .await
        .unwrap()
}

async fn status(db: &Db, scope: Scope, run: Uuid) -> String {
    let mut tx = db.scoped(scope).await.unwrap();
    runs::get(&mut tx, run).await.unwrap().status
}

/// A task to delete: `delete_task` is the reference sensitive write.
async fn task(db: &Db, scope: Scope, title: &str) -> Uuid {
    let mut tx = db.scoped(scope).await.unwrap();
    let t = bragnan_tasks::create(
        &mut tx,
        Actor::user(scope.user_id),
        NewTask {
            workspace_id: None,
            title: title.into(),
            fields: Fields::default(),
            proposed: false,
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    t.id
}

async fn exists(db: &Db, task: Uuid) -> bool {
    sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM tasks WHERE id = $1)")
        .bind(task)
        .fetch_one(db.system())
        .await
        .unwrap()
}

#[tokio::test]
async fn telegram_link_talk_and_approve_from_the_chat() {
    let db = fresh_db().await;
    let calls = FakeChats::start().await;
    let cl = calls.clients();
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
    let bob = seed(&db, Uuid::now_v7(), "bob@example.test", false).await;

    // An unknown chat only gets instructions, and starts nothing.
    chat::handle(&db, &cl, Channel::TELEGRAM, text(1, "777", "hello"))
        .await
        .unwrap();
    assert!(texts(&calls)[0].contains("not linked"));
    let runs: i64 = sqlx::query_scalar("SELECT count(*) FROM runs")
        .fetch_one(db.system())
        .await
        .unwrap();
    assert_eq!(runs, 0);

    // A wrong code, then the right one (as sent by the t.me link).
    chat::handle(&db, &cl, Channel::TELEGRAM, text(2, "777", "/start ZZZZ2345"))
        .await
        .unwrap();
    assert!(texts(&calls)[1].contains("not valid"));
    let c = code(&db, ada, Channel::TELEGRAM).await;
    chat::handle(
        &db,
        &cl,
        Channel::TELEGRAM,
        text(3, "777", &format!("/start {c}")),
    )
    .await
    .unwrap();
    assert!(texts(&calls)[2].contains("now linked"));
    let mut tx = db.scoped(ada).await.unwrap();
    let mine = links::list(&mut tx).await.unwrap();
    drop(tx);
    assert_eq!(
        (
            mine.len(),
            mine[0].external_id.as_str(),
            mine[0].display_name.as_str()
        ),
        (1, "777", "Ada")
    );
    // A code works once.
    chat::handle(
        &db,
        &cl,
        Channel::TELEGRAM,
        text(4, "778", &format!("/start {c}")),
    )
    .await
    .unwrap();
    assert!(texts(&calls)[3].contains("not valid"));
    // Bob cannot see Ada's link.
    let mut tx = db.scoped(bob).await.unwrap();
    assert!(links::list(&mut tx).await.unwrap().is_empty());
    drop(tx);

    // A message starts a run, with "typing…" shown.
    let rent = task(&db, ada, "Pay the rent").await;
    chat::handle(
        &db,
        &cl,
        Channel::TELEGRAM,
        text(
            5,
            "777",
            &format!(r#"Delete it [[tool:delete_task {{"id":"{rent}"}}]]"#),
        ),
    )
    .await
    .unwrap();
    assert_eq!(sent(&calls, "sendChatAction").len(), 1);
    let run = chat_run(&db).await;
    // The same update again (a retried webhook) is ignored.
    chat::handle(&db, &cl, Channel::TELEGRAM, text(5, "777", "again"))
        .await
        .unwrap();
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM chat_runs")
        .fetch_one(db.system())
        .await
        .unwrap();
    assert_eq!(count, 1);

    // The run waits for approval: the chat gets Allow / Deny buttons, once.
    run_once(&db, ada, run).await;
    assert_eq!(status(&db, ada, run).await, "waiting_user");
    assert_eq!(chat::relay(&db, &cl).await.unwrap(), 1);
    assert_eq!(chat::relay(&db, &cl).await.unwrap(), 0);
    let ask = sent(&calls, "sendMessage").pop().unwrap();
    assert!(ask["text"].as_str().unwrap().contains("Delete a task"));
    let row = &ask["reply_markup"]["inline_keyboard"][0];
    assert_eq!(
        (row[0]["text"].as_str(), row[1]["text"].as_str()),
        (Some("Allow"), Some("Deny"))
    );
    let allow = row[0]["callback_data"].as_str().unwrap().to_owned();
    let message_ref: String = sqlx::query_scalar("SELECT message_ref FROM chat_prompts")
        .fetch_one(db.system())
        .await
        .unwrap();

    // Someone else's chat pressing a forged button changes nothing.
    let b = code(&db, bob, Channel::TELEGRAM).await;
    chat::handle(
        &db,
        &cl,
        Channel::TELEGRAM,
        text(6, "888", &format!("/start {b}")),
    )
    .await
    .unwrap();
    chat::handle(
        &db,
        &cl,
        Channel::TELEGRAM,
        Inbound {
            at: At::default(),
            update_id: "7".into(),
            from: "888".into(),
            lang: None,
            kind: Kind::Button {
                data: allow.clone(),
                callback_id: Some("cb-bob".into()),
                message_ref: None,
            },
        },
    )
    .await
    .unwrap();
    assert_eq!(status(&db, ada, run).await, "waiting_user");
    let answered = sent(&calls, "answerCallbackQuery");
    assert_ne!(answered[0]["text"].as_str(), Some("Allowed."));

    // Ada presses Allow: decided, the message loses its buttons, the run goes on.
    chat::handle(
        &db,
        &cl,
        Channel::TELEGRAM,
        Inbound {
            at: At::default(),
            update_id: "8".into(),
            from: "777".into(),
            lang: None,
            kind: Kind::Button {
                data: allow,
                callback_id: Some("cb-ada".into()),
                message_ref: Some(message_ref.clone()),
            },
        },
    )
    .await
    .unwrap();
    assert_eq!(sent(&calls, "answerCallbackQuery")[1]["text"], "Allowed.");
    let edit = sent(&calls, "editMessageText").pop().unwrap();
    assert_eq!(edit["message_id"].to_string(), message_ref);
    assert!(edit["text"].as_str().unwrap().starts_with("✅ Allowed:"));
    assert_eq!(status(&db, ada, run).await, "queued");
    run_once(&db, ada, run).await;
    assert_eq!(status(&db, ada, run).await, "succeeded");
    assert!(!exists(&db, rent).await);

    // The answer goes back to the chat, once.
    let before = sent(&calls, "sendMessage").len();
    assert_eq!(chat::relay(&db, &cl).await.unwrap(), 1);
    assert_eq!(chat::relay(&db, &cl).await.unwrap(), 0);
    let answer = sent(&calls, "sendMessage").pop().unwrap();
    assert_eq!(sent(&calls, "sendMessage").len(), before + 1);
    assert_eq!(answer["chat_id"], "777");
    assert!(!answer["text"].as_str().unwrap().is_empty());

    // With approvals from the chat turned off, a request only points to the app.
    let mut tx = db.scoped(ada).await.unwrap();
    let id = links::list(&mut tx).await.unwrap()[0].id;
    links::set_approvals(&mut tx, id, false).await.unwrap();
    tx.commit().await.unwrap();
    let plants = task(&db, ada, "Water the plants").await;
    chat::handle(
        &db,
        &cl,
        Channel::TELEGRAM,
        text(
            9,
            "777",
            &format!(r#"Delete it [[tool:delete_task {{"id":"{plants}"}}]]"#),
        ),
    )
    .await
    .unwrap();
    let run = chat_run(&db).await;
    run_once(&db, ada, run).await;
    chat::relay(&db, &cl).await.unwrap();
    let ask = sent(&calls, "sendMessage").pop().unwrap();
    assert!(ask["text"].as_str().unwrap().contains("in the Bragnan app"));
    assert!(ask.get("reply_markup").is_none());

    // /unlink unlinks; the chat is a stranger again.
    chat::handle(&db, &cl, Channel::TELEGRAM, text(10, "777", "/unlink"))
        .await
        .unwrap();
    assert!(texts(&calls).last().unwrap().contains("no longer linked"));
    chat::handle(&db, &cl, Channel::TELEGRAM, text(11, "777", "hello?"))
        .await
        .unwrap();
    assert!(texts(&calls).last().unwrap().contains("not linked"));
    let audit: Vec<String> =
        sqlx::query_scalar("SELECT action FROM audit_log WHERE action LIKE 'chat.%' ORDER BY created_at")
            .fetch_all(db.system())
            .await
            .unwrap();
    assert_eq!(audit, vec!["chat.linked", "chat.linked", "chat.unlinked"]);
}

/// The mouse of a computer of this person was used, so long ago.
async fn hands_used(db: &Db, scope: Scope, minutes_ago: i32) {
    let computer = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO sessions (id, tenant_id, user_id, token_hash, kind, expires_at)
         VALUES ($1, $2, $3, $4, 'computer', now() + interval '1 day')",
    )
    .bind(computer)
    .bind(scope.tenant_id)
    .bind(scope.user_id)
    .bind(computer.as_bytes().as_slice())
    .execute(db.system())
    .await
    .unwrap();
    sqlx::query("INSERT INTO computers (id, tenant_id, user_id, system) VALUES ($1, $2, $3, 'linux')")
        .bind(computer)
        .bind(scope.tenant_id)
        .bind(scope.user_id)
        .execute(db.system())
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO computer_orders (id, tenant_id, user_id, computer_id, line, approved, outside, number, taken_at)
         VALUES ($1, $2, $3, $4, $5, true, false, 1, now() - make_interval(mins => $6))",
    )
    .bind(Uuid::now_v7())
    .bind(scope.tenant_id)
    .bind(scope.user_id)
    .bind(computer)
    .bind(format!("{}press", bragnan_computer::order::ACTS))
    .bind(minutes_ago)
    .execute(db.system())
    .await
    .unwrap();
}

/// The chat may be open on the computer whose mouse the assistant uses: it would answer its own question.
#[tokio::test]
async fn nothing_is_allowed_from_a_chat_while_the_mouse_is_used() {
    let db = fresh_db().await;
    let calls = FakeChats::start().await;
    let cl = calls.clients();
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
    let bob = seed(&db, Uuid::now_v7(), "bob@example.test", false).await;
    let c = code(&db, ada, Channel::TELEGRAM).await;
    let hello = text(1, "777", &format!("/start {c}"));
    chat::handle(&db, &cl, Channel::TELEGRAM, hello).await.unwrap();

    // A request that waits for a yes, with its buttons.
    let ask = async |update: u32, title: &str| {
        let task = task(&db, ada, title).await;
        let order = format!(r#"Delete it [[tool:delete_task {{"id":"{task}"}}]]"#);
        chat::handle(&db, &cl, Channel::TELEGRAM, text(update, "777", &order))
            .await
            .unwrap();
        let run = chat_run(&db).await;
        run_once(&db, ada, run).await;
        chat::relay(&db, &cl).await.unwrap();
        let ask = sent(&calls, "sendMessage").pop().unwrap();
        let row = &ask["reply_markup"]["inline_keyboard"][0];
        let button = |i: usize| row[i]["callback_data"].as_str().unwrap().to_owned();
        (task, run, button(0), button(1))
    };
    let press = async |update: u32, data: &str| {
        let pressed = Inbound {
            at: At::default(),
            update_id: update.to_string(),
            from: "777".into(),
            lang: None,
            kind: Kind::Button {
                data: data.into(),
                callback_id: Some(format!("cb-{update}")),
                message_ref: None,
            },
        };
        chat::handle(&db, &cl, Channel::TELEGRAM, pressed).await.unwrap();
        let told = sent(&calls, "answerCallbackQuery").pop().unwrap();
        told["text"].as_str().unwrap().to_owned()
    };

    // Used a moment ago: no yes from here, and the request still waits. A no is always taken.
    hands_used(&db, ada, 2).await;
    let (plants, watering, _, deny) = ask(2, "Water the plants").await;
    assert_eq!(press(3, &deny).await, "Denied.");
    run_once(&db, ada, watering).await;
    assert!(exists(&db, plants).await);
    let (rent, run, allow, _) = ask(4, "Pay the rent").await;
    assert!(press(5, &allow).await.contains("mouse and keyboard"));
    assert_eq!(status(&db, ada, run).await, "waiting_user");

    // Long after, the chat answers again, whatever the computers of other people do.
    sqlx::query("UPDATE computer_orders SET taken_at = now() - interval '1 hour'")
        .execute(db.system())
        .await
        .unwrap();
    hands_used(&db, bob, 1).await;
    assert_eq!(press(6, &allow).await, "Allowed.");
    run_once(&db, ada, run).await;
    assert!(!exists(&db, rent).await);
}

/// A message written where a request waits for the person answers it (ADR-0241): what waits is not done, its buttons go,
/// and the same request goes on.
#[tokio::test]
async fn a_message_answers_the_request_that_waits() {
    let db = fresh_db().await;
    let calls = FakeChats::start().await;
    let cl = calls.clients();
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
    let c = code(&db, ada, Channel::TELEGRAM).await;
    let say = async |update: u32, words: &str| {
        chat::handle(&db, &cl, Channel::TELEGRAM, text(update, "777", words))
            .await
            .unwrap();
    };
    say(1, &format!("/start {c}")).await;
    let rent = task(&db, ada, "Pay the rent").await;
    say(2, &format!(r#"Delete it [[tool:delete_task {{"id":"{rent}"}}]]"#)).await;
    let run = chat_run(&db).await;
    run_once(&db, ada, run).await;
    chat::relay(&db, &cl).await.unwrap();
    assert_eq!(status(&db, ada, run).await, "waiting_user");

    say(3, "yes, but keep it until Friday").await;
    let edit = sent(&calls, "editMessageText").pop().unwrap();
    assert!(edit["text"].as_str().unwrap().contains("Denied"), "{edit}");
    assert_eq!(chat_run(&db).await, run, "no request of its own");
    assert_eq!(status(&db, ada, run).await, "queued");
    run_once(&db, ada, run).await;
    assert_eq!(status(&db, ada, run).await, "succeeded");
    assert!(exists(&db, rent).await);

    // Nothing waits any more: the next message is a request.
    say(4, "thanks").await;
    assert_ne!(chat_run(&db).await, run);
}

#[tokio::test]
async fn whatsapp_link_answer_and_the_24_hour_window() {
    let db = fresh_db().await;
    let calls = FakeChats::start().await;
    let cl = calls.clients();
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", false).await;

    let c = code(&db, ada, Channel::WHATSAPP).await;
    chat::handle(
        &db,
        &cl,
        Channel::WHATSAPP,
        text(1, "33612345678", &format!("link {c}")),
    )
    .await
    .unwrap();
    assert!(texts(&calls)[0].contains("now linked"));

    // A sticker, a place on a map…: what is read here is said.
    chat::handle(
        &db,
        &cl,
        Channel::WHATSAPP,
        Inbound {
            at: At::default(),
            update_id: "wamid.sticker".into(),
            from: "33612345678".into(),
            lang: None,
            kind: Kind::Other,
        },
    )
    .await
    .unwrap();
    assert!(texts(&calls)[1].contains("not this one"));

    chat::handle(
        &db,
        &cl,
        Channel::WHATSAPP,
        text(2, "33612345678", "What can you do?"),
    )
    .await
    .unwrap();
    let run = chat_run(&db).await;
    run_once(&db, ada, run).await;
    assert_eq!(chat::relay(&db, &cl).await.unwrap(), 1);
    let answer = sent(&calls, "messages").pop().unwrap();
    assert_eq!(
        (answer["to"].as_str(), answer["type"].as_str()),
        (Some("33612345678"), Some("text"))
    );
    assert!(
        answer["text"]["body"]
            .as_str()
            .unwrap()
            .starts_with("Offline test model")
    );

    // Outside the 24-hour window, no free-form message is sent (and none is retried).
    chat::handle(&db, &cl, Channel::WHATSAPP, text(3, "33612345678", "And now?"))
        .await
        .unwrap();
    let run = chat_run(&db).await;
    run_once(&db, ada, run).await;
    sqlx::query("UPDATE chat_links SET last_inbound_at = now() - interval '25 hours'")
        .execute(db.system())
        .await
        .unwrap();
    let before = sent(&calls, "messages").len();
    assert_eq!(chat::relay(&db, &cl).await.unwrap(), 0);
    assert_eq!(sent(&calls, "messages").len(), before);
    let replied: i64 = sqlx::query_scalar("SELECT count(*) FROM chat_runs WHERE replied_at IS NULL")
        .fetch_one(db.system())
        .await
        .unwrap();
    assert_eq!(replied, 0);

    // A linked person's one-word message that looks like a code is a message, not a code.
    chat::handle(&db, &cl, Channel::WHATSAPP, text(5, "33612345678", "strength"))
        .await
        .unwrap();
    let words: Vec<String> =
        sqlx::query_scalar("SELECT content FROM messages WHERE role = 'user' ORDER BY created_at")
            .fetch_all(db.system())
            .await
            .unwrap();
    assert_eq!(words.last().map(String::as_str), Some("strength"));

    // The word alone unlinks too.
    chat::handle(&db, &cl, Channel::WHATSAPP, text(4, "33612345678", "Unlink"))
        .await
        .unwrap();
    assert!(
        links::find(&db, Channel::WHATSAPP, "33612345678")
            .await
            .unwrap()
            .is_none()
    );
}

/// An answer with a chart and, last, a question.
const DRAWN: &str = r#"Savings grow.

```view:chart
{"type": "bar", "title": "Savings", "labels": ["2026", "2027"], "series": [{"values": [10, 20]}]}
```

```view:choices
{"question": "Which day?", "options": [{"label": "Friday"}, {"label": "Saturday, late in the evening"}]}
```"#;

/// A run of the chat that ended with this answer.
async fn answered(db: &Db, cl: &Clients, scope: Scope, channel: Channel, from: &str, answer: &str) -> Uuid {
    chat::handle(db, cl, channel, text(901, from, "Where are my savings?"))
        .await
        .unwrap();
    let run = chat_run(db).await;
    run_once(db, scope, run).await;
    sqlx::query("UPDATE messages SET content = $2 WHERE run_id = $1 AND role = 'agent'")
        .bind(run)
        .bind(answer)
        .execute(db.system())
        .await
        .unwrap();
    assert_eq!(chat::relay(db, cl).await.unwrap(), 1);
    run
}

#[tokio::test]
async fn charts_are_pictures_and_a_question_is_answered_with_a_press() {
    let db = fresh_db().await;
    let calls = FakeChats::start().await;
    let cl = calls.clients();
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
    let bob = seed(&db, Uuid::now_v7(), "bob@example.test", false).await;
    for (scope, from, id) in [(ada, "42", 1), (bob, "77", 2)] {
        let c = code(&db, scope, Channel::TELEGRAM).await;
        chat::handle(
            &db,
            &cl,
            Channel::TELEGRAM,
            text(id, from, &format!("/start {c}")),
        )
        .await
        .unwrap();
    }
    let run = answered(&db, &cl, ada, Channel::TELEGRAM, "42", DRAWN).await;

    let photo = sent(&calls, "sendPhoto").pop().unwrap()["multipart"].to_string();
    assert!(photo.contains("PNG") && photo.contains("Savings"));
    let messages = sent(&calls, "sendMessage");
    let [.., said, asked] = &messages[..] else {
        panic!("{messages:?}")
    };
    assert_eq!(said["text"], "Savings grow.");
    assert_eq!(asked["text"], "Which day?");
    let buttons = asked["reply_markup"]["inline_keyboard"].as_array().unwrap();
    assert_eq!(buttons.len(), 2, "long answers are one under the other");
    let data = buttons[1][0]["callback_data"].as_str().unwrap().to_owned();
    assert!(data.len() <= 64);

    let press = |id: &str, from: &str, data: &str| Inbound {
        at: At::default(),
        update_id: id.into(),
        from: from.into(),
        lang: None,
        kind: Kind::Button {
            data: data.into(),
            callback_id: Some("cb".into()),
            message_ref: Some("5".into()),
        },
    };
    let runs = async || -> i64 {
        sqlx::query_scalar("SELECT count(*) FROM runs")
            .fetch_one(db.system())
            .await
            .unwrap()
    };
    // The question of someone else, or an answer that is not there, starts nothing.
    for (id, from, data) in [
        ("p1", "77", data.clone()),
        ("p2", "42", format!("c:{run}:9")),
        ("p3", "42", "c:x:y".to_owned()),
    ] {
        chat::handle(&db, &cl, Channel::TELEGRAM, press(id, from, &data))
            .await
            .unwrap();
        assert_eq!(runs().await, 1);
    }
    chat::handle(&db, &cl, Channel::TELEGRAM, press("p4", "42", &data))
        .await
        .unwrap();
    assert_eq!(runs().await, 2);
    let (same, said): (bool, String) = sqlx::query_as(
        "SELECT a.conversation_id = b.conversation_id, m.content
         FROM runs a JOIN messages m ON m.id = a.input_message_id, runs b WHERE a.id <> $1 AND b.id = $1",
    )
    .bind(run)
    .fetch_one(db.system())
    .await
    .unwrap();
    assert!(same);
    assert_eq!(said, "Saturday, late in the evening");
    let settled = sent(&calls, "editMessageText").pop().unwrap();
    assert_eq!(settled["text"], "Which day?\n✅ Saturday, late in the evening");
}

#[tokio::test]
async fn whatsapp_gets_the_picture_by_its_id() {
    let db = fresh_db().await;
    let calls = FakeChats::start().await;
    let cl = calls.clients();
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
    let c = code(&db, ada, Channel::WHATSAPP).await;
    chat::handle(
        &db,
        &cl,
        Channel::WHATSAPP,
        text(1, "33612345678", &format!("link {c}")),
    )
    .await
    .unwrap();
    answered(&db, &cl, ada, Channel::WHATSAPP, "33612345678", DRAWN).await;
    let messages = sent(&calls, "messages");
    let [.., picture, said, asked] = &messages[..] else {
        panic!("{messages:?}")
    };
    assert_eq!(picture["image"], json!({ "id": "media-1", "caption": "Savings" }));
    assert_eq!(said["text"]["body"], "Savings grow.");
    assert_eq!(asked["interactive"]["type"], "button");
}

#[tokio::test]
async fn chats_are_answered_in_the_persons_language() {
    let db = fresh_db().await;
    let calls = FakeChats::start().await;
    let cl = calls.clients();
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
    sqlx::query("UPDATE users SET locale = 'de' WHERE id = $1")
        .bind(ada.user_id)
        .execute(db.system())
        .await
        .unwrap();

    // Not linked yet: the language the chat app gives.
    let mut hello = text(1, "777", "bonjour");
    hello.lang = Some("fr-FR".into());
    chat::handle(&db, &cl, Channel::TELEGRAM, hello).await.unwrap();
    let fr = bragnan_notify::text::texts("fr");
    assert_eq!(texts(&calls)[0], fr.chat.not_linked);

    // Linked: the language of the account, whatever the chat app says, with the commands to know first.
    let c = code(&db, ada, Channel::WHATSAPP).await;
    chat::handle(
        &db,
        &cl,
        Channel::WHATSAPP,
        text(2, "33612345678", &format!("link {c}")),
    )
    .await
    .unwrap();
    let de = bragnan_notify::text::texts("de");
    assert_eq!(
        texts(&calls)[1],
        bragnan_notify::text::fill(de.chat.linked, &[("stop", "/unlink"), ("help", "/help")])
    );
    chat::handle(&db, &cl, Channel::WHATSAPP, text(3, "33612345678", "/unlink"))
        .await
        .unwrap();
    assert_eq!(texts(&calls)[2], de.chat.unlinked);
}

#[tokio::test]
async fn without_buttons_a_question_is_numbered_and_answered_by_its_number() {
    let db = fresh_db().await;
    let calls = FakeChats::start().await;
    let cl = calls.clients();
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
    let bob = seed(&db, Uuid::now_v7(), "bob@example.test", false).await;
    for (scope, from, n) in [(ada, "9", 1), (bob, "10", 2)] {
        let c = code(&db, scope, Channel::ZULIP).await;
        chat::handle(&db, &cl, Channel::ZULIP, text(n, from, &format!("link {c}")))
            .await
            .unwrap();
    }
    let rent = task(&db, ada, "Pay the rent").await;
    let ask = format!(r#"Delete it [[tool:delete_task {{"id":"{rent}"}}]]"#);
    chat::handle(&db, &cl, Channel::ZULIP, text(3, "9", &ask))
        .await
        .unwrap();
    let run = chat_run(&db).await;
    run_once(&db, ada, run).await;
    assert_eq!(chat::relay(&db, &cl).await.unwrap(), 1);
    let asked = texts(&calls).pop().unwrap();
    assert!(asked.contains("Delete a task"), "{asked}");
    assert!(asked.contains("1. Allow\n2. Deny"), "{asked}");
    assert!(
        asked.ends_with("Reply with the number of your answer."),
        "{asked}"
    );
    // Sent as it is: the numbers are not Markdown marks.
    let sent_to = sent(&calls, "zulip:messages").pop().unwrap();
    assert_eq!(sent_to["to"], "[9]");

    // Bob's "1" answers nothing of Ada's: it goes to his own assistant.
    chat::handle(&db, &cl, Channel::ZULIP, text(4, "10", "1"))
        .await
        .unwrap();
    assert_eq!(status(&db, ada, run).await, "waiting_user");

    // Ada's "1" allows; the question is edited to say so, and the number is used up.
    let question: String = sqlx::query_scalar("SELECT message_ref FROM chat_choices")
        .fetch_one(db.system())
        .await
        .unwrap();
    chat::handle(&db, &cl, Channel::ZULIP, text(5, "9", "1"))
        .await
        .unwrap();
    assert_eq!(status(&db, ada, run).await, "queued");
    let edit = sent(&calls, &format!("zulip:{question}")).pop();
    assert!(
        edit.as_ref()
            .and_then(|e| e["content"].as_str())
            .is_some_and(|c| c.starts_with("✅ Allowed:")),
        "{edit:?}"
    );
    assert!(texts(&calls).iter().any(|t| t == "Allowed."));
    let left: i64 = sqlx::query_scalar("SELECT count(*) FROM chat_choices")
        .fetch_one(db.system())
        .await
        .unwrap();
    assert_eq!(left, 0);
    run_once(&db, ada, run).await;
    assert!(!exists(&db, rent).await);
}

#[tokio::test]
async fn an_encrypted_message_is_answered_with_what_to_do() {
    let db = fresh_db().await;
    let calls = FakeChats::start().await;
    let cl = calls.clients();
    let encrypted = Inbound {
        at: At::default(),
        update_id: "e1".into(),
        from: "9".into(),
        lang: Some("fr".into()),
        kind: Kind::Encrypted,
    };
    chat::handle(&db, &cl, Channel::ZULIP, encrypted).await.unwrap();
    let said = texts(&calls).pop().unwrap();
    assert!(said.contains("chiffr"), "{said}");
}

/// Sends one message, and gives what was said back.
async fn told(db: &Db, cl: &Clients, calls: &FakeChats, id: u32, words: &str) -> Vec<Value> {
    let before = sent(calls, "sendMessage").len();
    chat::handle(db, cl, Channel::TELEGRAM, text(id, "777", words))
        .await
        .unwrap();
    sent(calls, "sendMessage").split_off(before)
}

fn said(messages: &[Value]) -> String {
    let all: Vec<&str> = messages.iter().filter_map(|m| m["text"].as_str()).collect();
    all.join("\n")
}

/// The data of the buttons of the last message.
fn buttons(messages: &[Value]) -> Vec<String> {
    let rows = messages
        .last()
        .map(|m| m["reply_markup"]["inline_keyboard"].clone());
    rows.iter()
        .flat_map(|r| r.as_array().into_iter().flatten())
        .flat_map(|r| r.as_array().into_iter().flatten())
        .filter_map(|b| b["callback_data"].as_str().map(str::to_owned))
        .collect()
}

async fn linked(db: &Db, cl: &Clients, scope: Scope) {
    let c = code(db, scope, Channel::TELEGRAM).await;
    chat::handle(db, cl, Channel::TELEGRAM, text(1, "777", &format!("/start {c}")))
        .await
        .unwrap();
}

async fn runs_count(db: &Db) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM runs")
        .fetch_one(db.system())
        .await
        .unwrap()
}

#[tokio::test]
async fn commands_are_answered_without_a_model_and_only_with_what_is_the_persons() {
    let db = fresh_db().await;
    let calls = FakeChats::start().await;
    let cl = calls.clients();
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
    let bob = seed(&db, Uuid::now_v7(), "bob@example.test", false).await;

    // A chat that is not linked learns nothing from a command.
    let stranger = told(&db, &cl, &calls, 90, "/tasks").await;
    assert!(said(&stranger).contains("not linked"));
    linked(&db, &cl, ada).await;

    let help = said(&told(&db, &cl, &calls, 2, "/help").await);
    for c in bragnan_agent::chat_commands::ALL {
        // Connecting a group is only said in a group.
        assert_eq!(
            help.contains(&format!("{} /{} · ", c.emoji(), c.name())),
            c.name() != "here",
            "{help}"
        );
    }
    assert!(said(&told(&db, &cl, &calls, 3, "/dance").await).contains("/help"));

    // Every command says something, even with nothing to show.
    for (i, c) in [
        "status",
        "tasks",
        "agenda",
        "inbox",
        "model",
        "automations",
        "usage",
        "app",
        "retry",
        "stop",
    ]
    .iter()
    .enumerate()
    {
        let id = 10 + u32::try_from(i).unwrap();
        let out = told(&db, &cl, &calls, id, &format!("/{c}")).await;
        assert!(!said(&out).trim().is_empty(), "/{c}");
    }
    assert_eq!(runs_count(&db).await, 0);

    // The tasks of today, ticked from there; those of others are neither shown nor ticked.
    let rent = task(&db, ada, "Pay the *rent*").await;
    let secret = task(&db, bob, "A surprise for Ada").await;
    sqlx::query("UPDATE tasks SET due_at = now(), due_has_time = true")
        .execute(db.system())
        .await
        .unwrap();
    let list = told(&db, &cl, &calls, 30, "/tasks").await;
    assert!(said(&list).contains("Pay the *rent*"), "{list:?}");
    assert!(!said(&list).contains("surprise"));
    assert_eq!(buttons(&list), vec![format!("t:{}", rent.simple())]);
    for (id, which) in [(31, rent), (32, secret)] {
        let pressed = Inbound {
            at: At::default(),
            update_id: id.to_string(),
            from: "777".into(),
            lang: None,
            kind: Kind::Button {
                data: format!("t:{}", which.simple()),
                callback_id: Some(format!("cb-{id}")),
                message_ref: None,
            },
        };
        chat::handle(&db, &cl, Channel::TELEGRAM, pressed).await.unwrap();
    }
    let done: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM tasks WHERE status = 'done'")
        .fetch_all(db.system())
        .await
        .unwrap();
    assert_eq!(done, vec![rent]);
    assert!(
        texts(&calls)
            .iter()
            .any(|t| t.contains("Pay the *rent*") && t.contains('✅'))
    );
}

#[tokio::test]
async fn a_new_conversation_a_stop_and_a_second_try_from_a_chat() {
    let db = fresh_db().await;
    let calls = FakeChats::start().await;
    let cl = calls.clients();
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
    linked(&db, &cl, ada).await;

    let mut seen = Vec::new();
    for (id, words) in [
        (2, "Hello"),
        (3, "And then?"),
        (4, "/new Something else"),
        (5, "Go on"),
    ] {
        told(&db, &cl, &calls, id, words).await;
        let run = chat_run(&db).await;
        run_once(&db, ada, run).await;
        chat::relay(&db, &cl).await.unwrap();
        seen.push(conversation(&db, run).await);
    }
    assert_eq!(seen[0], seen[1]);
    assert_ne!(seen[1], seen[2]);
    assert_eq!(seen[2], seen[3]);

    // A second try of a request that was answered is another answer to the same message, in the chat too.
    let run = chat_run(&db).await;
    told(&db, &cl, &calls, 6, "/retry").await;
    let anew = chat_run(&db).await;
    assert_ne!(anew, run);
    assert!(said(&told(&db, &cl, &calls, 7, "/retry").await).contains("is still working"));
    run_once(&db, ada, anew).await;
    assert_eq!(chat::relay(&db, &cl).await.unwrap(), 1);
    assert_eq!(conversation(&db, anew).await, seen[3]);
    // One that failed or was stopped goes on: the same one.
    for (id, ended) in [(71, "failed"), (72, "cancelled")] {
        sqlx::query("UPDATE runs SET status = $2::run_status WHERE id = $1")
            .bind(anew)
            .bind(ended)
            .execute(db.system())
            .await
            .unwrap();
        told(&db, &cl, &calls, id, "/retry").await;
        assert_eq!(chat_run(&db).await, anew);
        run_once(&db, ada, anew).await;
        assert_eq!(status(&db, ada, anew).await, "succeeded");
        assert_eq!(chat::relay(&db, &cl).await.unwrap(), 1);
    }

    // Stopping keeps the link, and is said once by the relay.
    told(&db, &cl, &calls, 8, "Something long").await;
    let run = chat_run(&db).await;
    assert!(said(&told(&db, &cl, &calls, 9, "/status").await).contains("Something long"));
    assert!(told(&db, &cl, &calls, 10, "/stop").await.is_empty());
    assert_eq!(status(&db, ada, run).await, "cancelled");
    assert_eq!(chat::relay(&db, &cl).await.unwrap(), 1);
    assert!(
        links::find(&db, Channel::TELEGRAM, "777")
            .await
            .unwrap()
            .is_some()
    );
}

#[tokio::test]
async fn telegram_gets_the_menu_in_every_language() {
    let calls = FakeChats::start().await;
    let menus = bragnan_agent::chat_commands::menus("fr");
    for app in calls.clients().all() {
        app.set_menu(&menus).await.unwrap();
    }
    let given = sent(&calls, "setMyCommands");
    // In private chats, then in groups, where connecting the group is one more command.
    let each = menus.len() + 1;
    assert_eq!(given.len(), 2 * each);
    for (menu, scope, here) in [
        (&given[0], "all_private_chats", false),
        (&given[each], "all_group_chats", true),
    ] {
        assert!(menu.get("language_code").is_none());
        assert_eq!(menu["scope"]["type"], scope);
        let commands = menu["commands"].as_array().unwrap();
        assert_eq!(commands.iter().any(|c| c["command"] == "here"), here);
    }
    let first = &given[0]["commands"][0];
    assert_eq!(first["command"], "new");
    assert!(first["description"].as_str().unwrap().starts_with("✨ "));
    assert_eq!(sent(&calls, "setChatMenuButton").len(), 1);
}

const GROUP: &str = "-1001";

/// What somebody writes in the group, in a topic or outside of any.
fn in_group(id: u32, sender: &str, topic: Option<&str>, mentioned: bool, words: &str) -> Inbound {
    let mut message = text(id, GROUP, words);
    message.at = At {
        sender: Some(sender.into()),
        group: Some(Named {
            title: Some("Family".into()),
        }),
        mentioned,
        ..At::default()
    }
    .in_topic(topic.map(str::to_owned), None);
    message
}

#[tokio::test]
async fn a_group_answers_who_connected_it_and_each_topic_is_a_conversation() {
    let db = fresh_db().await;
    let calls = FakeChats::start().await;
    let cl = calls.clients();
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
    let bob = seed(&db, Uuid::now_v7(), "bob@example.test", false).await;
    linked(&db, &cl, ada).await;
    let c = code(&db, bob, Channel::TELEGRAM).await;
    chat::handle(
        &db,
        &cl,
        Channel::TELEGRAM,
        text(2, "888", &format!("/start {c}")),
    )
    .await
    .unwrap();
    // One message, and what was written because of it.
    let hears = async |message: Inbound| -> Vec<Value> {
        let before = sent(&calls, "sendMessage").len();
        chat::handle(&db, &cl, Channel::TELEGRAM, message).await.unwrap();
        sent(&calls, "sendMessage").split_off(before)
    };

    // Not connected: silence, unless a linked person calls the assistant, who is told how to connect it.
    assert!(hears(in_group(10, "999", None, true, "/here")).await.is_empty());
    assert!(hears(in_group(11, "777", None, false, "Lunch?")).await.is_empty());
    let how = hears(in_group(12, "777", None, true, "Hello")).await;
    assert!(said(&how).contains("/here"), "{how:?}");
    assert_eq!(how[0]["chat_id"], GROUP);

    // Alone with the assistant (the stand-in says two people), everything is for it.
    let connected = hears(in_group(13, "777", None, false, "/here")).await;
    assert!(said(&connected).contains("everything you write"), "{connected:?}");
    // Somebody else who has an account neither takes the group nor is answered in it.
    assert!(hears(in_group(14, "888", None, true, "/here")).await.is_empty());
    assert!(
        hears(in_group(15, "888", None, true, "What is due today?"))
            .await
            .is_empty()
    );
    assert_eq!(runs_count(&db).await, 0);

    // Each topic, the group outside of any and the private chat are conversations of their own.
    let mut seen = Vec::new();
    for (id, topic, words) in [
        (20, None, "Hello"),
        (21, Some("7"), "The trip"),
        (22, Some("9"), "The house"),
        (23, Some("7"), "And the hotel?"),
        (24, None, "Thanks"),
    ] {
        assert!(hears(in_group(id, "777", topic, false, words)).await.is_empty());
        let run = chat_run(&db).await;
        run_once(&db, ada, run).await;
        let before = sent(&calls, "sendMessage").len();
        assert_eq!(chat::relay(&db, &cl).await.unwrap(), 1);
        // The answer comes back where it was asked.
        let answer = sent(&calls, "sendMessage").split_off(before);
        assert_eq!(answer[0]["chat_id"], GROUP);
        let thread = answer[0]["message_thread_id"].as_i64().map(|t| t.to_string());
        assert_eq!(thread.as_deref(), topic);
        seen.push(conversation(&db, run).await);
    }
    told(&db, &cl, &calls, 25, "Just between us").await;
    let private = conversation(&db, chat_run(&db).await).await;
    assert_eq!((seen[0], seen[1]), (seen[4], seen[3]));
    let mut all = vec![seen[0], seen[1], seen[2], private];
    all.sort();
    all.dedup();
    assert_eq!(all.len(), 4);

    // A new conversation in a topic leaves the others where they were.
    for (id, topic, words) in [(30, "7", "/new Another trip"), (31, "9", "And the garden?")] {
        hears(in_group(id, "777", Some(topic), false, words)).await;
        seen.push(conversation(&db, chat_run(&db).await).await);
    }
    assert_ne!(seen[5], seen[1]);
    assert_eq!(seen[6], seen[2]);

    // Only when mentioned, or with a command.
    let less = hears(in_group(40, "777", None, false, "/here mention")).await;
    assert!(said(&less).contains("mention me"), "{less:?}");
    let before = runs_count(&db).await;
    assert!(
        hears(in_group(41, "777", None, false, "Not for you"))
            .await
            .is_empty()
    );
    assert_eq!(runs_count(&db).await, before);
    hears(in_group(42, "777", None, true, "For you")).await;
    assert_eq!(runs_count(&db).await, before + 1);

    // Only Ada sees her group. It is disconnected from itself, and her own chat stays linked.
    let mut tx = db.scoped(bob).await.unwrap();
    assert!(places::groups(&mut tx).await.unwrap().is_empty());
    drop(tx);
    let mut tx = db.scoped(ada).await.unwrap();
    let mine = places::groups(&mut tx).await.unwrap();
    assert_eq!((mine.len(), mine[0].title.as_str()), (1, "Family"));
    let names: Vec<String> = places::places(&mut tx)
        .await
        .unwrap()
        .into_iter()
        .map(|p| p.title)
        .collect();
    assert!(names.contains(&"The trip".to_owned()), "{names:?}");
    drop(tx);
    let off = hears(in_group(50, "777", None, false, "/unlink")).await;
    assert!(said(&off).contains("no longer connected"), "{off:?}");
    let before = runs_count(&db).await;
    assert!(
        hears(in_group(51, "777", None, false, "Anybody?"))
            .await
            .is_empty()
    );
    assert_eq!(runs_count(&db).await, before);
    let link = links::find(&db, Channel::TELEGRAM, "777").await.unwrap();
    assert!(link.is_some());
}

async fn conversation(db: &Db, run: Uuid) -> Uuid {
    sqlx::query_scalar("SELECT conversation_id FROM runs WHERE id = $1")
        .bind(run)
        .fetch_one(db.system())
        .await
        .unwrap()
}

#[tokio::test]
async fn a_message_from_a_chat_starts_with_what_its_person_usually_gives() {
    let db = fresh_db().await;
    let calls = FakeChats::start().await;
    let cl = calls.clients();
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
    linked(&db, &cl, ada).await;
    sqlx::query(
        "UPDATE users SET preferences = preferences || jsonb_build_object(
             'usual_thinking', 'deep', 'usual_check', true, 'usual_minutes', 30)",
    )
    .execute(db.system())
    .await
    .unwrap();
    told(&db, &cl, &calls, 2, "Compare these two phones").await;
    let run: (Option<String>, bool, Option<i32>, Option<i64>) =
        sqlx::query_as("SELECT thinking, self_check, time_limit_min, budget_micros FROM runs")
            .fetch_one(db.system())
            .await
            .unwrap();
    assert_eq!(run, (Some("deep".into()), true, Some(30), None));
}
