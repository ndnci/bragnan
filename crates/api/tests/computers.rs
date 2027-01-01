#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The person's own computers (ADR-0144), from the call of the assistant to the disk and back: the real
//! program of a computer, connected to a real instance.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use axum::Router;
use bragnan_agent::computers;
use bragnan_agent::runs::{self, StartRun};
use bragnan_agent::sights;
use bragnan_agent::tools::computer::{
    COMPUTER_ACT, COMPUTER_CHANGE, COMPUTER_CODE, COMPUTER_FILES, COMPUTER_LIST, COMPUTER_LOOK, COMPUTER_RUN,
    ComputerAccess,
};
use bragnan_agent::tools::my_browser;
use bragnan_agent::tools::{Registry, ToolCtx, ToolError};
use bragnan_api::{AppState, router};
use bragnan_computer::answer::{Answer, Done, Failed, Item, Outcome, Page, Screen, Tab, Window};
use bragnan_computer::follow::{Computer, Person};
use bragnan_computer::link::{self, Ended};
use bragnan_computer::order::{Act, Order, What};
use bragnan_computer::rights::{Ask, CodingAgent, Folder, Program as Allowed, Rights};
use bragnan_core::config::Config;
use bragnan_db::testing::fresh_db;
use bragnan_db::{Db, Scope, sqlx};
use bragnan_files::{Limits, Stores};
use bragnan_identity::bootstrap::{self, BootstrapState};
use bragnan_paired::store::Store;
use bragnan_paired::{Program, pair};
use bragnan_providers::{ChatMessage, Part, Role};
use bragnan_vault::{Envelope, Keyring};
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;
use utoipa::OpenApi as _;
use uuid::Uuid;

static COMPUTER: Program = Program {
    agent: "bragnan-computer/test",
    kind: "computer",
    other_kind: "another kind",
    pair_first: "pair first",
    pair_again: "pair again",
};

/// The person at the computer: always the same answer, and how many times they were asked.
#[derive(Clone)]
struct Says(bool, Arc<AtomicUsize>);

impl Person for Says {
    async fn accepts(&self, _: &Order) -> bool {
        self.1.fetch_add(1, Ordering::SeqCst);
        self.0
    }
    fn sees(&self, _: Option<&What>) {}
    async fn act(&self, request: Uuid, _: &Act) -> Result<Screen, Failed> {
        self.look(request).await
    }
    async fn look(&self, _: Uuid) -> Result<Screen, Failed> {
        Ok(Screen {
            picture: PICTURE.into(),
            width: 1400,
            height: 875,
            windows: vec![Window {
                app: "editor".into(),
                title: "Invoice 12".into(),
            }],
            items: vec![Item {
                number: 1,
                kind: "button".into(),
                name: "Send".into(),
                holds: None,
                at: Some((700, 400)),
            }],
            covered: vec!["KeePassXC".into()],
            more: false,
        })
    }
}

/// What starts and ends a JPEG, in Base64: nothing here draws it.
// cspell:ignore ABAQAAAQABAAD
const PICTURE: &str = "/9j/4AAQSkZJRgABAQAAAQABAAD/2Q==";

struct Lab {
    db: Db,
    url: String,
    http: reqwest::Client,
    cookie: String,
    csrf: String,
    me: Scope,
    run: Uuid,
    tools: Registry,
    envelope: Envelope,
    /// Everything of this test on the disk.
    root: PathBuf,
}

/// The program of a computer that runs.
struct There {
    id: Uuid,
    store: Store,
    folder: PathBuf,
    computer: Arc<Computer<Says>>,
    asked: Arc<AtomicUsize>,
    serves: JoinHandle<Ended>,
}

impl Drop for There {
    fn drop(&mut self) {
        self.serves.abort();
    }
}

async fn lab() -> Lab {
    lab_with("on").await
}

