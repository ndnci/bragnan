#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! What a connected service holds, copied once into a table (ADR-0243): page after page, from where it was after any error,
//! and never without an end.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use axum::{Json, Router};
use bragnan_agent::copying::{self, Copy, run, run::Copier};
use bragnan_agent::runs::{self, StartRun};
use bragnan_agent::tools::{Registry, ToolCtx, ToolError};
use bragnan_apis::store::{self, New};
use bragnan_apis::{Auth, Custom, Kind, Setup};
use bragnan_db::{Db, Scope, sqlx, testing::fresh_db};
use bragnan_tables::{Actor, FieldRequest, TableRequest, query, value};
use bragnan_vault::store::{NewSecret, SecretKind};
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;
use zeroize::Zeroizing;

mod common;
use common::{env, seed};

const KEY: &str = "nk-1234567890abcdef";
/// Pages of the service have this many things.
const PAGE: usize = 3;

/// What the service does instead of answering, for the calls that contain the words.
#[derive(Clone, Default)]
struct Mood {
    refuses: Option<(&'static str, u16, usize)>,
    retry_after: Option<u64>,
    calls: Vec<String>,
}

type Shared = Arc<Mutex<Mood>>;

/// A service shaped as Notion is: a cursor, properties by name, and the text of a page apart.
async fn service(
    State(mood): State<Shared>,
    uri: Uri,
    headers: HeaderMap,
    Query(asked): Query<HashMap<String, String>>,
) -> Response {
    let cursor = asked.get("cursor").map(String::as_str);
    let call = format!("{} {}", uri.path(), cursor.unwrap_or("-"));
    {
        let mut m = mood.lock().unwrap();
        m.calls.push(call.clone());
        let after = m.retry_after;
        if let Some((words, status, times)) = &mut m.refuses
            && *times > 0
            && call.contains(*words)
        {
            *times -= 1;
            let status = StatusCode::from_u16(*status).unwrap();
            let said = Json(json!({ "message": "Not now." }));
            return match after {
                Some(s) => (status, [("retry-after", s.to_string())], said).into_response(),
                None => (status, said).into_response(),
            };
        }
    }
    if headers.get("authorization").and_then(|v| v.to_str().ok()) != Some(&format!("Bearer {KEY}")) {
        return (StatusCode::UNAUTHORIZED, Json(json!({ "message": "Wrong key." }))).into_response();
    }
    if let Some(id) = uri.path().strip_prefix("/v1/pages/") {
        let id = id.trim_end_matches("/text");
        return Json(json!({ "parts": [{ "text": [{ "plain": format!("Text of {id}") }] }, { "text": [] }, { "code": "x = 1" }] }))
            .into_response();
    }
    let from: usize = cursor.and_then(|c| c.parse().ok()).unwrap_or(0);
    let all: Vec<Value> = (0..8)
        .map(|n| {
            json!({ "id": format!("t{n}"), "properties": {
                "Name": { "title": [{ "plain": "Thing " }, { "plain": n.to_string() }] },
                "Price": { "number": f64::from(n) + 0.5 },
                "Due": { "date": { "start": "2026-12-31" } },
                "Tags": { "many": [{ "name": "red" }, { "name": format!("n{}", n % 2) }] },
                "Done": { "checkbox": n % 2 == 0 },
                "Mail": { "email": if n == 5 { "not an address" } else { "ada@example.org" } },
            } })
        })
        .collect();
    let to = (from + PAGE).min(all.len());
    Json(json!({ "results": all[from..to], "count": all.len(),
        "next_cursor": (to < all.len()).then(|| to.to_string()) }))
    .into_response()
}

struct World {
    db: Db,
    me: Scope,
    mood: Shared,
    copier: Copier,
    hand: Registry,
    run: Uuid,
    table: Uuid,
}

async fn world() -> World {
    let db = fresh_db().await;
    let me = seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
    let mood = Shared::default();
    let app = Router::new().fallback(service).with_state(mood.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

    let workspace: Uuid = sqlx::query_scalar("SELECT id FROM workspaces WHERE created_by = $1")
        .bind(me.user_id)
        .fetch_one(db.system())
        .await
        .unwrap();
    let mut tx = db.scoped(me).await.unwrap();
    let key = NewSecret {
        workspace_id: workspace,
        kind: SecretKind::ApiKey,
        name: "Key".into(),
        metadata: json!({}),
        tags: vec![],
        fields: Zeroizing::new(json!({ "key": KEY }).to_string()),
        expires_at: None,
        rotate_after: None,
    };
    let key = bragnan_vault::store::create(&mut tx, &env(), me, key)
        .await
        .unwrap();
    let setup = Setup::Custom(Custom {
        kind: Kind::Rest,
        base_url: format!("{origin}/v1"),
        auth: Auth::Bearer,
        headers: Default::default(),
        secret_headers: Default::default(),
        openapi_url: None,
        docs_url: None,
        test_path: None,
    });
    store::create(
        &mut tx,
        me,
        New {
            name: "My notes",
            setup: &setup,
            secret_id: Some(key.id),
            allow_changes: false,
        },
    )
    .await
    .unwrap();
    let field = |name: &str, kind| FieldRequest {
        name: Some(name.into()),
        kind: Some(kind),
        ..FieldRequest::default()
    };
    let made = bragnan_tables::create(
        &mut tx,
        Actor::user(me.user_id),
        TableRequest {
            name: Some("Things".into()),
            fields: vec![
                field("Name", value::Kind::Text),
                field("Price", value::Kind::Number),
                field("Due", value::Kind::Date),
                field("Tags", value::Kind::Tags),
                field("Done", value::Kind::Checkbox),
                field("Mail", value::Kind::Email),
                field("Content", value::Kind::LongText),
            ],
            ..TableRequest::default()
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let start = StartRun {
        text: "x".into(),
        ..Default::default()
    };
    let (run, _) = runs::start(&db, me, start).await.unwrap();
    let private: Arc<Vec<String>> = vec![origin].into();
    World {
        copier: Copier {
            envelope: env(),
            private: private.clone(),
            tunnels: None,
        },
        hand: Registry::builtin().with_apis(private),
        run: run.id,
        table: made.table.id,
        db,
        me,
        mood,
    }
}

fn recipe() -> Value {
    let from = |into: &str, from: &str| json!({ "into": into, "from": from });
    json!({
        "api": "mynotes", "table": "Things",
        "call": { "method": "GET", "path": "/things", "query": { "size": 3 } },
        "items": "/results", "id": "/id", "total": "/count",
        "next": { "from": "/next_cursor", "into": "/query/cursor" },
        "columns": [
            { "into": "name", "from": "/properties/Name/title/*/plain", "join": "" },
            from("price", "/properties/Price/number"),
            from("due", "/properties/Due/date/start"),
            from("tags", "/properties/Tags/many/*/name"),
            from("done", "/properties/Done/checkbox"),
            from("mail", "/properties/Mail/email"),
        ],
    })
}

impl World {
    async fn call(&self, tool: &str, args: Value) -> Result<String, ToolError> {
        let ctx = ToolCtx {
            db: self.db.clone(),
            scope: self.me,
            run_id: self.run,
            step_id: Uuid::now_v7(),
            idempotency_key: "k".into(),
            cancel: CancellationToken::new(),
            embedder: None,
            envelope: env(),
            outside: false,
            plain: Default::default(),
        };
        let done = self.hand.get(tool).unwrap().call(ctx, args).await?;
        Ok(done.content)
    }

    async fn start(&self, recipe: Value) -> Uuid {
        self.call("copy_data", recipe).await.unwrap();
        self.copies(self.me).await[0].id
    }

    async fn copies(&self, who: Scope) -> Vec<Copy> {
        let mut tx = self.db.scoped(who).await.unwrap();
        copying::list(&mut tx).await.unwrap()
    }

    async fn copy(&self) -> Copy {
        self.copies(self.me).await.remove(0)
    }

    /// Does the job that waits, as the worker would, whatever the time it waits for.
    async fn works(&self, id: Uuid) -> Copy {
        let turn: i32 = sqlx::query_scalar("SELECT turn FROM data_copies WHERE id = $1")
            .bind(id)
            .fetch_one(self.db.system())
            .await
            .unwrap();
        run::go_on(&self.copier, &self.db, id, turn).await.unwrap();
        self.copy().await
    }

    async fn rows(&self) -> Vec<Value> {
        let mut tx = self.db.scoped(self.me).await.unwrap();
        let page = query::find_rows(&mut tx, self.table, &query::Query::default())
            .await
            .unwrap();
        page.rows.into_iter().map(|r| r.cells).collect()
    }

    fn mood(&self, words: &'static str, status: u16, times: usize) {
        self.mood.lock().unwrap().refuses = Some((words, status, times));
    }

    async fn waiting_jobs(&self) -> i64 {
        sqlx::query_scalar("SELECT count(*) FROM jobs WHERE kind = 'data.copy' AND status = 'queued'")
            .fetch_one(self.db.system())
            .await
            .unwrap()
    }
}

#[tokio::test]
async fn a_list_is_tried_then_copied_to_its_end_with_the_text_of_each() {
    let w = world().await;
    let mut asks = recipe();
    asks["inside"] = json!({ "path": "/pages/{id}/text", "items": "/parts",
        "from": ["/text/*/plain", "/code"], "into": "content" });
    asks["try"] = json!(true);
    let tried = w.call("copy_data", asks.clone()).await.unwrap();
    assert!(
        tried.contains("3 things of 8") && tried.contains("Thing 0") && tried.contains("Nothing is written"),
        "{tried}"
    );
    assert!(!tried.contains(KEY) && w.rows().await.is_empty() && w.copies(w.me).await.is_empty());

    asks.as_object_mut().unwrap().remove("try");
    let id = w.start(asks.clone()).await;
    assert!(
        w.call("copy_data", asks).await.is_err(),
        "one at a time in a table"
    );
    let done = w.works(id).await;
    assert_eq!(
        (
            done.status.as_str(),
            done.copied,
            done.total,
            done.pages,
            done.emptied
        ),
        ("done", 8, Some(8), 3, 1)
    );
    let rows = w.rows().await;
    assert_eq!(rows.len(), 8);
    let first = rows.iter().find(|r| r["name"] == "Thing 0").unwrap();
    assert_eq!(
        (&first["price"], &first["due"], &first["done"], &first["content"]),
        (
            &json!(0.5),
            &json!("2026-12-31"),
            &json!(true),
            &json!("Text of t0\nx = 1")
        )
    );
    assert_eq!(first["tags"].as_array().unwrap().len(), 2);
    assert_eq!(done.notes[0]["value"], "not an address");
    let told = w.call("list_data_copies", json!({})).await.unwrap();
    assert!(told.contains("done, 8 of 8 rows copied"), "{told}");

    // It is theirs alone.
    let bob = seed(&w.db, Uuid::now_v7(), "bob@example.test", false).await;
    assert!(w.copies(bob).await.is_empty());
    assert!(copying::go_on(&w.db, bob, id).await.is_err());
}

#[tokio::test]
async fn an_error_starts_nothing_again() {
    let w = world().await;
    let id = w.start(recipe()).await;
    // Asked to slow down for a moment: waited for on the spot.
    w.mood.lock().unwrap().retry_after = Some(1);
    w.mood("/things 3", 429, 1);
    let part = w.works(id).await;
    assert_eq!((part.status.as_str(), part.copied), ("done", 8));

    let mut again = recipe();
    again["table"] = json!(w.table);
    let id = w.start(again).await;
    w.mood.lock().unwrap().retry_after = None;
    w.mood("/things 6", 500, 1);
    let part = w.works(id).await;
    assert_eq!(
        (part.status.as_str(), part.copied, part.error_code.as_deref()),
        ("running", 6, Some("unreachable"))
    );
    assert!(part.resume_at.is_some() && part.error_said.as_deref() == Some("Not now."));
    w.mood.lock().unwrap().calls.clear();
    let done = w.works(id).await;
    assert_eq!(
        (done.status.as_str(), done.copied, done.error_code),
        ("done", 8, None)
    );
    // The pages before were not even asked for.
    assert_eq!(w.mood.lock().unwrap().calls, ["/v1/things 6"]);
    assert_eq!(w.rows().await.len(), 16);

    // A long wait is respected, and can be cut short by hand.
    let id = w.start(recipe()).await;
    w.mood.lock().unwrap().retry_after = Some(3600);
    w.mood("/things 3", 429, 1);
    let waits = w.works(id).await;
    let minutes = (waits.resume_at.unwrap() - time::OffsetDateTime::now_utc()).whole_minutes();
    assert!((55..=60).contains(&minutes), "{minutes}");
    assert_eq!(waits.error_code.as_deref(), Some("rate_limited"));
    assert!(copying::go_on(&w.db, w.me, id).await.unwrap().resume_at.is_none());
    assert_eq!(w.works(id).await.copied, 8);
}

#[tokio::test]
async fn a_service_that_always_fails_ends_it_and_the_person_is_told_once() {
    let w = world().await;
    let id = w.start(recipe()).await;
    w.mood("/things 3", 500, usize::MAX);
    let mut tries = 0;
    let end = loop {
        let now = w.works(id).await;
        tries += 1;
        assert!(tries < 20, "there is an end");
        if now.status != "running" {
            break now;
        }
    };
    assert_eq!(
        (end.status.as_str(), end.copied, end.error_code.as_deref(), tries),
        ("stuck", 3, Some("unreachable"), 7)
    );
    let told: i64 = sqlx::query_scalar("SELECT count(*) FROM notifications WHERE kind = 'import.copy'")
        .fetch_one(w.db.system())
        .await
        .unwrap();
    assert_eq!(told, 1);
    // Nothing goes on by itself any more.
    let before = w.mood.lock().unwrap().calls.len();
    w.works(id).await;
    assert_eq!(w.mood.lock().unwrap().calls.len(), before);

    // Somebody lets it go on: from the last row.
    w.mood.lock().unwrap().refuses = None;
    copying::go_on(&w.db, w.me, id).await.unwrap();
    assert!(w.waiting_jobs().await > 0);
    let done = w.works(id).await;
    assert_eq!((done.status.as_str(), done.copied), ("done", 8));
    assert_eq!(w.rows().await.len(), 8);
}

#[tokio::test]
async fn a_cursor_that_is_not_known_any_more_reads_again_and_writes_nothing_twice() {
    let w = world().await;
    let id = w.start(recipe()).await;
    w.mood("/things 6", 400, 1);
    let again = w.works(id).await;
    assert_eq!(
        (again.status.as_str(), again.copied, again.pages),
        ("running", 6, 0)
    );
    let done = w.works(id).await;
    assert_eq!((done.status.as_str(), done.copied), ("done", 8));
    assert_eq!(w.rows().await.len(), 8);

    // One that refuses the same page each time is stuck after a few.
    let id = w.start(recipe()).await;
    w.mood("/things 6", 400, usize::MAX);
    let mut tries = 0;
    while w.works(id).await.status == "running" {
        tries += 1;
        assert!(tries < 10, "there is an end");
    }
    let stuck = w.copy().await;
    assert_eq!(
        (stuck.status.as_str(), stuck.error_code.as_deref()),
        ("stuck", Some("refused"))
    );

    // The assistant corrects it, and what is here is not copied again.
    w.mood.lock().unwrap().refuses = None;
    let mut mended = recipe();
    mended["copy"] = json!(id);
    w.call("copy_data", mended).await.unwrap();
    assert_eq!(w.works(id).await.copied, 8);
    assert_eq!(w.rows().await.len(), 16);
}

#[tokio::test]
async fn it_stops_when_asked_and_says_what_a_person_has_to_do() {
    let w = world().await;
    let id = w.start(recipe()).await;
    let mut tx = w.db.scoped(w.me).await.unwrap();
    assert_eq!(copying::stop(&mut tx, id).await.unwrap().status, "stopped");
    tx.commit().await.unwrap();
    assert_eq!(w.works(id).await.copied, 0);

    copying::go_on(&w.db, w.me, id).await.unwrap();
    w.mood("/things", 401, 1);
    let refused = w.works(id).await;
    assert_eq!(
        (refused.status.as_str(), refused.error_code.as_deref()),
        ("stuck", Some("key_refused"))
    );

    // A recipe that does not fit is refused before anything starts.
    let mut wrong = recipe();
    wrong["items"] = json!("/things");
    let why = w.call("copy_data", wrong).await.unwrap_err().told();
    assert!(why.contains("No list at") && why.contains("results"), "{why}");
    let mut wrong = recipe();
    wrong["columns"][0]["into"] = json!("nothing");
    assert!(w.call("copy_data", wrong).await.is_err());
    let mut writes = recipe();
    writes["call"]["method"] = json!("POST");
    assert!(
        w.call("copy_data", writes).await.is_err(),
        "a copy never does more than read"
    );
}
