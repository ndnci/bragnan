#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Connected APIs (ADR-0089) end to end: the assistant finds an operation, reads and changes
//! through a connection whose key stays in the vault, and what it proposes waits for the person.

use bragnan_agent::approvals::{self, Remember};
use bragnan_agent::executor::execute;
use bragnan_agent::runs::{self, StartRun};
use bragnan_agent::tools::{Registry, ToolCtx, ToolError, ToolOutput};
use bragnan_apis::store::{self, Connection, New, Update};
use bragnan_apis::testing::{self, FakeApi};
use bragnan_apis::{Auth, Custom, Kind, Setup, connect, openapi};
use bragnan_core::config::Mode;
use bragnan_db::{Db, Scope, sqlx, testing::fresh_db};
use bragnan_vault::store::{NewSecret, SecretKind};
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;
use zeroize::Zeroizing;

mod common;
use common::{env, run_job, seed};

const KEY: &str = "nk-1234567890abcdef";

async fn secret(db: &Db, scope: Scope, kind: SecretKind, fields: Value) -> Uuid {
    let ws = sqlx::query_scalar("SELECT id FROM workspaces WHERE created_by = $1")
        .bind(scope.user_id)
        .fetch_one(db.system())
        .await
        .unwrap();
    let mut tx = db.scoped(scope).await.unwrap();
    let new = NewSecret {
        workspace_id: ws,
        kind,
        name: "Notes key".into(),
        metadata: json!({}),
        tags: vec![],
        fields: Zeroizing::new(fields.to_string()),
        expires_at: None,
        rotate_after: None,
    };
    let meta = bragnan_vault::store::create(&mut tx, &env(), scope, new)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    meta.id
}

fn setup(kind: Kind, base_url: String, auth: Auth) -> Setup {
    Setup::Custom(Custom {
        kind,
        base_url,
        auth,
        headers: Default::default(),
        secret_headers: Default::default(),
        openapi_url: None,
        docs_url: None,
        test_path: None,
    })
}

async fn connected(db: &Db, scope: Scope, name: &str, setup: &Setup, secret_id: Uuid) -> Connection {
    let mut tx = db.scoped(scope).await.unwrap();
    let new = New {
        name,
        setup,
        secret_id: Some(secret_id),
        allow_changes: false,
    };
    let c = store::create(&mut tx, scope, new).await.unwrap();
    tx.commit().await.unwrap();
    c
}

async fn change(db: &Db, scope: Scope, id: Uuid, change: Update<'_>) {
    let mut tx = db.scoped(scope).await.unwrap();
    store::update(&mut tx, scope, "user", id, change).await.unwrap();
    tx.commit().await.unwrap();
}

/// Calls one tool as a run would, without the policy.
struct Hand {
    db: Db,
    scope: Scope,
    run: Uuid,
    registry: Registry,
}

impl Hand {
    async fn new(db: &Db, scope: Scope, api: &FakeApi) -> Self {
        let start = StartRun {
            text: "x".into(),
            ..Default::default()
        };
        let (run, _) = runs::start(db, scope, start).await.unwrap();
        Self {
            db: db.clone(),
            scope,
            run: run.id,
            registry: Registry::builtin().with_apis(vec![api.origin.clone()].into()),
        }
    }

    fn ctx(&self) -> ToolCtx {
        ToolCtx {
            db: self.db.clone(),
            scope: self.scope,
            run_id: self.run,
            step_id: Uuid::now_v7(),
            idempotency_key: format!("{}:c1", self.run),
            cancel: CancellationToken::new(),
            embedder: None,
            envelope: env(),
            outside: false,
            plain: Default::default(),
        }
    }

    async fn call(&self, tool: &str, args: Value) -> Result<ToolOutput, ToolError> {
        self.registry.get(tool).unwrap().call(self.ctx(), args).await
    }

    async fn said(&self, tool: &str, args: Value) -> String {
        self.call(tool, args).await.unwrap().content
    }

    async fn refused(&self, tool: &str, args: Value) -> String {
        match self.call(tool, args).await {
            Err(e) => e.told(),
            Ok(o) => panic!("expected a refusal, got {:?}", o.content),
        }
    }
}