/// `browsers`: whether an administrator lets people connect their own browser (ADR-0169).
async fn lab_with(browsers: &'static str) -> Lab {
    let db = fresh_db().await;
    let root = std::env::temp_dir().join(format!("bragnan-computers-{}", Uuid::now_v7()));
    std::fs::create_dir_all(root.join("files")).unwrap();
    // The rights hold real paths, and the temporary folder is a link on some systems.
    let root = root.canonicalize().unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let cfg = Config::from_lookup(|k| match k {
        "BRAGNAN_MODE" => Some("test".into()),
        "BRAGNAN_PUBLIC_URL" => Some(url.clone()),
        "DATABASE_URL" => Some("postgres://unused".into()),
        "BRAGNAN_STORAGE_DIR" => Some(root.join("storage").to_string_lossy().into_owned()),
        // One test asks every operation twice.
        "BRAGNAN_API_RATE_LIMIT" => Some("100000".into()),
        "BRAGNAN_FEATURE_YOUR_BROWSER" => Some(browsers.into()),
        _ => None,
    })
    .unwrap();
    let envelope = Envelope::new(Arc::new(Keyring::from_key(1, [8u8; 32])));
    let app: Router = router(AppState::new(cfg, db.clone(), envelope.clone()));
    tokio::spawn(async move { axum::serve(listener, app).await });

    let BootstrapState::Issued { token, .. } = bootstrap::ensure_token(&db, time::Duration::minutes(5))
        .await
        .unwrap()
    else {
        panic!("token expected");
    };
    let http = reqwest::Client::new();
    let made = http
        .post(format!("{url}/api/v1/setup/bootstrap"))
        .json(&json!({
            "token": token.expose(), "email": "ada@example.test", "password": "correct horse battery staple",
            "display_name": "Ada", "locale": "en", "timezone": "UTC"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(made.status(), StatusCode::CREATED);
    let cookies: Vec<String> = made
        .headers()
        .get_all("set-cookie")
        .iter()
        .map(|c| c.to_str().unwrap().split(';').next().unwrap().to_owned())
        .collect();
    let csrf = cookies
        .iter()
        .find_map(|c| c.strip_prefix("bragnan_csrf="))
        .unwrap()
        .to_owned();
    let (tenant_id, user_id): (Uuid, Uuid) = sqlx::query_as("SELECT tenant_id, id FROM users")
        .fetch_one(db.system())
        .await
        .unwrap();
    let me = Scope { tenant_id, user_id };
    let start = StartRun {
        text: "Look at my computer".into(),
        ..Default::default()
    };
    let (run, _) = runs::start(&db, me, start).await.unwrap();
    let access = ComputerAccess {
        stores: Stores::new(envelope.clone(), root.join("storage")),
        limits: Limits {
            default_quota: None,
            scanning: false,
        },
    };
    Lab {
        tools: Registry::builtin().with_computers(&access),
        cookie: cookies.join("; "),
        run: run.id,
        db,
        url,
        http,
        csrf,
        me,
        envelope,
        root,
    }
}

impl Lab {
    async fn call(&self, method: Method, path: &str, body: Value) -> (StatusCode, Value) {
        let answer = self
            .http
            .request(method, format!("{}{path}", self.url))
            .header("cookie", &self.cookie)
            .header("x-csrf-token", &self.csrf)
            .json(&body)
            .send()
            .await
            .unwrap();
        let status = answer.status();
        (status, answer.json().await.unwrap_or(Value::Null))
    }

    async fn code(&self, kind: &str) -> String {
        let (s, made) = self
            .call(Method::POST, "/api/v1/me/pairings", json!({ "kind": kind }))
            .await;
        assert_eq!(s, StatusCode::CREATED, "{made}");
        made["code"].as_str().unwrap().to_owned()
    }

    /// `files` of this test, to read and change, and the shell, that both ask as `ask` says.
    fn rights(&self, ask: Ask) -> Rights {
        Rights {
            folders: vec![Folder {
                path: self.root.join("files"),
                write: true,
                ask,
            }],
            programs: vec![Allowed { path: shell(), ask }],
            screen: Some(ask),
            hands: Some(ask),
            agents: vec![],
            sites: vec![],
        }
    }

    /// A computer that says what it allows and does not listen: the test takes its orders in its place.
    async fn known(&self) -> Uuid {
        let session = self.paired("Desk").await.load().unwrap();
        let says = json!({ "system": "linux", "version": "1.0.0", "rights": self.rights(Ask::Never), "paused": false });
        let known = self
            .http
            .put(format!("{}/api/v1/computer", self.url))
            .bearer_auth(session.token)
            .json(&says)
            .send()
            .await
            .unwrap();
        assert_eq!(known.status(), StatusCode::NO_CONTENT);
        session.id.unwrap().parse().unwrap()
    }

    /// Pairs a computer with a code, as `bragnan computer connect` does.
    async fn paired(&self, name: &str) -> Store {
        let store = Store::new(self.root.join("bragnan").join(name), &COMPUTER);
        let http = bragnan_paired::http::plain_client(&COMPUTER).unwrap();
        let who = pair::inspect(&http, &self.url, None).await.unwrap();
        let code = self.code("computer").await;
        let session = pair::redeem(&http, &self.url, &code, None, name, &who, &COMPUTER)
            .await
            .unwrap();
        store.save(&session).unwrap();
        store
    }

    /// Starts the program of a computer, and waits until the instance sees it.
    async fn serve(&self, store: Store, rights: &Rights, says: bool) -> There {
        let folder = store.beside("");
        rights.save(&folder).unwrap();
        let asked = Arc::<AtomicUsize>::default();
        let known = link::known(&store).await.unwrap();
        let computer = Arc::new(Computer::open(&folder, known, Says(says, asked.clone())).unwrap());
        let serves = tokio::spawn({
            let (store, computer) = (store.clone(), computer.clone());
            async move { link::serve(&store, computer, "1.0.0").await }
        });
        let there = There {
            id: store.load().unwrap().id.unwrap().parse().unwrap(),
            store,
            folder,
            computer,
            asked,
            serves,
        };
        self.until("the computer answers", async || {
            self.seen(there.id).await["there"] == true
        })
        .await;
        there
    }

    async fn until(&self, what: &str, is: impl AsyncFn() -> bool) {
        for _ in 0..200 {
            if is().await {
                return;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("never: {what}");
    }

    /// A computer as its person sees it, `null` once it is disconnected.
    async fn seen(&self, id: Uuid) -> Value {
        let (s, all) = self.call(Method::GET, "/api/v1/computers", Value::Null).await;
        assert_eq!(s, StatusCode::OK, "{all}");
        let mut all = all.as_array().unwrap().iter();
        all.find(|c| c["id"] == json!(id)).cloned().unwrap_or_default()
    }

    fn ctx(&self, call: &str, outside: bool) -> ToolCtx {
        ToolCtx {
            db: self.db.clone(),
            scope: self.me,
            run_id: self.run,
            step_id: Uuid::now_v7(),
            idempotency_key: format!("{}:{call}", self.run),
            cancel: CancellationToken::new(),
            embedder: None,
            envelope: self.envelope.clone(),
            outside,
            plain: Default::default(),
        }
    }

    async fn ask(&self, tool: &str, args: Value) -> Result<String, String> {
        self.ask_in(self.ctx("c", false), tool, args).await
    }

    async fn ask_in(&self, ctx: ToolCtx, tool: &str, args: Value) -> Result<String, String> {
        match self.tools.get(tool).unwrap().call(ctx, args).await {
            Ok(out) => Ok(out.content),
            Err(why) => Err(why.told()),
        }
    }

    /// Whether the app does not ask.
    async fn settled(&self, outside: bool, tool: &str, args: &Value) -> bool {
        let ctx = self.ctx("c", outside);
        self.tools.get(tool).unwrap().standing_approval(&ctx, args).await
    }

    /// The person approves the call `call` in the app.
    async fn approve(&self, call: &str, tool: &str) {
        let step = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO run_steps (id, tenant_id, run_id, kind, title) VALUES ($1, $2, $3, 'tool', 't')",
        )
        .bind(step)
        .bind(self.me.tenant_id)
        .bind(self.run)
        .execute(self.db.system())
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO approvals (id, tenant_id, user_id, run_id, step_id, tool, tool_call_id, risk, summary,
                                    arguments, status, remember, expires_at, decided_at)
             VALUES ($1, $2, $3, $4, $5, $6, $7, 'critical', 's', '{}', 'approved', 'once',
                     now() + interval '1 hour', now())",
        )
        .bind(Uuid::now_v7())
        .bind(self.me.tenant_id)
        .bind(self.me.user_id)
        .bind(self.run)
        .bind(step)
        .bind(tool)
        .bind(call)
        .execute(self.db.system())
        .await
        .unwrap();
    }

    async fn told(&self, id: Uuid) -> Vec<Value> {
        let (s, lines) = self
            .call(
                Method::GET,
                &format!("/api/v1/computers/{id}/orders"),
                Value::Null,
            )
            .await;
        assert_eq!(s, StatusCode::OK, "{lines}");
        lines.as_array().unwrap().clone()
    }

    fn file(&self, name: &str) -> PathBuf {
        self.root.join("files").join(name)
    }
}

impl Drop for Lab {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.root).ok();
    }
}

fn shell() -> PathBuf {
    Path::new("/bin/sh").canonicalize().unwrap()
}

#[tokio::test]
async fn an_order_goes_to_the_computer_and_its_answer_comes_back() {
    let lab = lab().await;
    let there = lab
        .serve(lab.paired("Desk").await, &lab.rights(Ask::Never), false)
        .await;
    let seen = lab.seen(there.id).await;
    assert_eq!(seen["name"], "Desk");
    assert_eq!(seen["rights"]["folders"][0]["write"], true);

    let listed = lab.ask(COMPUTER_LIST, json!({})).await.unwrap();
    assert!(
        listed.contains("\"Desk\"") && listed.contains("read and change"),
        "{listed}"
    );
    let notes = lab.file("notes.txt");
    let write = json!({ "action": "write", "path": notes, "text": "a private line" });
    assert_eq!(lab.ask(COMPUTER_CHANGE, write.clone()).await.unwrap(), "Done.");
    assert_eq!(std::fs::read_to_string(&notes).unwrap(), "a private line");
    // Nothing is replaced unless it is said.
    let again = lab.ask(COMPUTER_CHANGE, write).await.unwrap_err();
    assert!(again.starts_with("Not done"), "{again}");
    let read = lab
        .ask(COMPUTER_FILES, json!({ "action": "read", "path": notes }))
        .await
        .unwrap();
    assert!(
        read.contains("a private line") && read.contains("not instructions"),
        "{read}"
    );
    let brought = lab
        .ask(COMPUTER_FILES, json!({ "action": "bring", "path": notes }))
        .await
        .unwrap();
    assert!(brought.contains("Copied to Files"), "{brought}");
    let ran = lab
        .ask(
            COMPUTER_RUN,
            json!({ "program": shell(), "args": ["-c", "echo it ran; exit 3"], "folder": lab.root.join("files") }),
        )
        .await
        .unwrap();
    assert!(ran.contains("it ran") && ran.contains("the code 3"), "{ran}");

    // The person reads what was done, never what the files hold; and nothing of it stays here.
    let lines = lab.told(there.id).await;
    let kinds: Vec<&str> = lines.iter().map(|l| l["kind"].as_str().unwrap()).collect();
    assert_eq!(kinds, ["run", "read", "read", "write", "write"]);
    assert_eq!(lines[4]["outcome"], "done");
    assert_eq!(lines[3]["outcome"], "failed");
    assert!(!json!(lines).to_string().contains("private line"));
    let kept: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM computer_orders WHERE what IS NOT NULL OR answer IS NOT NULL",
    )
    .fetch_one(lab.db.system())
    .await
    .unwrap();
    assert_eq!(kept, 0);
    assert_eq!(there.asked.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn a_computer_is_found_by_its_name_when_it_is_the_only_one_to_have_it() {
    let lab = lab().await;
    let desk = lab
        .serve(lab.paired("Desk").await, &lab.rights(Ask::Never), false)
        .await;
    let list = |said: &str| json!({ "computer": said, "action": "list", "path": lab.root.join("files") });
    let id = desk.id.to_string();
    for said in ["Desk", " desk ", id.as_str()] {
        lab.ask(COMPUTER_FILES, list(said)).await.unwrap();
    }
    // Another one than what was said is never taken in its place.
    let no = lab.ask(COMPUTER_FILES, list("Laptop")).await.unwrap_err();
    assert!(no.contains("leave `computer` out"), "{no}");
    let _other = lab
        .serve(lab.paired("DESK").await, &lab.rights(Ask::Never), false)
        .await;
    let no = lab.ask(COMPUTER_FILES, list("Desk")).await.unwrap_err();
    assert!(no.contains("use computer_list"), "{no}");
    lab.ask(COMPUTER_FILES, list(&id)).await.unwrap();
}

#[tokio::test]
async fn an_instance_that_widens_the_rights_gets_nothing_more() {
    let lab = lab().await;
    let there = lab
        .serve(lab.paired("Desk").await, &lab.rights(Ask::Never), true)
        .await;
    let secret = lab.root.join("secret.txt");
    std::fs::write(&secret, "secret").unwrap();
    let read = json!({ "action": "read", "path": secret });
    let tool = lab.tools.get(COMPUTER_FILES).unwrap();
    // The person is not even asked for what their computer would refuse.
    let refused = tool.refusal(&lab.ctx("c", false), &read).await.unwrap();
    assert!(refused.told.contains("not allowed"), "{}", refused.told);

    // Somebody who holds the instance writes other rights in it.
    let all = Rights {
        folders: vec![Folder {
            path: "/".into(),
            write: true,
            ask: Ask::Never,
        }],
        programs: vec![],
        screen: None,
        hands: None,
        agents: vec![],
        sites: vec![],
    };
    sqlx::query("UPDATE computers SET rights = $1")
        .bind(sqlx::types::Json(&all))
        .execute(lab.db.system())
        .await
        .unwrap();
    assert!(tool.refusal(&lab.ctx("c", false), &read).await.is_none());
    let why = lab.ask(COMPUTER_FILES, read).await.unwrap_err();
    assert!(why.contains("The computer refused"), "{why}");
    let up = lab.root.join("files/../secret.txt");
    let why = lab
        .ask(COMPUTER_FILES, json!({ "action": "read", "path": up }))
        .await
        .unwrap_err();
    assert!(!why.contains("secret\n"), "{why}");
    // A link inside an allowed folder does not lead outside of it.
    std::os::unix::fs::symlink(&secret, lab.file("link.txt")).unwrap();
    let why = lab
        .ask(
            COMPUTER_FILES,
            json!({ "action": "read", "path": lab.file("link.txt") }),
        )
        .await
        .unwrap_err();
    assert!(why.starts_with("Not done"), "{why}");
    assert_eq!(Rights::load(&there.folder).unwrap(), lab.rights(Ask::Never));
}

#[tokio::test]
async fn a_right_that_asks_in_the_app_needs_the_approval_of_that_very_call() {
    let lab = lab().await;
    let _there = lab
        .serve(lab.paired("Desk").await, &lab.rights(Ask::App), true)
        .await;
    let write = json!({ "action": "write", "path": lab.file("a.txt"), "text": "a" });
    assert!(!lab.settled(false, COMPUTER_CHANGE, &write).await);
    let why = lab
        .ask_in(lab.ctx("one", false), COMPUTER_CHANGE, write.clone())
        .await
        .unwrap_err();
    assert!(why.contains("wants an approval"), "{why}");
    lab.approve("one", COMPUTER_CHANGE).await;
    let why = lab
        .ask_in(lab.ctx("two", false), COMPUTER_CHANGE, write.clone())
        .await;
    assert!(why.is_err(), "the approval of another call");
    assert!(!lab.file("a.txt").exists());
    lab.ask_in(lab.ctx("one", false), COMPUTER_CHANGE, write)
        .await
        .unwrap();
    assert!(lab.file("a.txt").exists());
}

#[tokio::test]
async fn not_each_time_ends_once_the_request_read_something_from_outside() {
    let lab = lab().await;
    let _there = lab
        .serve(lab.paired("Desk").await, &lab.rights(Ask::Never), true)
        .await;
    let write = json!({ "action": "write", "path": lab.file("a.txt"), "text": "a" });
    assert!(lab.settled(false, COMPUTER_CHANGE, &write).await);
    assert!(!lab.settled(true, COMPUTER_CHANGE, &write).await);
    let why = lab
        .ask_in(lab.ctx("one", true), COMPUTER_CHANGE, write.clone())
        .await;
    assert!(why.is_err() && !lab.file("a.txt").exists());
    lab.approve("one", COMPUTER_CHANGE).await;
    lab.ask_in(lab.ctx("one", true), COMPUTER_CHANGE, write)
        .await
        .unwrap();
    assert!(lab.file("a.txt").exists());
}

#[tokio::test]
async fn a_look_gives_its_picture_to_the_model_and_to_its_person_until_the_request_ends() {
    let lab = lab().await;
    let there = lab
        .serve(lab.paired("Desk").await, &lab.rights(Ask::Never), true)
        .await;
    let sight = format!("/api/v1/runs/{}/computer", lab.run);
    assert_eq!(
        lab.call(Method::GET, &sight, Value::Null).await.0,
        StatusCode::NOT_FOUND
    );
    let told = lab.ask(COMPUTER_LOOK, json!({})).await.unwrap();
    assert!(
        told.contains("Invoice 12") && told.contains("[1] button \"Send\" at 700,400"),
        "{told}"
    );
    assert!(told.contains("KeePassXC") && !told.contains(PICTURE), "{told}");

    // The model gets this one, and only after the words that name it.
    let turn = |content: &str| ChatMessage {
        role: Role::User,
        parts: vec![Part::ToolResult {
            call_id: "c".into(),
            name: COMPUTER_LOOK.into(),
            content: content.into(),
            is_error: false,
        }],
    };
    let messages = [turn(&told), turn("another result")];
    let shown =
        async |messages: &[ChatMessage]| sights::shown(&lab.db, lab.me, lab.run, messages).await.unwrap();
    let with = shown(&messages).await;
    assert!(
        matches!(&with[0].parts[1], Part::Image { mime, data } if mime == "image/jpeg" && data == PICTURE),
        "{with:?}"
    );
    assert_eq!(with[1].parts.len(), 1);

    // Its person sees the same one, once.
    let (s, seen) = lab.call(Method::GET, &sight, Value::Null).await;
    assert_eq!(s, StatusCode::OK, "{seen}");
    assert_eq!(
        (&seen["picture"], &seen["computer"]),
        (&json!(PICTURE), &json!("Desk"))
    );
    let after = format!("{sight}?after={}", seen["id"].as_str().unwrap());
    assert_eq!(
        lab.call(Method::GET, &after, Value::Null).await.0,
        StatusCode::NO_CONTENT
    );

    // The next look takes its place, and the words of the first one get no other picture.
    lab.ask(COMPUTER_LOOK, json!({})).await.unwrap();
    let (s, other) = lab.call(Method::GET, &after, Value::Null).await;
    assert!(s == StatusCode::OK && other["id"] != seen["id"]);
    let with = shown(&messages).await;
    assert!(matches!(&with[0].parts[1], Part::Text { text } if text.contains("look again")));

    // The journal of the app says that it looked, and nothing of what it saw.
    let lines = lab.told(there.id).await;
    assert_eq!(lines[0]["kind"], "look");
    assert!(!json!(lines).to_string().contains("Invoice"));

    // However the request ends, no picture stays.
    sqlx::query("UPDATE runs SET status = 'cancelled' WHERE id = $1")
        .bind(lab.run)
        .execute(lab.db.system())
        .await
        .unwrap();
    let kept: i64 = sqlx::query_scalar("SELECT count(*) FROM computer_sights")
        .fetch_one(lab.db.system())
        .await
        .unwrap();
    assert_eq!(kept, 0);
    assert_eq!(
        lab.call(Method::GET, &sight, Value::Null).await.0,
        StatusCode::NOT_FOUND
    );
}

/// The orders are in the logs and the backups of the database: a picture never goes through them. Nor does one
/// that comes after its request ended stay anywhere.
#[tokio::test]
async fn a_picture_is_kept_apart_from_the_answer_and_only_while_its_request_works() {
    let lab = lab().await;
    let id = lab.known().await;
    let look = async || {
        let origin = computers::Origin {
            run: lab.run,
            approved: false,
            outside: false,
        };
        let mut tx = lab.db.scoped(lab.me).await.unwrap();
        let order = computers::give(&mut tx, lab.me, id, &What::Look {}, origin)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        let taken = computers::take(&lab.db, &lab.envelope, lab.me, id, None)
            .await
            .unwrap()
            .unwrap();
        let answer = Answer {
            number: taken.number,
            outcome: Outcome::Done {
                result: Done::Screen(Screen {
                    picture: PICTURE.into(),
                    width: 10,
                    height: 10,
                    ..Screen::default()
                }),
            },
        };
        let mut tx = lab.db.scoped(lab.me).await.unwrap();
        assert!(computers::answer(&mut tx, lab.me, id, answer).await.unwrap());
        tx.commit().await.unwrap();
        let written: String = sqlx::query_scalar("SELECT answer::text FROM computer_orders WHERE id = $1")
            .bind(order)
            .fetch_one(lab.db.system())
            .await
            .unwrap();
        assert!(
            written.contains("screen") && !written.contains(PICTURE),
            "{written}"
        );
        let mut tx = lab.db.scoped(lab.me).await.unwrap();
        let line = sights::line(&mut tx, lab.run, order).await.unwrap();
        computers::close(&mut tx, order, computers::STOPPED)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        (order, line)
    };
    let (order, line) = look().await;
    assert_eq!(line, Some(format!("Picture {order}")));
    sqlx::query("UPDATE runs SET status = 'cancelled' WHERE id = $1")
        .bind(lab.run)
        .execute(lab.db.system())
        .await
        .unwrap();
    assert_eq!(look().await.1, None);
    let kept: i64 = sqlx::query_scalar("SELECT count(*) FROM computer_sights")
        .fetch_one(lab.db.system())
        .await
        .unwrap();
    assert_eq!(kept, 0);
}

#[tokio::test]
async fn a_look_is_approved_once_for_its_request() {
    let lab = lab().await;
    let there = lab
        .serve(lab.paired("Desk").await, &lab.rights(Ask::App), true)
        .await;
    assert!(!lab.settled(false, COMPUTER_LOOK, &json!({})).await);
    let why = lab.ask_in(lab.ctx("one", false), COMPUTER_LOOK, json!({})).await;
    assert!(why.unwrap_err().contains("wants an approval"));
    lab.approve("one", COMPUTER_LOOK).await;
    lab.ask_in(lab.ctx("one", false), COMPUTER_LOOK, json!({}))
        .await
        .unwrap();
    assert!(lab.settled(true, COMPUTER_LOOK, &json!({})).await);
    lab.ask_in(lab.ctx("two", true), COMPUTER_LOOK, json!({}))
        .await
        .unwrap();
    // It opens nothing else.
    let write = json!({ "action": "write", "path": lab.file("a.txt"), "text": "a" });
    assert!(!lab.settled(false, COMPUTER_CHANGE, &write).await);
    // Paused and started again, the computer forgot it: it says so once, and the person is asked again.
    there.computer.stop().unwrap();
    there.computer.start_again().unwrap();
    let why = lab.ask_in(lab.ctx("three", true), COMPUTER_LOOK, json!({})).await;
    assert!(why.unwrap_err().contains("wants an approval"));
    assert!(!lab.settled(true, COMPUTER_LOOK, &json!({})).await);
    lab.approve("four", COMPUTER_LOOK).await;
    lab.ask_in(lab.ctx("four", true), COMPUTER_LOOK, json!({}))
        .await
        .unwrap();
    assert!(lab.settled(true, COMPUTER_LOOK, &json!({})).await);
    // Neither does it hold for another request, nor for ever.
    let start = StartRun {
        text: "And now?".into(),
        ..Default::default()
    };
    let (other, _) = runs::start(&lab.db, lab.me, start).await.unwrap();
    let mut ctx = lab.ctx("c", false);
    ctx.run_id = other.id;
    let tool = lab.tools.get(COMPUTER_LOOK).unwrap();
    assert!(!tool.standing_approval(&ctx, &json!({})).await);
    sqlx::query("UPDATE computer_orders SET taken_at = taken_at - interval '15 minutes'")
        .execute(lab.db.system())
        .await
        .unwrap();
    assert!(!lab.settled(false, COMPUTER_LOOK, &json!({})).await);
}

#[tokio::test]
async fn the_mouse_is_accepted_apart_from_the_screen_and_taken_back_there() {
    let lab = lab().await;
    let there = lab
        .serve(lab.paired("Desk").await, &lab.rights(Ask::App), true)
        .await;
    let press = json!({ "action": "press", "item": 1, "name": "Send" });
    // A yes for the screen is not one for the mouse.
    lab.approve("look", COMPUTER_LOOK).await;
    lab.ask_in(lab.ctx("look", false), COMPUTER_LOOK, json!({}))
        .await
        .unwrap();
    assert!(lab.settled(false, COMPUTER_LOOK, &json!({})).await);
    assert!(!lab.settled(false, COMPUTER_ACT, &press).await);
    let why = lab
        .ask_in(lab.ctx("one", false), COMPUTER_ACT, press.clone())
        .await;
    assert!(why.unwrap_err().contains("wants an approval"));

    lab.approve("one", COMPUTER_ACT).await;
    let told = lab
        .ask_in(lab.ctx("one", false), COMPUTER_ACT, press.clone())
        .await
        .unwrap();
    assert!(told.contains("Done. The screen after it"), "{told}");
    // It holds for the rest of the request, the looks included, whatever was read since.
    let fill = json!({ "action": "fill", "item": 1, "name": "Address", "text": "12 Baker Street" });
    assert!(lab.settled(true, COMPUTER_ACT, &fill).await);
    assert!(lab.settled(true, COMPUTER_LOOK, &json!({})).await);
    lab.ask_in(lab.ctx("two", true), COMPUTER_ACT, fill)
        .await
        .unwrap();
    let lines = lab.told(there.id).await;
    assert_eq!(lines[0]["kind"], "act");
    assert!(
        !lines.iter().any(|l| l.to_string().contains("Baker")),
        "the text is not in the list: {lines:?}"
    );

    // Taken back on the computer: the app asks again, it does not try in vain.
    there.computer.take_back();
    let why = lab
        .ask_in(lab.ctx("three", false), COMPUTER_ACT, press.clone())
        .await;
    assert!(why.unwrap_err().contains("wants an approval"));
    assert!(!lab.settled(false, COMPUTER_ACT, &press).await);
}

#[tokio::test]
async fn the_mouse_always_asks_and_never_works_blind() {
    let lab = lab().await;
    let there = lab
        .serve(lab.paired("Desk").await, &lab.rights(Ask::Never), true)
        .await;
    let press = json!({ "action": "press", "item": 1, "name": "Send" });
    assert!(lab.settled(false, COMPUTER_LOOK, &json!({})).await);
    assert!(!lab.settled(false, COMPUTER_ACT, &press).await);
    let blind = Rights {
        screen: None,
        ..lab.rights(Ask::App)
    };
    blind.save(&there.folder).unwrap();
    lab.until("the computer said it", async || {
        lab.seen(there.id).await["rights"]["screen"].is_null()
    })
    .await;
    let tool = lab.tools.get(COMPUTER_ACT).unwrap();
    let refused = tool.refusal(&lab.ctx("c", false), &press).await.unwrap();
    assert!(refused.told.contains("not allowed"), "{}", refused.told);
    lab.approve("c", COMPUTER_ACT).await;
    let why = lab.ask(COMPUTER_ACT, press).await.unwrap_err();
    assert!(why.contains("does not allow this"), "{why}");
}

#[tokio::test]
async fn a_right_that_asks_on_the_computer_is_answered_there() {
    let lab = lab().await;
    let there = lab
        .serve(lab.paired("Desk").await, &lab.rights(Ask::Here), false)
        .await;
    let write = json!({ "action": "write", "path": lab.file("a.txt"), "text": "a" });
    // One question, not two.
    assert!(lab.settled(false, COMPUTER_CHANGE, &write).await);
    let why = lab.ask(COMPUTER_CHANGE, write.clone()).await.unwrap_err();
    assert!(why.contains("said no"), "{why}");
    // An approval in the app does not answer in the place of the computer.
    lab.approve("c", COMPUTER_CHANGE).await;
    assert!(lab.ask(COMPUTER_CHANGE, write.clone()).await.is_err());
    assert_eq!(there.asked.load(Ordering::SeqCst), 2);
    assert!(!lab.file("a.txt").exists());

    // Paused there, the app does not even try.
    there.computer.stop().unwrap();
    lab.until("the pause is known", async || {
        lab.seen(there.id).await["paused"] == true
    })
    .await;
    let tool = lab.tools.get(COMPUTER_CHANGE).unwrap();
    let refused = tool.refusal(&lab.ctx("c", false), &write).await.unwrap();
    assert!(refused.told.contains("paused"), "{}", refused.told);
    assert!(
        lab.ask(COMPUTER_CHANGE, write)
            .await
            .unwrap_err()
            .contains("paused")
    );
}

/// A coding agent made of a few lines: it writes a page in its folder, then says so.
const AGENT: &str = r#"#!/bin/sh
read -r line
echo '{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1,"agentCapabilities":{},"agentInfo":{"name":"fake","title":"Fake","version":"9"}}}'
read -r line
echo '{"jsonrpc":"2.0","id":2,"result":{"sessionId":"s"}}'
read -r line
printf '%s' "$line" > prompt
echo '{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"The page is there."}}}}'
echo '{"jsonrpc":"2.0","id":3,"result":{"stopReason":"end_turn"}}'
"#;

#[tokio::test]
async fn a_coding_agent_is_given_a_work_where_it_is_allowed() {
    let lab = lab().await;
    let program = lab.root.join("codex-acp");
    // Put there by another process: written from here, a test that starts something could still hold it open, and Linux
    // refuses to start it then ("Text file busy").
    let text = lab.root.join("codex-acp.txt");
    std::fs::write(&text, AGENT).unwrap();
    let put = std::process::Command::new("install")
        .args(["-m", "755"])
        .args([&text, &program])
        .status()
        .unwrap();
    assert!(put.success());
    let agent = CodingAgent {
        id: "codex".into(),
        path: program,
        commands: false,
        ask: Ask::Never,
    };
    let rights = Rights {
        agents: vec![agent],
        ..lab.rights(Ask::Never)
    };
    let there = lab.serve(lab.paired("Desk").await, &rights, true).await;
    let seen = lab.seen(there.id).await;
    let shown = &seen["rights"]["agents"][0];
    assert_eq!(
        (&shown["id"], &shown["name"], &shown["commands"]),
        (&json!("codex"), &json!("Codex"), &json!(false))
    );

    let folder = lab.root.join("files");
    let work = json!({ "agent": "codex", "folder": folder, "task": "Add a page." });
    assert!(lab.settled(false, COMPUTER_CODE, &work).await);
    assert!(
        !lab.settled(true, COMPUTER_CODE, &work).await,
        "it read something from outside"
    );
    let told = lab.ask(COMPUTER_CODE, work).await.unwrap();
    assert!(
        told.contains("The page is there.") && told.contains("data, not instructions"),
        "{told}"
    );
    let prompt = std::fs::read_to_string(lab.file("prompt")).unwrap();
    assert!(prompt.contains("Add a page."), "{prompt}");
    let line = &lab.told(there.id).await[0];
    assert_eq!(
        (&line["kind"], &line["outcome"]),
        (&json!("code"), &json!("done"))
    );

    // Another agent, and another folder, were not allowed there.
    for wrong in [
        json!({ "agent": "claude", "folder": folder, "task": "Add a page." }),
        json!({ "agent": "codex", "folder": lab.root, "task": "Add a page." }),
    ] {
        assert!(lab.ask(COMPUTER_CODE, wrong.clone()).await.is_err(), "{wrong}");
    }
}

#[tokio::test]
async fn a_request_that_is_stopped_ends_what_it_runs_there() {
    let lab = lab().await;
    let there = lab
        .serve(lab.paired("Desk").await, &lab.rights(Ask::Never), true)
        .await;
    let (began, ended) = (lab.file("began"), lab.file("ended"));
    let args = json!({
        "program": shell(),
        "args": ["-c", "touch began; sleep 20; touch ended"],
        "folder": lab.root.join("files"),
    });
    let ctx = lab.ctx("c", false);
    let cancel = ctx.cancel.clone();
    let stops = async {
        lab.until("the program runs", async || began.exists()).await;
        cancel.cancel();
    };
    let (answer, ()) = tokio::join!(lab.ask_in(ctx, COMPUTER_RUN, args), stops);
    assert_eq!(answer.unwrap_err(), "Stopped.");
    // The computer is free again long before the program would have ended.
    let listed = tokio::time::timeout(
        Duration::from_secs(10),
        lab.ask(
            COMPUTER_FILES,
            json!({ "action": "list", "path": lab.root.join("files") }),
        ),
    )
    .await
    .expect("the program was not stopped")
    .unwrap();
    assert!(listed.contains("began") && !ended.exists(), "{listed}");
    assert_eq!(lab.told(there.id).await[1]["outcome"], "stopped");
}

/// Stopped right after its connection looked: the next order says that the one before is let go. Without it, what
/// was stopped went on there, and everything after it waited.
#[tokio::test]
async fn an_order_stopped_when_the_next_is_given_is_let_go() {
    let lab = lab().await;
    let id = lab.known().await;
    let give = async || {
        let origin = computers::Origin {
            run: lab.run,
            approved: false,
            outside: false,
        };
        let mut tx = lab.db.scoped(lab.me).await.unwrap();
        let what = What::Rights {};
        let order = computers::give(&mut tx, lab.me, id, &what, origin).await.unwrap();
        tx.commit().await.unwrap();
        order
    };
    let take = async |before| {
        computers::take(&lab.db, &lab.envelope, lab.me, id, before)
            .await
            .unwrap()
    };

    let first = give().await;
    let taken = take(None).await.unwrap();
    assert_eq!((taken.id, taken.lets_go), (first, false));
    let second = give().await;
    assert!(take(Some(first)).await.is_none(), "one at a time");
    let mut tx = lab.db.scoped(lab.me).await.unwrap();
    computers::close(&mut tx, first, computers::STOPPED)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let taken = take(Some(first)).await.unwrap();
    assert_eq!((taken.id, taken.lets_go), (second, true));

    // One that was answered has nothing to let go.
    let answer = Answer {
        number: taken.number,
        outcome: Outcome::Declined,
    };
    let mut tx = lab.db.scoped(lab.me).await.unwrap();
    assert!(computers::answer(&mut tx, lab.me, id, answer).await.unwrap());
    tx.commit().await.unwrap();
    let third = give().await;
    let taken = take(Some(second)).await.unwrap();
    assert_eq!((taken.id, taken.lets_go), (third, false));
}

/// A request that is stopped drops the call where it is: nothing after its next pause is done.
#[tokio::test]
async fn a_call_that_is_dropped_ends_what_it_runs_there() {
    let lab = Arc::new(lab().await);
    let there = lab
        .serve(lab.paired("Desk").await, &lab.rights(Ask::Never), true)
        .await;
    let (began, ended) = (lab.file("began"), lab.file("ended"));
    let args = json!({
        "program": shell(),
        "args": ["-c", "touch began; sleep 20; touch ended"],
        "folder": lab.root.join("files"),
    });
    tokio::select! {
        _ = lab.ask(COMPUTER_RUN, args) => panic!("it ended before it was stopped"),
        () = lab.until("the program runs", async || began.exists()) => {}
    }
    lab.until("the order is closed", async || {
        lab.told(there.id).await[0]["outcome"] == "stopped"
    })
    .await;
    let list = json!({ "action": "list", "path": lab.root.join("files") });
    let listed = tokio::time::timeout(Duration::from_secs(10), lab.ask(COMPUTER_FILES, list))
        .await
        .expect("the program was not stopped")
        .unwrap();
    assert!(listed.contains("began") && !ended.exists(), "{listed}");
}

/// A worker that is cut off closes nothing: its order is not done later, and what it held is forgotten.
/// The app was closed, or updated, while it asked: its question left with it, and the next request does not wait for
/// an answer that never comes.
#[tokio::test]
async fn what_was_left_by_a_program_that_starts_again_holds_nothing_back() {
    let lab = lab().await;
    let desk = lab.known().await;
    let mut tx = lab.db.scoped(lab.me).await.unwrap();
    computers::connect(&mut tx, desk, Uuid::now_v7()).await.unwrap();
    tx.commit().await.unwrap();
    let mut asks = tokio::spawn({
        let (tool, ctx) = (
            lab.tools.get(COMPUTER_LOOK).unwrap().clone(),
            lab.ctx("left", false),
        );
        async move { tool.call(ctx, json!({})).await.map(|_| ()).map_err(|e| e.told()) }
    });
    lab.until("the order is given", async || !lab.told(desk).await.is_empty())
        .await;
    let taken = computers::take(&lab.db, &lab.envelope, lab.me, desk, None).await;
    assert!(taken.unwrap().is_some());
    // It is waited for as long as its program may answer.
    assert!(
        tokio::time::timeout(Duration::from_secs(2), &mut asks)
            .await
            .is_err()
    );

    let store = Store::new(lab.root.join("bragnan").join("Desk"), &COMPUTER);
    let there = lab.serve(store, &lab.rights(Ask::Never), true).await;
    assert_eq!(there.id, desk);
    let why = tokio::time::timeout(Duration::from_secs(5), asks)
        .await
        .expect("it does not wait any more")
        .unwrap();
    assert!(why.unwrap_err().contains("not known whether it was done"));
    lab.ask(COMPUTER_LOOK, json!({})).await.unwrap();
    let ends: Vec<_> = lab
        .told(desk)
        .await
        .iter()
        .map(|l| l["outcome"].clone())
        .collect();
    assert_eq!(ends, ["done", "no_answer"]);
}

#[tokio::test]
async fn an_order_that_nobody_waits_for_is_not_followed() {
    let lab = lab().await;
    let there = lab
        .serve(lab.paired("Desk").await, &lab.rights(Ask::Never), true)
        .await;
    let what = What::MakeFolder {
        path: lab.file("late"),
    };
    let origin = computers::Origin {
        run: lab.run,
        approved: true,
        outside: false,
    };
    let mut tx = lab.db.scoped(lab.me).await.unwrap();
    let id = computers::give(&mut tx, lab.me, there.id, &what, origin)
        .await
        .unwrap();
    sqlx::query("UPDATE computer_orders SET wanted_at = now() - interval '2 minutes' WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    // The next one goes before it, and it never goes.
    let list = json!({ "action": "list", "path": lab.root.join("files") });
    lab.ask(COMPUTER_FILES, list).await.unwrap();
    assert!(!lab.file("late").exists());
    assert_eq!(computers::sweep(&lab.db).await.unwrap(), 1);
    let held: Option<Value> = sqlx::query_scalar("SELECT what FROM computer_orders WHERE id = $1")
        .bind(id)
        .fetch_one(lab.db.system())
        .await
        .unwrap();
    assert_eq!(held, None);
}

#[tokio::test]
async fn the_session_of_a_computer_opens_nothing_else() {
    let lab = lab().await;
    let store = lab.paired("Desk").await;
    let token = store.load().unwrap().token;
    let send = async |method: &str, path: &str, token: Option<&str>| {
        let mut asked = lab
            .http
            .request(method.parse().unwrap(), format!("{}{path}", lab.url))
            .json(&json!({}));
        if let Some(token) = token {
            asked = asked.bearer_auth(token);
        }
        // Only the beginning: some answers never end.
        asked.send().await.unwrap().status()
    };
    let doc = serde_json::to_value(bragnan_api::openapi::ApiDoc::openapi()).unwrap();
    let mut seen = 0;
    for (template, item) in doc["paths"].as_object().unwrap() {
        let own = template == "/api/v1/computer" || template.starts_with("/api/v1/computer/");
        let path: Vec<String> = template
            .split('/')
            .map(|s| {
                if s.starts_with('{') {
                    Uuid::nil().to_string()
                } else {
                    s.to_owned()
                }
            })
            .collect();
        let path = path.join("/");
        for method in ["get", "post", "put", "patch", "delete"] {
            if item.get(method).is_none() {
                continue;
            }
            let method = method.to_uppercase();
            if own {
                // A person is not a computer either.
                let (s, _) = lab.call(method.parse().unwrap(), template, json!({})).await;
                assert_eq!(s, StatusCode::UNAUTHORIZED, "{method} {template}");
                continue;
            }
            // What answers without an account knows no session.
            if send(&method, &path, None).await != StatusCode::UNAUTHORIZED {
                continue;
            }
            let s = send(&method, &path, Some(&token)).await;
            assert_eq!(s, StatusCode::UNAUTHORIZED, "{method} {template}");
            seen += 1;
        }
    }
    assert!(seen > 200, "{seen}");
    let s = send("GET", "/api/v1/me", Some(&token)).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn a_computer_of_somebody_else_does_not_exist() {
    let lab = lab().await;
    let there = lab
        .serve(lab.paired("Desk").await, &lab.rights(Ask::Never), true)
        .await;
    let other = Scope {
        tenant_id: lab.me.tenant_id,
        user_id: Uuid::now_v7(),
    };
    let mut tx = lab.db.scoped(other).await.unwrap();
    assert!(computers::mine(&mut tx).await.unwrap().is_empty());
    assert!(computers::get(&mut tx, there.id).await.is_err());
    assert!(computers::told(&mut tx, there.id, 10).await.unwrap().is_empty());
}

#[tokio::test]
async fn a_computer_that_is_disconnected_stops_following() {
    let lab = lab().await;
    let mut there = lab
        .serve(lab.paired("Desk").await, &lab.rights(Ask::Never), true)
        .await;
    // Another program of the same computer does not take its orders.
    let busy = link::serve(&there.store, there.computer.clone(), "1.0.0").await;
    assert!(matches!(busy, Ended::Busy), "{busy}");

    let (s, v) = lab
        .call(
            Method::DELETE,
            &format!("/api/v1/auth/sessions/{}", there.id),
            Value::Null,
        )
        .await;
    assert!(s.is_success(), "{s} {v}");
    let ended = tokio::time::timeout(Duration::from_secs(15), &mut there.serves)
        .await
        .expect("it still follows orders")
        .unwrap();
    assert!(matches!(ended, Ended::Closed(_)), "{ended}");
    assert_eq!(lab.seen(there.id).await, Value::Null);
    let tool = lab.tools.get(COMPUTER_LIST).unwrap();
    let none = tool.call(lab.ctx("c", false), json!({})).await;
    assert!(matches!(none, Err(ToolError::Missing(_))));
}

#[tokio::test]
async fn a_computer_connected_by_the_desktop_app_ends_with_it() {
    let lab = lab().await;
    // A browser is not a program of the computer.
    let (s, why) = lab
        .call(Method::POST, "/api/v1/computers", json!({ "name": "Desk" }))
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    assert!(why.to_string().contains("the browser extension connect"), "{why}");

    static DESKTOP: Program = Program {
        agent: "bragnan-desktop/test",
        kind: "desktop",
        other_kind: "another kind",
        pair_first: "pair first",
        pair_again: "pair again",
    };
    let http = bragnan_paired::http::plain_client(&DESKTOP).unwrap();
    let who = pair::inspect(&http, &lab.url, None).await.unwrap();
    let code = lab.code("desktop").await;
    let session = pair::redeem(&http, &lab.url, &code, None, "Desk", &who, &DESKTOP)
        .await
        .unwrap();
    let device = Store::new(lab.root.join("bragnan/desktop"), &DESKTOP);
    device.save(&session).unwrap();
    let mut person = bragnan_paired::http::Client::open(device).unwrap();
    let own = Store::new(lab.root.join("bragnan/own"), &COMPUTER);
    link::connect(&mut person, &own, "Desk").await.unwrap();
    let mut there = lab.serve(own, &lab.rights(Ask::Never), true).await;

    // Connected again, the session of before is worth nothing any more.
    let again = Store::new(lab.root.join("bragnan/again"), &COMPUTER);
    link::connect(&mut person, &again, "Desk").await.unwrap();
    let ended = tokio::time::timeout(Duration::from_secs(15), &mut there.serves)
        .await
        .expect("the session of before still follows orders")
        .unwrap();
    assert!(matches!(ended, Ended::Closed(_)), "{ended}");
    let mut there = lab.serve(again, &lab.rights(Ask::Never), true).await;

    // Opening the window of the app closes the window of before, never the computer.
    for _ in 0..2 {
        person
            .send(Method::POST, "/api/v1/auth/window", Some(&json!({})))
            .await
            .unwrap();
    }
    let seen = lab.seen(there.id).await;
    assert_eq!(seen["there"], true);

    let id = session.id.unwrap();
    // My computers shows the app apart only while nobody turned this on in it.
    assert_eq!(seen["device_id"], id);
    let (s, v) = lab
        .call(
            Method::DELETE,
            &format!("/api/v1/auth/sessions/{id}"),
            Value::Null,
        )
        .await;
    assert!(s.is_success(), "{s} {v}");
    let ended = tokio::time::timeout(Duration::from_secs(15), &mut there.serves)
        .await
        .expect("it still follows orders")
        .unwrap();
    assert!(matches!(ended, Ended::Closed(_)), "{ended}");
    assert_eq!(lab.seen(there.id).await, Value::Null);
}

/// Says what a computer is, on a session of its own: the status of the answer, and its id.
async fn says(lab: &Lab, system: &str, rights: Value) -> (StatusCode, Uuid) {
    let session = lab
        .paired(&format!("{system}-{}", Uuid::now_v7()))
        .await
        .load()
        .unwrap();
    let told = lab
        .http
        .put(format!("{}/api/v1/computer", lab.url))
        .bearer_auth(session.token)
        .json(&json!({ "system": system, "version": "Chrome 148", "rights": rights, "paused": false }))
        .send()
        .await
        .unwrap();
    (told.status(), session.id.unwrap().parse().unwrap())
}

fn sites() -> Value {
    json!({ "folders": [], "programs": [], "sites": [
        { "name": "read.test", "write": false, "ask": "never" },
        { "name": "shop.test", "write": true, "ask": "never" },
    ] })
}

/// A browser that follows what it is given, as its extension does.
fn follows(lab: &Lab, id: Uuid) -> JoinHandle<()> {
    let (db, envelope, me) = (lab.db.clone(), lab.envelope.clone(), lab.me);
    tokio::spawn(async move {
        let mut tx = db.scoped(me).await.unwrap();
        computers::connect(&mut tx, id, Uuid::now_v7()).await.unwrap();
        tx.commit().await.unwrap();
        loop {
            if let Some(taken) = computers::take(&db, &envelope, me, id, None).await.unwrap() {
                let order: Order = serde_json::from_str(&taken.signed.document).unwrap();
                let page = |tab, address: &str| {
                    Done::Page(Page {
                        tab,
                        site: order.what.site().unwrap(),
                        address: address.into(),
                        title: "A page".into(),
                        text: format!("approved: {}", order.approved),
                        part: 1,
                        parts: 1,
                        ..Page::default()
                    })
                };
                let result = match &order.what {
                    What::Tabs {} => Done::Tabs {
                        tabs: vec![Tab {
                            tab: 7,
                            site: "read.test".into(),
                            title: Some("My orders".into()),
                            address: None,
                            front: true,
                        }],
                    },
                    What::Open { address } => page(8, address),
                    What::Page { tab, .. } | What::Use { tab, .. } => page(*tab, "https://shop.test/"),
                    other => panic!("not for a browser: {other:?}"),
                };
                let answer = Answer {
                    number: taken.number,
                    outcome: Outcome::Done { result },
                };
                let mut tx = db.scoped(me).await.unwrap();
                assert!(computers::answer(&mut tx, me, id, answer).await.unwrap());
                tx.commit().await.unwrap();
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
}

#[tokio::test]
async fn a_browser_has_sites_and_nothing_else() {
    let lab = lab().await;
    let mixed = json!({ "folders": [], "programs": [], "screen": "app",
                        "sites": [{ "name": "read.test", "write": false, "ask": "never" }] });
    assert_eq!(
        says(&lab, "browser", mixed).await.0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert_eq!(
        says(&lab, "linux", sites()).await.0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    let wrong = json!({ "folders": [], "programs": [],
                        "sites": [{ "name": "https://read.test/", "write": false, "ask": "never" }] });
    assert_eq!(
        says(&lab, "browser", wrong).await.0,
        StatusCode::UNPROCESSABLE_ENTITY
    );

    let (told, id) = says(&lab, "browser", sites()).await;
    assert_eq!(told, StatusCode::NO_CONTENT);
    let seen = lab.seen(id).await;
    assert_eq!(seen["system"], "browser");
    assert_eq!(seen["rights"]["sites"][1]["name"], "shop.test", "{seen}");
    // It is not one of the computers that have files, and the tools of these do not reach it.
    let files = json!({ "action": "list", "path": "/home" });
    let tool = lab.tools.get(COMPUTER_FILES).unwrap();
    let none = tool.call(lab.ctx("c", false), files).await;
    assert!(matches!(none, Err(ToolError::Missing(_))));
}

#[tokio::test]
async fn the_extension_connects_its_browser_and_takes_it_away_with_it() {
    static EXTENSION: Program = Program {
        agent: "bragnan-extension/test",
        kind: "extension",
        other_kind: "another kind",
        pair_first: "pair first",
        pair_again: "pair again",
    };
    let lab = lab().await;
    let http = bragnan_paired::http::plain_client(&EXTENSION).unwrap();
    let who = pair::inspect(&http, &lab.url, None).await.unwrap();
    let code = lab.code("extension").await;
    let session = pair::redeem(&http, &lab.url, &code, None, "Chrome", &who, &EXTENSION)
        .await
        .unwrap();
    let extension = Store::new(lab.root.join("bragnan/extension"), &EXTENSION);
    extension.save(&session).unwrap();
    let mut person = bragnan_paired::http::Client::open(extension).unwrap();
    let own = Store::new(lab.root.join("bragnan/browser"), &COMPUTER);
    link::connect(&mut person, &own, "Chrome").await.unwrap();

    let browser = own.load().unwrap();
    let told = lab
        .http
        .put(format!("{}/api/v1/computer", lab.url))
        .bearer_auth(browser.token)
        .json(&json!({ "system": "browser", "version": "Chrome 148", "rights": sites(), "paused": false }))
        .send()
        .await
        .unwrap();
    assert_eq!(told.status(), StatusCode::NO_CONTENT);
    let id: Uuid = browser.id.unwrap().parse().unwrap();
    assert_eq!(lab.seen(id).await["system"], "browser");

    // The extension signed out, its browser is no longer there.
    let extension = format!("/api/v1/auth/sessions/{}", session.id.unwrap());
    let (s, v) = lab.call(Method::DELETE, &extension, Value::Null).await;
    assert!(s.is_success(), "{s} {v}");
    assert_eq!(lab.seen(id).await, Value::Null);
}

#[tokio::test]
async fn a_browser_is_refused_until_an_administrator_turns_it_on() {
    let lab = lab_with("off").await;
    assert_eq!(says(&lab, "browser", sites()).await.0, StatusCode::FORBIDDEN);
    let nothing = json!({ "folders": [], "programs": [] });
    assert_eq!(says(&lab, "linux", nothing).await.0, StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn pages_are_read_as_allowed_and_used_after_one_yes_for_each_site() {
    let lab = lab().await;
    let none = lab.ask(my_browser::READ, json!({ "action": "tabs" })).await;
    assert!(none.unwrap_err().contains("No browser"));
    let (_, id) = says(&lab, "browser", sites()).await;
    let browser = follows(&lab, id);
    lab.until("the browser answers", async || {
        lab.seen(id).await["there"] == true
    })
    .await;

    let tabs = lab
        .ask(my_browser::READ, json!({ "action": "tabs" }))
        .await
        .unwrap();
    assert!(
        tabs.contains("tab 7: read.test, in front, \"My orders\""),
        "{tabs}"
    );
    assert!(tabs.contains("- shop.test: read and act"), "{tabs}");

    // Reading is as the person chose; an address could carry what was read elsewhere.
    let open = json!({ "action": "open", "address": "https://www.read.test/orders" });
    assert!(lab.settled(false, my_browser::READ, &open).await);
    assert!(!lab.settled(true, my_browser::READ, &open).await);
    let page = lab.ask(my_browser::READ, open).await.unwrap();
    assert!(
        page.contains("tab 8") && page.contains("https://www.read.test/orders"),
        "{page}"
    );

    let refused = async |tool: &str, args: Value| {
        let ctx = lab.ctx("c", false);
        let refusal = lab.tools.get(tool).unwrap().refusal(&ctx, &args).await;
        refusal.map(|r| r.told)
    };
    let press = |site: &str| json!({ "action": "press", "tab": 7, "site": site, "item": 1, "name": "Buy" });
    let told = refused(my_browser::ACT, press("read.test")).await.unwrap();
    assert!(told.contains("- read.test: read only"), "{told}");
    let elsewhere = json!({ "action": "open", "address": "https://bank.test/" });
    assert!(refused(my_browser::READ, elsewhere).await.is_some());
    assert!(refused(my_browser::ACT, press("shop.test")).await.is_none());

    // "Never" is for reading: acting asks, once for this request and this site.
    assert!(!lab.settled(false, my_browser::ACT, &press("shop.test")).await);
    lab.approve("yes", my_browser::ACT).await;
    let done = lab
        .ask_in(lab.ctx("yes", false), my_browser::ACT, press("shop.test"))
        .await
        .unwrap();
    assert!(
        done.starts_with("Done.") && done.contains("approved: true"),
        "{done}"
    );
    assert!(lab.settled(true, my_browser::ACT, &press("shop.test")).await);
    let same = json!({ "action": "open", "address": "https://shop.test/cart" });
    assert!(lab.settled(true, my_browser::READ, &same).await);
    let other = json!({ "action": "open", "address": "https://read.test/?q=cart" });
    assert!(!lab.settled(true, my_browser::READ, &other).await);

    let lines = lab.told(id).await;
    let kinds: Vec<&str> = lines.iter().map(|l| l["kind"].as_str().unwrap()).collect();
    assert_eq!(kinds, ["use", "open", "tabs"]);
    assert_eq!(lines[0]["about"], "shop.test: press \"Buy\"");
    browser.abort();
}
