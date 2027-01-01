//! What the views of an answer read from an API, and what its buttons send to one (ADR-0138): only
//! what the answer holds is asked, only what a view shows is given back, a press is the person's, and
//! an API that fails is left alone.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use axum::{Router, body::Body};
use bragnan_agent::{
    live::{Live, Place, Why},
    runs::{self, StartRun},
};
use bragnan_api::{AppState, router};
use bragnan_apis::testing::{self, FakeApi};
use bragnan_core::{config::Config, error::ErrorKind};
use bragnan_db::{Db, Scope, sqlx, testing::fresh_db};
use bragnan_identity::bootstrap::{self, BootstrapState};
use http::{Request, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;
use uuid::Uuid;

const PASSWORD: &str = "correct horse battery staple";
const KEY: &str = "nk-1234567890abcdef";

fn envelope() -> bragnan_vault::Envelope {
    bragnan_vault::Envelope::new(Arc::new(bragnan_vault::Keyring::from_key(1, [8u8; 32])))
}

struct Instance {
    app: Router,
    db: Db,
    cookies: String,
    csrf: String,
    api: FakeApi,
    connection: String,
}

impl Instance {
    /// A person with the connected API `notes`, which only reads at first.
    async fn new() -> Self {
        let api = testing::start(KEY).await;
        let db = fresh_db().await;
        let storage = std::env::temp_dir().join(format!("bragnan-live-{}", Uuid::now_v7()));
        let private = api.origin.clone();
        let cfg = Config::from_lookup(move |k| match k {
            "BRAGNAN_MODE" => Some("test".into()),
            "BRAGNAN_PUBLIC_URL" => Some("http://localhost:3000".into()),
            "DATABASE_URL" => Some("postgres://unused".into()),
            "BRAGNAN_STORAGE_DIR" => Some(storage.to_string_lossy().into_owned()),
            "BRAGNAN_API_PRIVATE" => Some(private.clone()),
            "BRAGNAN_FEATURE_PUBLIC_APPS" => Some("on".into()),
            _ => None,
        })
        .expect("config");
        let app = router(AppState::new(cfg, db.clone(), envelope()));
        let BootstrapState::Issued { token, .. } = bootstrap::ensure_token(&db, time::Duration::minutes(5))
            .await
            .unwrap()
        else {
            panic!("token expected");
        };
        let first = json!({ "token": token.expose(), "email": "ada@example.test", "password": PASSWORD,
                            "display_name": "Ada", "locale": "en", "timezone": "UTC" });
        let res = app
            .clone()
            .oneshot(
                Request::post("/api/v1/setup/bootstrap")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(first.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        let given: Vec<String> = res
            .headers()
            .get_all(header::SET_COOKIE)
            .iter()
            .filter_map(|v| v.to_str().ok()?.split(';').next().map(str::to_owned))
            .collect();
        let csrf = given.iter().find_map(|c| c.strip_prefix("bragnan_csrf="));
        let mut i = Self {
            app,
            db,
            csrf: csrf.unwrap().to_owned(),
            cookies: given.join("; "),
            api,
            connection: String::new(),
        };
        let setup = json!({ "base_url": format!("{}/v1", i.api.origin), "auth": { "as": "bearer" },
                            "openapi_url": format!("{}/openapi.json", i.api.origin) });
        let new = json!({ "name": "Notes", "setup": setup, "key": { "secret": KEY } });
        let (s, v) = i.ask("POST", "/apis", new).await;
        assert_eq!(s, StatusCode::CREATED, "{v}");
        i.connection = v["id"].as_str().unwrap().to_owned();
        i
    }

    /// The status and the answer, which never holds the key nor the address of the API.
    async fn ask(&self, method: &str, path: &str, body: Value) -> (StatusCode, Value) {
        let req = Request::builder()
            .method(method)
            .uri(format!("/api/v1{path}"))
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::COOKIE, &self.cookies)
            .header("x-csrf-token", &self.csrf)
            .body(Body::from(body.to_string()))
            .unwrap();
        let res = self.app.clone().oneshot(req).await.unwrap();
        let status = res.status();
        let bytes = res.into_body().collect().await.unwrap().to_bytes();
        let v: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        assert!(!v.to_string().contains(KEY), "{method} {path} gave the key back");
        (status, v)
    }

    async fn scope(&self) -> Scope {
        let (tenant_id, user_id) = sqlx::query_as("SELECT tenant_id, id FROM users")
            .fetch_one(self.db.system())
            .await
            .unwrap();
        Scope { tenant_id, user_id }
    }

    /// A request that ended with this view in its answer.
    async fn answered(&self, name: &str, body: &Value) -> Uuid {
        let input = StartRun {
            text: "What do my notes say?".into(),
            ..Default::default()
        };
        let run = runs::start(&self.db, self.scope().await, input)
            .await
            .unwrap()
            .0
            .id;
        sqlx::query(
            "INSERT INTO messages (id, tenant_id, conversation_id, user_id, role, content, run_id)
             SELECT gen_random_uuid(), tenant_id, conversation_id, user_id, 'agent', $2, id
             FROM runs WHERE id = $1",
        )
        .bind(run)
        .bind(format!("Here they are.\n\n```view:{name}\n{body}\n```\n"))
        .execute(self.db.system())
        .await
        .unwrap();
        run
    }

    async fn read(
        &self,
        run: Uuid,
        name: &str,
        body: &Value,
        why: &str,
        approve: bool,
    ) -> (StatusCode, Value) {
        let asked = json!({ "name": name, "body": body.to_string(), "why": why, "approve": approve });
        self.ask("POST", &format!("/runs/{run}/live"), asked).await
    }

    async fn press(&self, run: Uuid, name: &str, body: &Value, more: Value) -> (StatusCode, Value) {
        let mut asked = json!({ "name": name, "body": body.to_string(), "action": 0 });
        for (k, v) in more.as_object().unwrap() {
            asked[k] = v.clone();
        }
        self.ask("POST", &format!("/runs/{run}/press"), asked).await
    }

    async fn allow_changes(&self) {
        let path = format!("/apis/{}", self.connection);
        let (s, v) = self.ask("PATCH", &path, json!({ "allow_changes": true })).await;
        assert_eq!(s, StatusCode::OK, "{v}");
    }

    async fn rule(&self, tool: &str, decision: &str) {
        let path = format!("/tools/{tool}/policy");
        let (s, v) = self.ask("PUT", &path, json!({ "decision": decision })).await;
        assert_eq!(s, StatusCode::OK, "{v}");
    }

    /// As if the last question to the API was this long ago.
    async fn later(&self, seconds: i32) {
        sqlx::query(
            "UPDATE answer_live SET asked_at = asked_at - make_interval(secs => $1),
                                    read_at = read_at - make_interval(secs => $1)",
        )
        .bind(f64::from(seconds))
        .execute(self.db.system())
        .await
        .unwrap();
    }
}

impl Instance {
    /// Data of a page read at this address, chosen by the person.
    async fn value(&self, label: &str, kind: &str, path: &str, pointer: &str) -> Value {
        let source = json!({ "from": "api", "connection_id": self.connection, "path": path, "pointer": pointer, "every": 5 });
        let new = json!({ "label": label, "kind": kind, "source": source });
        let (s, v) = self.ask("POST", "/values", new).await;
        assert_eq!(s, StatusCode::CREATED, "{v}");
        v
    }

    async fn read_value(&self, value: &Value, pressed: bool) -> Value {
        let path = format!("/values/{}/read", value["id"].as_str().unwrap());
        let (s, v) = self.ask("POST", &path, json!({ "pressed": pressed })).await;
        assert_eq!(s, StatusCode::OK, "{v}");
        v
    }

    /// As if everything that was read or asked was this long ago.
    async fn values_later(&self, minutes: i32) {
        sqlx::query(
            "UPDATE page_values SET asked_at = asked_at - make_interval(mins => $1),
                                    read_at = read_at - make_interval(mins => $1)",
        )
        .bind(minutes)
        .execute(self.db.system())
        .await
        .unwrap();
    }
}

/// A table of the notes, read again after a minute.
fn table() -> Value {
    json!({
        "source": { "api": "notes", "path": "/notes", "keep": 60 },
        "title": "My notes",
        "columns": [{ "label": "Number", "type": "number" }, { "label": "Text" }],
        "rows": { "each": "/results", "give": ["{{/id}}", "{{/text}}"] }
    })
}

/// A form that adds a note; the note for oneself is not sent.
fn form() -> Value {
    json!({
        "title": "A new note",
        "fields": [
            { "name": "text", "label": "Text", "type": "text", "required": true },
            { "name": "why", "label": "Why", "type": "text" }
        ],
        "actions": [{ "label": "Add it", "call": {
            "api": "notes", "path": "/notes", "body": { "text": "{{text}}" }, "done": "Added." } }]
    })
}

#[tokio::test]
async fn a_view_shows_what_its_api_says_and_nothing_else() {
    let i = Instance::new().await;
    let view = table();
    let run = i.answered("table", &view).await;
    let before = i.api.calls().len();

    let (s, v) = i.read(run, "table", &view, "opened", false).await;
    assert_eq!((s, v["state"].as_str()), (StatusCode::OK, Some("ready")), "{v}");
    assert_eq!(v["data"]["rows"], json!([[1, "buy milk"]]), "{v}");
    assert_eq!(
        (v["asks"].as_str(), v["api"]["name"].as_str(), v["keep"].as_i64()),
        (Some("GET /notes"), Some("Notes"), Some(60)),
        "{v}"
    );
    // Neither the rest of what the API answered, nor where it is.
    assert!(v["data"].get("source").is_none());
    assert!(
        !v.to_string().contains("next") && !v.to_string().contains("127.0.0.1"),
        "{v}"
    );
    assert_eq!(i.api.calls()[before..], ["GET /v1/notes"]);

    // Opened again: what was kept will do. After a minute it is read again.
    i.read(run, "table", &view, "opened", false).await;
    assert_eq!(i.api.calls().len(), before + 1);
    i.later(61).await;
    i.read(run, "table", &view, "opened", false).await;
    assert_eq!(i.api.calls().len(), before + 2);
    // Twice at once is once.
    i.read(run, "table", &view, "pressed", false).await;
    assert_eq!(i.api.calls().len(), before + 2);

    // The person's own times.
    let path = format!("/runs/{run}/live");
    let settle = |keep: i32, every: i32| json!({ "name": "table", "body": view.to_string(), "keep": keep, "every": every });
    let (s, _) = i.ask("PUT", &path, settle(3600, 300)).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    for (keep, every) in [(-1, 0), (0, 5), (700_000, 0)] {
        let (s, v) = i.ask("PUT", &path, settle(keep, every)).await;
        assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{v}");
    }
    i.later(1800).await;
    let (_, v) = i.read(run, "table", &view, "opened", false).await;
    assert_eq!(
        (v["keep"].as_i64(), v["every"].as_i64()),
        (Some(3600), Some(300)),
        "{v}"
    );
    assert_eq!(i.api.calls().len(), before + 2);
}

#[tokio::test]
async fn only_what_an_answer_holds_is_asked() {
    let i = Instance::new().await;
    let view = table();
    let run = i.answered("table", &view).await;
    let before = i.api.calls().len();

    // Another address, another name, another request, another person: not found, and nothing leaves.
    let mut other = view.clone();
    other["source"]["path"] = "/echo".into();
    let elsewhere = i.answered("table", &other).await;
    for (run, name, body) in [
        (run, "table", &other),
        (run, "list", &view),
        (elsewhere, "table", &view),
        (Uuid::now_v7(), "table", &view),
    ] {
        let (s, v) = i.read(run, name, body, "opened", true).await;
        assert_eq!(s, StatusCode::NOT_FOUND, "{v}");
    }
    let (envelope, private) = (envelope(), vec![i.api.origin.clone()]);
    let somebody = Live {
        db: &i.db,
        scope: Scope {
            user_id: Uuid::now_v7(),
            ..i.scope().await
        },
        envelope: &envelope,
        private: &private,
        tunnels: None,
    };
    let refused = somebody
        .show(Place::Run(run), "table", &view, Why::Pressed, true)
        .await
        .unwrap_err();
    assert_eq!(refused.kind, ErrorKind::NotFound);
    assert_eq!(i.api.calls().len(), before);

    // Who wants to be asked before an API is read is asked by the view too, once.
    i.rule("api_read", "ask").await;
    let (_, v) = i.read(run, "table", &view, "opened", false).await;
    assert_eq!(
        (v["state"].as_str(), i.api.calls().len()),
        (Some("ask"), before),
        "{v}"
    );
    let (_, v) = i.read(run, "table", &view, "pressed", true).await;
    assert_eq!(v["state"], "ready", "{v}");
    i.later(61).await;
    let (_, v) = i.read(run, "table", &view, "opened", false).await;
    assert_eq!(
        (v["state"].as_str(), i.api.calls().len()),
        (Some("ready"), before + 2),
        "{v}"
    );
    // Forbidden, it is read no more.
    i.rule("api_read", "deny").await;
    i.later(61).await;
    let (_, v) = i.read(run, "table", &view, "pressed", true).await;
    assert_eq!(
        (v["problem"].as_str(), i.api.calls().len()),
        (Some("not_allowed"), before + 2),
        "{v}"
    );
}

/// The page offers a way out then, never another key (ADR-0137).
#[tokio::test]
async fn an_api_that_refuses_the_address_of_the_server_says_so() {
    let i = Instance::new().await;
    let mut view = table();
    view["source"]["path"] = json!("/walled");
    let run = i.answered("table", &view).await;
    let (_, v) = i.read(run, "table", &view, "opened", false).await;
    assert_eq!(
        (v["state"].as_str(), v["problem"].as_str()),
        (Some("failed"), Some("address_refused")),
        "{v}"
    );
}

#[tokio::test]
async fn an_api_that_fails_is_left_alone_longer_each_time() {
    let i = Instance::new().await;
    let view = table();
    let run = i.answered("table", &view).await;
    i.read(run, "table", &view, "opened", false).await;
    i.api.change_key("another");
    i.later(61).await;

    // What was read before is still shown, with why it is old.
    let (_, v) = i.read(run, "table", &view, "opened", false).await;
    assert_eq!(
        (v["state"].as_str(), v["problem"].as_str()),
        (Some("ready"), Some("unauthorized")),
        "{v}"
    );
    assert_eq!(v["data"]["rows"], json!([[1, "buy milk"]]), "{v}");

    // A page left open for a day, that asks every 30 seconds: the tries become rare.
    let failures = async || -> i32 {
        sqlx::query_scalar("SELECT failures FROM answer_live")
            .fetch_one(i.db.system())
            .await
            .unwrap()
    };
    assert_eq!(failures().await, 1);
    for _ in 0..200 {
        i.later(30).await;
        i.read(run, "table", &view, "again", false).await;
    }
    let tried = failures().await;
    assert!((4..=8).contains(&tried), "{tried} tries in 100 minutes");

    // The person may try again at once; the API works again, and nothing is left of the failures.
    i.api.change_key(KEY);
    let (_, v) = i.read(run, "table", &view, "pressed", false).await;
    assert_eq!(
        (v["state"].as_str(), &v["problem"]),
        (Some("ready"), &Value::Null),
        "{v}"
    );
    assert_eq!(failures().await, 0);
}

#[tokio::test]
async fn a_button_sends_what_the_person_filled_in_once_they_agreed() {
    let i = Instance::new().await;
    let view = form();
    let run = i.answered("form", &view).await;
    let before = i.api.calls().len();
    let filled = json!({ "text": "call the plumber", "why": "the private reason", "admin": true });
    let press = async |approve: bool| {
        i.press(
            run,
            "form",
            &view,
            json!({ "values": filled, "approve": approve }),
        )
        .await
    };

    // The connection only reads: said before the person agrees to anything.
    let (_, v) = press(true).await;
    assert_eq!(
        (v["state"].as_str(), v["problem"].as_str(), v["asks"].as_str()),
        (Some("failed"), Some("read_only"), Some("POST /notes")),
        "{v}"
    );
    i.allow_changes().await;
    let (_, v) = press(false).await;
    assert_eq!(
        (v["state"].as_str(), &v["fields"], v["every_time"].as_bool()),
        (Some("ask"), &json!(["Text"]), Some(false)),
        "{v}"
    );
    assert_eq!(i.api.calls().len(), before, "nothing left before a yes");
    let (s, v) = i
        .press(run, "form", &view, json!({ "values": {}, "approve": true }))
        .await;
    assert_eq!(
        (s, v["fields"][0]["field"].as_str()),
        (StatusCode::UNPROCESSABLE_ENTITY, Some("text")),
        "{v}"
    );

    let (_, v) = press(true).await;
    assert_eq!(
        (v["state"].as_str(), v["done"].as_str()),
        (Some("done"), Some("Added.")),
        "{v}"
    );
    // Only the field the call names, with the method the person was told.
    let sent = r#"POST /v1/notes {"text":"call the plumber"}"#;
    assert_eq!(i.api.calls()[before..], [sent]);
    // Agreed once for this button.
    let (_, v) = press(false).await;
    assert_eq!(
        (v["state"].as_str(), i.api.calls().len()),
        (Some("done"), before + 2),
        "{v}"
    );

    // Written down: who, where, which fields. Never what they said.
    let entries: Vec<Value> =
        sqlx::query_scalar("SELECT to_jsonb(a) FROM audit_log a WHERE action = 'answer.sent'")
            .fetch_all(i.db.system())
            .await
            .unwrap();
    assert_eq!(entries.len(), 2);
    assert_eq!(
        entries[0]["metadata"]["fields"],
        json!(["text"]),
        "{}",
        entries[0]
    );
    let all = Value::from(entries).to_string();
    assert!(!all.contains("plumber") && !all.contains("private reason") && !all.contains(KEY));

    // What the person forbids the assistant, a button it wrote does not do either.
    i.rule("api_write", "deny").await;
    let (_, v) = press(true).await;
    assert_eq!(
        (v["problem"].as_str(), i.api.calls().len()),
        (Some("not_allowed"), before + 2),
        "{v}"
    );
}

#[tokio::test]
async fn a_deletion_is_asked_every_time_and_only_for_what_is_on_screen() {
    let i = Instance::new().await;
    i.allow_changes().await;
    let view = json!({
        "source": { "api": "notes", "path": "/notes" },
        "items": { "each": "/results", "give": { "title": "{{/text}}", "actions": [
            { "label": "Delete", "call": { "api": "notes", "method": "DELETE", "path": "/notes/{{/id}}" } }] } }
    });
    let run = i.answered("cards", &view).await;
    let (_, shown) = i.read(run, "cards", &view, "opened", false).await;
    assert_eq!(shown["state"], "ready", "{shown}");
    let before = i.api.calls().len();
    let press = async |approve: bool, read_at: &Value| {
        let more = json!({ "item": 0, "approve": approve, "read_at": read_at });
        i.press(run, "cards", &view, more).await
    };

    for _ in 0..2 {
        let (_, v) = press(false, &shown["read_at"]).await;
        assert_eq!(
            (v["state"].as_str(), v["every_time"].as_bool(), v["asks"].as_str()),
            (Some("ask"), Some(true), Some("DELETE /notes/1")),
            "{v}"
        );
        let (_, v) = press(true, &shown["read_at"]).await;
        assert_eq!(v["state"], "done", "{v}");
    }
    assert_eq!(
        i.api.calls()[before..],
        ["DELETE /v1/notes/1", "DELETE /v1/notes/1"]
    );

    // The list was read again meanwhile: another note may be at this place.
    i.later(3600).await;
    i.read(run, "cards", &view, "pressed", false).await;
    let (s, _) = press(true, &shown["read_at"]).await;
    assert_eq!(s, StatusCode::CONFLICT);
    let (s, _) = press(true, &Value::Null).await;
    assert_eq!(s, StatusCode::CONFLICT);
    assert_eq!(i.api.calls().len(), before + 3, "only the reading");
}

/// An answer kept as an app (ADR-0139): its page asks nothing that its person did not accept, through
/// the connection they chose and no other.
#[tokio::test]
async fn an_answer_becomes_an_app_that_reads_and_sends_through_the_chosen_connection() {
    let i = Instance::new().await;
    i.allow_changes().await;
    let (view, form) = (table(), form());
    let run = i.answered("table", &view).await;
    sqlx::query("UPDATE messages SET content = content || $2 WHERE run_id = $1 AND role = 'agent'")
        .bind(run)
        .bind(format!("\n```view:form\n{form}\n```\n"))
        .execute(i.db.system())
        .await
        .unwrap();

    // The draft says what it asks, and neither the key nor whose connection it is.
    let (s, d) = i.ask("POST", &format!("/runs/{run}/app"), json!({})).await;
    assert_eq!(s, StatusCode::CREATED, "{d}");
    assert_eq!(
        (d["name"].as_str(), d["built"].as_bool()),
        (Some("My notes"), Some(true)),
        "{d}"
    );
    assert_eq!(d["app_id"], "app.mine.my-notes", "{d}");
    let accepted = json!(["api_read:notes:GET /notes", "api_send:notes:POST /notes"]);
    assert_eq!(d["permissions"], accepted, "{d}");
    assert_eq!(d["apis"][0]["title"]["en"], "Notes", "{d}");
    let before = i.api.calls().len();

    let id = d["id"].as_str().unwrap();
    let install = format!("/apps/drafts/{id}/install");
    let (s, v) = i
        .ask(
            "POST",
            &install,
            json!({ "accepted_permissions": ["api_read:notes:GET /notes"] }),
        )
        .await;
    assert_eq!(s, StatusCode::CONFLICT, "less than it asks: {v}");
    let (s, v) = i
        .ask("POST", &install, json!({ "accepted_permissions": accepted }))
        .await;
    assert_eq!(s, StatusCode::NO_CONTENT, "{v}");

    // Installed by its author, it goes on with the connection of the answer.
    let (s, page) = i.ask("GET", "/apps/app.mine.my-notes/page", Value::Null).await;
    assert_eq!(s, StatusCode::OK, "{page}");
    assert!(
        page["markdown"].as_str().unwrap().contains("```view:table"),
        "{page}"
    );
    let api = &page["connections"][0];
    assert_eq!(
        (
            api["chosen"]["id"].as_str(),
            &api["chosen"]["problem"],
            &api["fitting"]
        ),
        (Some(&*i.connection), &Value::Null, &json!([i.connection])),
        "{page}"
    );

    // What was accepted with the app is not asked again, and nothing else is ever sent.
    let read = json!({ "name": "table", "body": view.to_string(), "why": "opened" });
    i.rule("api_read", "ask").await;
    let (_, v) = i.ask("POST", "/apps/app.mine.my-notes/live", read.clone()).await;
    assert_eq!(v["data"]["rows"], json!([[1, "buy milk"]]), "{v}");
    let press =
        json!({ "name": "form", "body": form.to_string(), "action": 0, "values": { "text": "call" } });
    let (_, v) = i
        .ask("POST", "/apps/app.mine.my-notes/press", press.clone())
        .await;
    assert_eq!(
        (v["state"].as_str(), v["done"].as_str()),
        (Some("done"), Some("Added.")),
        "{v}"
    );
    assert_eq!(
        i.api.calls()[before..],
        ["GET /v1/notes", r#"POST /v1/notes {"text":"call"}"#]
    );
    let mut other = view.clone();
    other["source"]["path"] = "/echo".into();
    let other = json!({ "name": "table", "body": other.to_string(), "why": "pressed", "approve": true });
    let (s, v) = i.ask("POST", "/apps/app.mine.my-notes/live", other).await;
    assert_eq!(s, StatusCode::NOT_FOUND, "{v}");

    // Without a connection it asks nobody, and says so; a connection of nobody is refused.
    let choose = "/apps/app.mine.my-notes/connections/notes";
    let (s, v) = i
        .ask("PUT", choose, json!({ "connection_id": Uuid::now_v7() }))
        .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{v}");
    let (s, _) = i.ask("PUT", choose, json!({ "connection_id": null })).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (_, v) = i.ask("POST", "/apps/app.mine.my-notes/live", read).await;
    assert_eq!(
        (v["state"].as_str(), v["problem"].as_str()),
        (Some("failed"), Some("no_connection")),
        "{v}"
    );
    let (_, v) = i
        .ask("POST", "/apps/app.mine.my-notes/press", press.clone())
        .await;
    assert_eq!(v["problem"], "no_connection", "{v}");
    let (_, apps) = i.ask("GET", "/apps", Value::Null).await;
    let app = &apps["apps"][0];
    assert_eq!(app["installed"]["to_connect"], json!(["notes"]), "{app}");
    assert_eq!(app["latest"]["has_page"], true, "{app}");

    // Turned off, its page is closed.
    let (s, v) = i
        .ask("PATCH", "/apps/app.mine.my-notes", json!({ "enabled": false }))
        .await;
    assert!(s.is_success(), "{v}");
    let (s, v) = i.ask("POST", "/apps/app.mine.my-notes/press", press).await;
    assert_eq!(s, StatusCode::FORBIDDEN, "{v}");
    assert_eq!(i.api.calls().len(), before + 2);
}

#[tokio::test]
async fn an_answer_that_does_nothing_is_not_an_app() {
    let i = Instance::new().await;
    let view = json!({ "columns": [{ "label": "City" }], "rows": [["Lisbon"]] });
    let run = i.answered("table", &view).await;
    let make = async |run: Uuid, body: Value| i.ask("POST", &format!("/runs/{run}/app"), body).await;
    let (s, v) = make(run, json!({})).await;
    assert_eq!(
        (s, v["fields"][0]["code"].as_str()),
        (StatusCode::UNPROCESSABLE_ENTITY, Some("nothing_to_keep")),
        "{v}"
    );
    assert_eq!(make(Uuid::now_v7(), json!({})).await.0, StatusCode::NOT_FOUND);

    // The API of the answer is gone since: said, rather than an app that can never work.
    let run = i.answered("table", &table()).await;
    let (s, v) = make(run, json!({ "title": "x".repeat(61) })).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{v}");
    i.ask("DELETE", &format!("/apis/{}", i.connection), Value::Null)
        .await;
    let (_, v) = make(run, json!({})).await;
    assert_eq!(v["fields"][0]["code"], "api_gone", "{v}");
}

/// The page of an app on the web (ADR-0202): a copy that sends nothing, whose values are shown only when its person
/// says so, and read once for everybody.
#[tokio::test]
async fn an_app_on_the_web_shows_a_copy_that_sends_nothing() {
    let i = Instance::new().await;
    i.allow_changes().await;
    let run = i.answered("table", &table()).await;
    sqlx::query("UPDATE messages SET content = content || $2 WHERE run_id = $1 AND role = 'agent'")
        .bind(run)
        .bind(format!("\n```view:form\n{}\n```\n", form()))
        .execute(i.db.system())
        .await
        .unwrap();
    let (_, d) = i.ask("POST", &format!("/runs/{run}/app"), json!({})).await;
    let install = format!("/apps/drafts/{}/install", d["id"].as_str().unwrap());
    let accepted = json!({ "accepted_permissions": d["permissions"] });
    let (s, v) = i.ask("POST", &install, accepted).await;
    assert_eq!(s, StatusCode::NO_CONTENT, "{v}");
    let before = i.api.calls().len();

    let public = "/apps/app.mine.my-notes/public";
    let (s, made) = i.ask("PUT", public, json!({})).await;
    assert_eq!(s, StatusCode::OK, "{made}");
    let url = made["url"].as_str().unwrap();
    let slug = url.strip_prefix("http://localhost:3000/p/").unwrap().to_owned();
    assert!(slug.starts_with("my-notes-"), "{slug}");
    // A visitor has neither a session nor a token.
    let visit = async |more: Value| {
        let mut asked = json!({ "slug": slug });
        for (k, v) in more.as_object().unwrap() {
            asked[k] = v.clone();
        }
        let req = Request::post("/api/v1/shared/app")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(asked.to_string()))
            .unwrap();
        let res = i.app.clone().oneshot(req).await.unwrap();
        let status = res.status();
        let bytes = res.into_body().collect().await.unwrap().to_bytes();
        (
            status,
            serde_json::from_slice::<Value>(&bytes).unwrap_or(Value::Null),
        )
    };
    let (s, v) = visit(json!({})).await;
    assert_eq!((s, &v["locked"]), (StatusCode::OK, &json!(false)), "{v}");
    let text = v["page"]["markdown"].as_str().unwrap();
    assert!(text.contains("view:form") && text.contains("Add it"), "{text}");
    for hidden in ["/notes", "\"notes\"", "buy milk", "view:table"] {
        assert!(!text.contains(hidden), "{hidden}: {text}");
    }
    assert_eq!(i.api.calls().len(), before, "nothing was read for a visitor");

    // With its values: read once for everybody, whatever the view says it keeps.
    let (s, again) = i.ask("PUT", public, json!({ "live": true })).await;
    assert_eq!((s, &again["url"]), (StatusCode::OK, &made["url"]), "{again}");
    for (later, calls) in [(0, 1), (100, 1), (400, 2)] {
        i.later(later).await;
        let (_, v) = visit(json!({})).await;
        let page = &v["page"];
        assert!(page["markdown"].as_str().unwrap().contains("buy milk"), "{v}");
        assert!(page["read_at"].is_string(), "{v}");
        assert_eq!(i.api.calls().len(), before + calls, "after {later} seconds");
    }

    // Behind a password, it says nothing before it; the pass opens it again until the password changes.
    let (_, v) = i.ask("PUT", public, json!({ "locked": true })).await;
    assert_eq!(v["fields"][0]["code"], "required", "{v}");
    let (_, v) = i
        .ask("PUT", public, json!({ "locked": true, "password": "short" }))
        .await;
    assert_eq!(v["fields"][0]["code"], "too_short", "{v}");
    let (s, v) = i
        .ask(
            "PUT",
            public,
            json!({ "locked": true, "password": "open sesame" }),
        )
        .await;
    assert_eq!((s, &v["locked"]), (StatusCode::OK, &json!(true)), "{v}");
    let (s, v) = visit(json!({})).await;
    assert_eq!((s, v), (StatusCode::OK, json!({ "locked": true, "page": null })));
    let (s, v) = visit(json!({ "password": "open barley" })).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{v}");
    let (_, v) = visit(json!({ "password": "open sesame" })).await;
    let pass = v["page"]["pass"].clone();
    assert!(pass.is_string(), "{v}");
    let (_, v) = visit(json!({ "pass": pass })).await;
    assert_eq!(v["locked"], false, "{v}");
    // Kept when nothing is said of it, changed when another is given.
    i.ask("PUT", public, json!({ "locked": true, "live": true }))
        .await;
    assert_eq!(visit(json!({ "pass": pass })).await.1["locked"], false);
    i.ask(
        "PUT",
        public,
        json!({ "locked": true, "password": "another one" }),
    )
    .await;
    assert_eq!(visit(json!({ "pass": pass })).await.1["locked"], true);

    let (_, mine) = i.ask("GET", "/me/public-apps", Value::Null).await;
    assert_eq!(mine.as_array().map(Vec::len), Some(1), "{mine}");
    assert_eq!(mine[0]["opened"], 7, "{mine}");
    assert!(!mine.to_string().contains("argon2"), "{mine}");

    // An app turned off is closed to visitors too; taken off, the address opens nothing.
    i.ask("PUT", public, json!({})).await;
    i.ask("PATCH", "/apps/app.mine.my-notes", json!({ "enabled": false }))
        .await;
    assert_eq!(visit(json!({})).await.0, StatusCode::NOT_FOUND);
    i.ask("PATCH", "/apps/app.mine.my-notes", json!({ "enabled": true }))
        .await;
    assert_eq!(visit(json!({})).await.0, StatusCode::OK);
    let (s, _) = i.ask("DELETE", public, Value::Null).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    assert_eq!(visit(json!({})).await.0, StatusCode::NOT_FOUND);
    let (s, _) = i.ask("DELETE", public, Value::Null).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn data_of_a_page_is_read_in_an_api_when_it_is_time() {
    let i = Instance::new().await;
    let before = i.api.calls().len();

    // The person looks at what the address answers, and chooses in it.
    let asked = json!({ "connection_id": i.connection, "path": "/notes" });
    let (s, v) = i.ask("POST", "/values/try", asked).await;
    assert_eq!((s, &v["problem"]), (StatusCode::OK, &Value::Null), "{v}");
    assert_eq!(v["answer"]["results"][0]["text"], "buy milk", "{v}");
    let (s, v) = i
        .ask(
            "POST",
            "/values/try",
            json!({ "connection_id": i.connection, "path": "/nothing" }),
        )
        .await;
    assert_eq!(
        (s, v["problem"].as_str()),
        (StatusCode::OK, Some("not_found")),
        "{v}"
    );
    let (s, v) = i
        .ask(
            "POST",
            "/values/try",
            json!({ "connection_id": i.connection, "path": "notes" }),
        )
        .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{v}");

    let text = i.value("Next thing", "text", "/notes", "/results/0/text").await;
    let number = i.value("Its number", "number", "/notes", "/results/0/id").await;
    assert_eq!(
        (&text["value"], &text["reading"]["read_at"]),
        (&Value::Null, &Value::Null),
        "{text}"
    );
    assert!(text["reading"]["next_at"].is_string(), "{text}");

    // One question for both.
    let v = i.read_value(&text, false).await;
    assert_eq!(v["value"], "buy milk", "{v}");
    assert_eq!(i.api.calls().len(), before + 3);
    let v = i.read_value(&number, false).await;
    assert_eq!(
        (&v["value"], &v["reading"]["problem"]),
        (&json!(1), &Value::Null),
        "{v}"
    );
    assert_eq!(i.api.calls().len(), before + 3);
    // What is made from it follows.
    let twice = json!({ "label": "Twice", "kind": "number", "source": { "from": "formula", "formula": "its_number * 2" } });
    let (_, v) = i.ask("POST", "/values", twice).await;
    assert_eq!(v["value"], json!(2.0), "{v}");

    // After its minutes, once more; another name does not read it again, nor forget it.
    i.values_later(6).await;
    i.read_value(&text, false).await;
    i.read_value(&text, false).await;
    assert_eq!(i.api.calls().len(), before + 4);
    let path = format!("/values/{}", text["id"].as_str().unwrap());
    let (s, v) = i.ask("PATCH", &path, json!({ "label": "First thing" })).await;
    assert_eq!(
        (s, v["value"].as_str()),
        (StatusCode::OK, Some("buy milk")),
        "{v}"
    );
    // It is not typed, and it is asked again from the start elsewhere.
    let (s, v) = i.ask("PATCH", &path, json!({ "value": "mine" })).await;
    assert_eq!(
        (s, v["fields"][0]["code"].as_str()),
        (StatusCode::UNPROCESSABLE_ENTITY, Some("value_computed")),
        "{v}"
    );
    let source = json!({ "from": "api", "connection_id": i.connection, "path": "/notes", "pointer": "/next", "every": 60 });
    let (_, v) = i.ask("PATCH", &path, json!({ "source": source })).await;
    assert_eq!(
        (&v["value"], &v["reading"]["read_at"]),
        (&Value::Null, &Value::Null),
        "{v}"
    );

    for (kind, wrong, field) in [
        (
            "number",
            json!({ "from": "api", "connection_id": Uuid::now_v7(), "path": "/notes" }),
            "connection_id",
        ),
        (
            "number",
            json!({ "from": "api", "connection_id": i.connection, "path": "notes" }),
            "path",
        ),
        (
            "number",
            json!({ "from": "api", "connection_id": i.connection, "path": "/notes", "every": 1 }),
            "every",
        ),
        (
            "place",
            json!({ "from": "api", "connection_id": i.connection, "path": "/notes" }),
            "source",
        ),
    ] {
        let (s, v) = i
            .ask(
                "POST",
                "/values",
                json!({ "label": "X", "kind": kind, "source": wrong }),
            )
            .await;
        assert_eq!(
            (s, v["fields"][0]["field"].as_str()),
            (StatusCode::UNPROCESSABLE_ENTITY, Some(field)),
            "{v}"
        );
    }
}

#[tokio::test]
async fn data_whose_api_fails_is_left_alone_until_its_owner_asks() {
    let i = Instance::new().await;
    let value = i.value("Next thing", "text", "/notes", "/results/0/text").await;
    i.read_value(&value, false).await;

    i.api.change_key("another-key-1234567890");
    for _ in 0..8 {
        i.values_later(60).await;
        let v = i.read_value(&value, false).await;
        // What was read last stays, with why it is old.
        assert_eq!(
            (v["value"].as_str(), v["reading"]["problem"].as_str()),
            (Some("buy milk"), Some("unauthorized")),
            "{v}"
        );
    }
    let failures: i32 = sqlx::query_scalar("SELECT failures FROM page_values")
        .fetch_one(i.db.system())
        .await
        .unwrap();
    assert_eq!(
        failures, 3,
        "each reading that fails counts: it was asked three times, not eight"
    );
    let (_, all) = i.ask("GET", "/values", Value::Null).await;
    assert_eq!(all[0]["reading"]["next_at"], Value::Null, "{all}");

    i.api.change_key(KEY);
    let v = i.read_value(&value, true).await;
    assert_eq!(v["reading"]["problem"], Value::Null, "{v}");
    assert!(v["reading"]["next_at"].is_string(), "{v}");

    // Its answer has nothing there any more.
    let gone = i.value("Gone", "text", "/notes", "/results/9/text").await;
    i.values_later(1).await;
    let v = i.read_value(&gone, false).await;
    assert_eq!(v["reading"]["problem"], "nothing_there", "{v}");
}

#[tokio::test]
async fn an_address_the_assistant_wrote_waits_for_who_wants_to_be_asked() {
    let i = Instance::new().await;
    i.rule("api_read", "ask").await;
    let before = i.api.calls().len();
    // Chosen by the person: that was their agreement.
    let chosen = i.value("Chosen", "text", "/notes", "/results/0/text").await;
    let v = i.read_value(&chosen, false).await;
    assert_eq!(
        (v["value"].as_str(), i.api.calls().len()),
        (Some("buy milk"), before + 1),
        "{v}"
    );

    // Written by somebody else than them.
    let written = i.value("Written", "text", "/echo", "/to").await;
    sqlx::query("UPDATE page_values SET approved_at = NULL WHERE label = 'Written'")
        .execute(i.db.system())
        .await
        .unwrap();
    let v = i.read_value(&written, false).await;
    assert_eq!(
        (
            &v["value"],
            v["reading"]["problem"].as_str(),
            &v["reading"]["next_at"]
        ),
        (&Value::Null, Some("ask"), &Value::Null),
        "{v}"
    );
    assert_eq!(i.api.calls().len(), before + 1);
    let v = i.read_value(&written, true).await;
    assert!(v["value"].is_string() && v["reading"]["problem"].is_null(), "{v}");
    assert_eq!(i.api.calls().len(), before + 2);

    // Forbidden, it is read no more, whoever presses.
    i.rule("api_read", "deny").await;
    i.values_later(120).await;
    let v = i.read_value(&written, true).await;
    assert_eq!(v["reading"]["problem"], "not_allowed", "{v}");
    assert_eq!(i.api.calls().len(), before + 2);
}