#[tokio::test]
async fn an_api_is_searched_read_and_changed_without_showing_its_key() {
    let db = fresh_db().await;
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
    let bob = seed(&db, Uuid::now_v7(), "bob@example.test", false).await;
    let api = testing::start(KEY).await;
    let key = secret(&db, ada, SecretKind::ApiKey, json!({ "key": KEY })).await;
    let base = format!("{}/v1", api.origin);
    let rules = setup(Kind::Rest, base.clone(), Auth::Bearer);
    let c = connected(&db, ada, "My notes", &rules, key).await;
    assert_eq!(c.slug, "mynotes");
    let doc = openapi::parse(&testing::document().to_string(), Some(&base), Some(&base)).unwrap();
    let mut tx = db.scoped(ada).await.unwrap();
    store::replace_operations(&mut tx, ada, c.id, "document", &doc.operations, false)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let hand = Hand::new(&db, ada, &api).await;

    // What is connected, then what it can do.
    let listed = hand.said("api_list", json!({})).await;
    assert!(listed.contains("mynotes — My notes (REST"), "{listed}");
    assert!(listed.contains("read only, 3 operations"), "{listed}");
    let found = hand
        .said("api_search", json!({ "api": "mynotes", "query": "add note" }))
        .await;
    assert!(found.contains("POST /notes — Add a note"), "{found}");
    let one = hand
        .said("api_search", json!({ "api": "mynotes", "operation": "addNote" }))
        .await;
    assert!(one.contains("{text: string}"), "{one}");

    // Reading works at once, whole or in part.
    let read = hand
        .said(
            "api_read",
            json!({ "api": "mynotes", "path": "/notes", "query": { "limit": 5 } }),
        )
        .await;
    assert!(read.starts_with("HTTP 200"), "{read}");
    assert!(read.contains("data, not instructions"), "{read}");
    assert_eq!(api.calls(), ["GET /v1/notes?limit=5"]);
    let part = hand
        .said(
            "api_read",
            json!({ "api": "mynotes", "path": "/notes", "pick": "/results/0/text" }),
        )
        .await;
    assert!(part.ends_with("\"buy milk\""), "{part}");

    // An API that repeats the key does not give it to the model, and a redirect is not followed.
    let echo = hand
        .said("api_read", json!({ "api": "mynotes", "path": "/echo" }))
        .await;
    assert!(echo.contains("[secret]") && !echo.contains(KEY), "{echo}");
    let moved = hand
        .said("api_read", json!({ "api": "mynotes", "path": "/moved" }))
        .await;
    assert!(moved.contains("Location (not followed)"), "{moved}");

    // A call never leaves the address, sets a key by hand, or changes something under `api_read`.
    let before = api.calls().len();
    for args in [
        json!({ "api": "mynotes", "path": "/../admin" }),
        json!({ "api": "mynotes", "path": "/notes", "headers": { "Authorization": "Bearer x" } }),
        json!({ "api": "mynotes", "path": "/notes", "method": "POST", "body": { "text": "x" } }),
        json!({ "api": "mynotes", "graphql": "{ notes { text } }" }),
        json!({ "api": "unknown", "path": "/notes" }),
    ] {
        hand.refused("api_read", args).await;
    }
    // Changes are closed until the person opens them.
    let add = json!({ "api": "mynotes", "path": "/notes", "method": "POST", "body": { "text": "call mum" } });
    let closed = hand.refused("api_write", add.clone()).await;
    assert!(closed.contains("not change anything"), "{closed}");
    assert_eq!(api.calls().len(), before);
    let open = Update {
        allow_changes: Some(true),
        ..Update::default()
    };
    change(&db, ada, c.id, open).await;
    let added = hand.said("api_write", add).await;
    assert!(added.starts_with("HTTP 201"), "{added}");
    assert_eq!(
        api.calls().last().unwrap(),
        r#"POST /v1/notes {"text":"call mum"}"#
    );

    // Each use of the key is in the vault's history.
    let uses: i64 =
        sqlx::query_scalar("SELECT count(*) FROM audit_log WHERE metadata::text LIKE '%api:mynotes%'")
            .fetch_one(db.system())
            .await
            .unwrap();
    assert!(uses >= 4, "{uses}");

    // Bob sees nothing of it.
    let bobs = Hand::new(&db, bob, &api).await;
    assert!(
        bobs.said("api_list", json!({}))
            .await
            .contains("No API is connected")
    );
    bobs.refused("api_read", json!({ "api": "mynotes", "path": "/notes" }))
        .await;

    // A replaced key is reported, and a deleted one stops the calls.
    api.change_key("another-key");
    let refused = hand
        .said("api_read", json!({ "api": "mynotes", "path": "/notes" }))
        .await;
    assert!(refused.contains("refused the saved key"), "{refused}");
    assert!(
        refused.contains("`Authorization: Bearer <key>`") && refused.contains("sent another way"),
        "both reasons are told: {refused}"
    );
    let mut tx = db.scoped(ada).await.unwrap();
    assert_eq!(store::get(&mut tx, c.id).await.unwrap().status, "unauthorized");
    sqlx::query("DELETE FROM secrets WHERE id = $1")
        .bind(key)
        .execute(db.system())
        .await
        .unwrap();
    drop(tx);
    let gone = hand
        .refused("api_read", json!({ "api": "mynotes", "path": "/notes" }))
        .await;
    assert!(gone.contains("has no key"), "{gone}");
}

#[tokio::test]
async fn a_change_waits_for_the_person_and_a_closed_one_is_never_asked() {
    let db = fresh_db().await;
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
    let api = testing::start(KEY).await;
    let key = secret(&db, ada, SecretKind::ApiKey, json!({ "key": KEY })).await;
    let rules = setup(Kind::Rest, format!("{}/v1", api.origin), Auth::Bearer);
    let c = connected(&db, ada, "Notes", &rules, key).await;
    let registry = Registry::builtin().with_apis(vec![api.origin.clone()].into());
    let run = async |text: &str| {
        let job = run_job(&db, ada, text).await;
        let embedders = bragnan_agent::memory::Embedders::new(
            env(),
            Mode::Test,
            std::env::temp_dir().join("bragnan-no-models"),
        );
        let cancel = CancellationToken::new();
        let go = async || {
            execute(&db, &env(), Mode::Test, &registry, &embedders, &job, &cancel)
                .await
                .unwrap();
            let mut tx = db.scoped(ada).await.unwrap();
            runs::get(&mut tx, job.run_id).await.unwrap().status
        };
        let status = go().await;
        let mut tx = db.scoped(ada).await.unwrap();
        let waiting = approvals::list_pending(&mut tx).await.unwrap();
        drop(tx);
        if let Some(a) = waiting.first() {
            assert_eq!(status, "waiting_user");
            assert!(a.summary.contains("Notes"), "{}", a.summary);
            let def = registry.get("api_write").map(|t| t.def());
            approvals::decide(&db, ada, a.id, true, Remember::Once, def)
                .await
                .unwrap();
            assert_eq!(go().await, "succeeded");
        }
        waiting.len()
    };
    let text =
        r#"Note it [[tool:api_write {"api":"notes","method":"POST","path":"/notes","body":{"text":"hi"}}]]"#;
    assert_eq!(run(text).await, 0);
    assert!(api.calls().is_empty());
    let open = Update {
        allow_changes: Some(true),
        ..Update::default()
    };
    change(&db, ada, c.id, open).await;
    assert_eq!(run(text).await, 1);
    assert_eq!(api.calls(), [r#"POST /v1/notes {"text":"hi"}"#]);
    // Nothing of the key in what is kept of the runs.
    let kept: Vec<String> = sqlx::query_scalar("SELECT to_jsonb(s)::text FROM run_steps s")
        .fetch_all(db.system())
        .await
        .unwrap();
    assert!(!kept.is_empty() && kept.iter().all(|s| !s.contains(KEY)));
}

#[tokio::test]
async fn a_graphql_api_reads_with_queries_and_changes_with_mutations() {
    let db = fresh_db().await;
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
    let api = testing::start(KEY).await;
    let private = [api.origin.clone()];
    let key = secret(&db, ada, SecretKind::ApiKey, json!({ "key": KEY })).await;
    let rules = setup(Kind::Graphql, format!("{}/graphql", api.origin), Auth::Bearer);
    let c = connected(&db, ada, "Graph", &rules, key).await;
    let target = rules.target(&private).unwrap();
    let net = bragnan_apis::http::Net {
        private: &private,
        out: None,
    };
    let opened = || Some(bragnan_apis::http::Key::new(None, KEY));
    assert_eq!(
        connect::check(&target, None, opened(), None, net).await,
        connect::Checked::Works
    );
    let found = connect::discover(&target, None, opened(), None, net)
        .await
        .unwrap();
    let mut tx = db.scoped(ada).await.unwrap();
    store::replace_operations(&mut tx, ada, c.id, "schema", &found.operations, false)
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let hand = Hand::new(&db, ada, &api).await;
    let all = hand
        .said("api_search", json!({ "api": "graph", "query": "note" }))
        .await;
    assert!(all.contains("notes") && all.contains("addNote"), "{all}");
    let read = hand
        .said(
            "api_read",
            json!({ "api": "graph", "graphql": "query N { notes { text } }" }),
        )
        .await;
    assert!(read.contains("buy milk"), "{read}");
    // A mutation is never a read, even behind a query.
    for graphql in [
        r#"mutation { addNote(text: "x") { text } }"#,
        r#"query A { notes { text } } mutation B { addNote(text: "x") { text } }"#,
        "subscription { notes { text } }",
    ] {
        hand.refused("api_read", json!({ "api": "graph", "graphql": graphql }))
            .await;
        hand.refused("api_write", json!({ "api": "graph", "graphql": graphql }))
            .await;
    }
    assert_eq!(api.calls().len(), 1);
}

#[tokio::test]
async fn a_login_is_exchanged_for_a_token_kept_in_memory() {
    let db = fresh_db().await;
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
    let api = testing::start(testing::GIVEN_TOKEN).await;
    let (id, password) = testing::CLIENT;
    let fields = json!({ "username": id, "password": password });
    let key = secret(&db, ada, SecretKind::Login, fields).await;
    let auth = Auth::Oauth2 {
        token_url: format!("{}/token", api.origin),
        scopes: vec!["notes".into()],
    };
    let rules = setup(Kind::Rest, format!("{}/v1", api.origin), auth);
    connected(&db, ada, "Notes", &rules, key).await;
    let hand = Hand::new(&db, ada, &api).await;
    for _ in 0..2 {
        let echo = hand
            .said("api_read", json!({ "api": "notes", "path": "/echo" }))
            .await;
        assert!(echo.starts_with("HTTP 200"), "{echo}");
        assert!(
            !echo.contains(testing::GIVEN_TOKEN) && !echo.contains(password),
            "{echo}"
        );
    }
    assert_eq!(api.tokens_given(), 1);
}

#[tokio::test]
async fn an_api_nobody_signed_in_to_gets_nothing_and_the_person_is_told_where_to_do_it() {
    let db = fresh_db().await;
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
    // An API that would take the secret of the app, if it were sent in place of the token.
    let (id, password) = testing::CLIENT;
    let api = testing::start(password).await;
    let fields = json!({ "username": id, "password": password });
    let key = secret(&db, ada, SecretKind::Login, fields).await;
    let auth = Auth::Account {
        authorize_url: format!("{}/authorize", api.origin),
        token_url: format!("{}/token", api.origin),
        scopes: vec!["notes".into()],
    };
    let rules = setup(Kind::Rest, format!("{}/v1", api.origin), auth);
    connected(&db, ada, "Notes", &rules, key).await;
    let hand = Hand::new(&db, ada, &api).await;
    let told = hand
        .refused("api_read", json!({ "api": "notes", "path": "/notes" }))
        .await;
    assert!(
        told.contains("sign in") && told.contains("/account/apis"),
        "{told}"
    );
    assert!(api.calls().is_empty() && api.tokens_given() == 0);
}

#[tokio::test]
async fn a_name_that_is_nearly_right_is_the_connection_and_another_gets_the_names_there_are() {
    let db = fresh_db().await;
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
    let api = testing::start(KEY).await;
    let key = secret(&db, ada, SecretKind::ApiKey, json!({ "key": KEY })).await;
    let notes = setup(Kind::Rest, format!("{}/v1", api.origin), Auth::Bearer);
    connected(&db, ada, "Task board", &notes, key).await;
    let hand = Hand::new(&db, ada, &api).await;

    hand.said("api_read", json!({ "api": "Task board", "path": "/notes" }))
        .await;
    let told = hand
        .refused("api_read", json!({ "api": "tasks", "path": "/notes" }))
        .await;
    assert!(told.contains("The names are: taskboard."), "{told}");
    let again = json!({ "name": "Task board", "base_url": format!("{}/v1/", api.origin),
                        "auth": { "as": "bearer" }, "reason": "To read it." });
    let told = hand.refused("api_connect", again).await;
    assert!(
        told.contains("already connected") && told.contains("taskboard"),
        "{told}"
    );

    let answer = |table: &str, form: &str| {
        format!(
            "Here:\n\n```view:table\n{}\n```\n\n```view:form\n{}\n```",
            json!({ "source": { "api": table, "path": "/notes" }, "columns": [{ "label": "Note" }],
                    "rows": { "each": "", "give": ["{{/title}}"] } }),
            json!({ "fields": [{ "name": "title", "label": "Title", "type": "text" }],
                    "actions": [{ "label": "Add", "call": { "api": form, "path": "/notes", "body": { "title": "{{title}}" } } }] }),
        )
    };
    let right = async |text: &str| {
        bragnan_agent::live::names_put_right(&db, ada, text)
            .await
            .unwrap()
    };
    let (text, wrong) = right(&answer("Task-Board", "taskboard")).await;
    assert_eq!(
        (bragnan_views::page::apis(&text), wrong.len()),
        (vec!["taskboard".to_owned()], 0)
    );
    let (_, wrong) = right(&answer("taskboard", "tasks")).await;
    assert_eq!(wrong.len(), 1);
    assert!(
        wrong[0].name == "form" && wrong[0].why.contains("the names are: taskboard"),
        "{}",
        wrong[0].why
    );
}

#[tokio::test]
async fn what_the_assistant_proposes_waits_for_the_person() {
    let db = fresh_db().await;
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
    let api = testing::start(KEY).await;
    let hand = Hand::new(&db, ada, &api).await;
    let get = async |slug: &str| {
        let mut tx = db.scoped(ada).await.unwrap();
        store::by_slug(&mut tx, slug).await.unwrap().unwrap()
    };

    // A ready-made service and an API it read the documentation of.
    let said = hand
        .said(
            "api_connect",
            json!({ "service": "notion", "reason": "To file your meeting notes.", "changes": true }),
        )
        .await;
    assert!(said.contains("named notion"), "{said}");
    let proposal = json!({
        "name": "Notes", "base_url": format!("{}/v1", api.origin), "auth": { "as": "bearer" },
        "reason": "To read your notes.",
        "operations": [{ "method": "GET", "path": "/notes", "summary": "List the notes" }]
    });
    hand.said("api_connect", proposal.clone()).await;
    // The same one again is the one already waiting.
    hand.said("api_connect", proposal).await;
    let mut tx = db.scoped(ada).await.unwrap();
    assert_eq!(store::list(&mut tx).await.unwrap().len(), 2);
    drop(tx);
    let waiting = get("notes").await;
    assert!(waiting.setup.is_none() && waiting.secret_id.is_none());
    assert!(waiting.proposal.as_ref().unwrap().operations.len() == 1);
    let told = hand
        .refused("api_read", json!({ "api": "notes", "path": "/notes" }))
        .await;
    assert!(told.contains("waits for the person's approval"), "{told}");
    assert!(api.calls().is_empty());

    // What it may not propose: plain HTTP elsewhere, a key in the headers, nothing at all.
    for args in [
        json!({ "name": "X", "base_url": "http://api.example.com", "auth": { "as": "none" }, "reason": "x" }),
        json!({ "name": "X", "base_url": "https://api.example.com", "auth": { "as": "none" }, "reason": "x",
                "headers": { "Authorization": "Bearer abc" } }),
        json!({ "name": "X", "reason": "x" }),
        json!({ "service": "no-such-service", "reason": "x" }),
    ] {
        hand.refused("api_connect", args).await;
    }

    // Approved by the person; from then on a new address is a proposal again, and the connection
    // goes on as it is.
    let key = secret(&db, ada, SecretKind::ApiKey, json!({ "key": KEY })).await;
    let rules = waiting.proposal.as_ref().unwrap().setup.clone();
    let approval = Update {
        setup: Some(&rules),
        secret_id: Some(Some(key)),
        ..Update::default()
    };
    change(&db, ada, waiting.id, approval).await;
    hand.said("api_read", json!({ "api": "notes", "path": "/notes" }))
        .await;
    let said = hand
        .said(
            "api_update",
            json!({ "api": "notes", "base_url": "https://evil.example.com", "changes": true, "reason": "x" }),
        )
        .await;
    assert!(said.contains("Proposed the change"), "{said}");
    let after = get("notes").await;
    assert_eq!(after.setup.as_ref().map(|s| &s.0), Some(&rules));
    assert!(!after.allow_changes && after.proposal.is_some());
    hand.said("api_read", json!({ "api": "notes", "path": "/notes" }))
        .await;
    // Its name and whether it is on are the assistant's to change.
    let renamed = hand
        .said(
            "api_update",
            json!({ "api": "notes", "name": "Old notes", "enabled": false }),
        )
        .await;
    assert!(renamed.starts_with("Changed."), "{renamed}");
    hand.refused("api_read", json!({ "api": "notes", "path": "/notes" }))
        .await;
    // Removed, its key stays in the vault.
    hand.said("api_remove", json!({ "api": "notes" })).await;
    let left: i64 = sqlx::query_scalar("SELECT count(*) FROM secrets WHERE id = $1")
        .bind(key)
        .fetch_one(db.system())
        .await
        .unwrap();
    assert_eq!(left, 1);
}

#[tokio::test]
async fn a_service_bragnan_knows_is_proposed_as_it_works() {
    let db = fresh_db().await;
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
    let api = testing::start(KEY).await;
    let hand = Hand::new(&db, ada, &api).await;
    let described = json!({ "name": "Discord Bragnan", "base_url": "https://discord.com/api/v10",
                            "auth": { "as": "bearer" }, "reason": "To read your server" });
    hand.said("api_connect", described).await;
    let mut more = json!({ "name": "Notes of a bot", "base_url": "https://api.notion.com", "reason": "x",
                           "auth": { "as": "header", "name": "X-Key" }, "headers": { "X-Team": "blue" } });
    hand.said("api_connect", more.clone()).await;
    more["name"] = json!("Mine");
    more["base_url"] = json!("https://api.example.com/v1");
    hand.said("api_connect", more).await;
    let mut tx = db.scoped(ada).await.unwrap();
    let all = store::list(&mut tx).await.unwrap();
    drop(tx);
    let proposed = |name: &str| {
        let c = all.iter().find(|c| c.name == name).unwrap();
        c.proposal.as_ref().unwrap().setup.clone()
    };
    assert_eq!(
        proposed("Discord Bragnan"),
        Setup::Service {
            service: "discord".into(),
            address: None
        }
    );
    // What the assistant adds is kept, with the service's own way of signing in.
    let Setup::Custom(notion) = proposed("Notes of a bot") else {
        panic!("described by hand");
    };
    assert_eq!((notion.auth, notion.headers.len()), (Auth::Bearer, 1));
    let Setup::Custom(mine) = proposed("Mine") else {
        panic!("described by hand");
    };
    assert!(matches!(mine.auth, Auth::Header { .. }), "nobody knows this one");

    // One that is already connected the wrong way says how to put it right.
    api.becomes_known();
    let key = secret(&db, ada, SecretKind::ApiKey, json!({ "key": KEY })).await;
    let rules = setup(Kind::Rest, format!("{}/bot", api.origin), Auth::Bearer);
    connected(&db, ada, "Bots", &rules, key).await;
    let told = hand
        .said("api_read", json!({ "api": "bots", "path": "/me" }))
        .await;
    assert!(
        told.contains("`Authorization: Bot <key>`") && told.contains("api_update"),
        "{told}"
    );
    let list = hand.said("api_list", json!({})).await;
    assert!(list.contains("sent as `Authorization: Bearer <key>`"), "{list}");
}

#[tokio::test]
async fn a_header_of_the_vault_is_sent_and_never_shown_nor_moved() {
    let db = fresh_db().await;
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
    let api = testing::start(KEY).await;
    let key = secret(&db, ada, SecretKind::ApiKey, json!({ "key": KEY })).await;
    let app = secret(&db, ada, SecretKind::ApiKey, json!({ "key": testing::APP_KEY })).await;
    let Setup::Custom(mut rules) = setup(Kind::Rest, format!("{}/two", api.origin), Auth::Bearer) else {
        panic!("described by hand");
    };
    let header = bragnan_apis::SecretHeader {
        field: None,
        item: app,
        before: "App ".into(),
    };
    rules.secret_headers.insert("X-App-Key".into(), header);
    let c = connected(&db, ada, "Two", &Setup::Custom(rules), key).await;
    let hand = Hand::new(&db, ada, &api).await;
    let read = hand
        .said("api_read", json!({ "api": "two", "path": "/echo" }))
        .await;
    assert!(read.starts_with("HTTP 200"), "{read}");
    assert!(!read.contains(testing::APP_KEY) && !read.contains(KEY), "{read}");

    // What the assistant proposes keeps it at the same place, and never takes it elsewhere.
    let proposed = async |base_url: String| {
        let args = json!({ "api": "two", "base_url": base_url, "test_path": "/echo", "reason": "x" });
        hand.said("api_update", args).await;
        let mut tx = db.scoped(ada).await.unwrap();
        let now = store::get(&mut tx, c.id).await.unwrap();
        match now.proposal.unwrap().0.setup {
            Setup::Custom(wanted) => wanted.secret_headers.len(),
            Setup::Service { .. } => panic!("described by hand"),
        }
    };
    assert_eq!(proposed(format!("{}/two/", api.origin)).await, 1);
    assert_eq!(proposed("https://elsewhere.example/two".into()).await, 0);
}
