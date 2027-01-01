#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Imports over SSH (ADR-0057) against a real SSH server: an in-process russh server on a local
//! port that speaks the whole protocol (key exchange, host key, public key authentication, exec)
//! and, like an `authorized_keys` line with a forced command, archives the OpenClaw fixture
//! folder only for the import's key and only for the expected command. For the assistant (ADR-0181) the key is held
//! to no command: the server then answers as one would.

mod common;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use bragnan_agent::approvals::{self, Remember};
use bragnan_agent::imports::better::State;
use bragnan_agent::imports::job::Asked;
use bragnan_agent::imports::remote::{self, Access, Folder, Freedom, NewRemote, Remote, Settings};
use bragnan_agent::imports::{self, AgentImport, Choice, Imports, Platform};
use bragnan_agent::runs::{self, StartRun};
use bragnan_agent::tools::{Registry, import_work, old_server};
use bragnan_core::config::Mode;
use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::testing::fresh_db;
use bragnan_db::{Db, Scope, sqlx};
use bragnan_files::{Limits, Stores};
use russh::keys::ssh_key::private::Ed25519Keypair;
use russh::keys::{HashAlg, PrivateKey};
use russh::server::{self as ssh, Auth, Msg, Server as _, Session, VerifiedPublicKey};
use russh::{Channel, ChannelId};
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/imports/openclaw")
}

/// The command of the line: the folder, without the assistant's own program and its older copies.
fn archives(command: &str, folder: &str) -> bool {
    command.starts_with("tar --exclude='node_modules' ") && command.ends_with(&format!(" -czf - {folder}"))
}

/// `tar -czf - .openclaw` of the fixture, with a link as a live home folder has.
fn folder_targz() -> Vec<u8> {
    fn walk(dir: &Path, base: &Path, b: &mut tar::Builder<flate2::write::GzEncoder<Vec<u8>>>) {
        let mut entries: Vec<_> = std::fs::read_dir(dir).unwrap().flatten().collect();
        entries.sort_by_key(|e| e.path());
        for e in entries {
            let p = e.path();
            if p.is_dir() {
                walk(&p, base, b);
            } else {
                let rel = p.strip_prefix(base).unwrap().to_string_lossy().replace('\\', "/");
                let rel = rel.replace("/dot.env", "/.env");
                b.append_path_with_name(&p, rel).unwrap();
            }
        }
    }
    let gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    let mut b = tar::Builder::new(gz);
    walk(&fixture(), &fixture(), &mut b);
    let mut h = tar::Header::new_gnu();
    h.set_entry_type(tar::EntryType::Symlink);
    h.set_size(0);
    b.append_link(&mut h, ".openclaw/latest-session", "/etc/passwd")
        .unwrap();
    b.into_inner().unwrap().finish().unwrap()
}

/// What the old server allows and saw.
#[derive(Default)]
struct Seen {
    /// Fingerprint of the key in `authorized_keys`, once the person added the line.
    allowed: Option<String>,
    auth_attempts: usize,
    commands: Vec<String>,
    /// The line of the key names no command.
    open: bool,
}

#[derive(Clone)]
struct OldServer {
    seen: Arc<Mutex<Seen>>,
    folder: Arc<Vec<u8>>,
}

impl ssh::Server for OldServer {
    type Handler = Self;
    fn new_client(&mut self, _: Option<std::net::SocketAddr>) -> Self {
        self.clone()
    }
}

impl ssh::Handler for OldServer {
    type Error = russh::Error;

    async fn auth_publickey(&mut self, user: &str, key: VerifiedPublicKey<'_>) -> Result<Auth, Self::Error> {
        let mut seen = self.seen.lock().unwrap();
        seen.auth_attempts += 1;
        let fp = key.public_key.fingerprint(HashAlg::Sha256).to_string();
        Ok(if user == "ada" && seen.allowed.as_deref() == Some(fp.as_str()) {
            Auth::Accept
        } else {
            Auth::reject()
        })
    }

    async fn channel_open_session(
        &mut self,
        _channel: Channel<Msg>,
        reply: ssh::ChannelOpenHandle,
        _session: &mut Session,
    ) -> Result<(), Self::Error> {
        reply.accept().await;
        Ok(())
    }

    async fn exec_request(
        &mut self,
        channel: ChannelId,
        data: &[u8],
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        let command = String::from_utf8_lossy(data).into_owned();
        let open = {
            let mut seen = self.seen.lock().unwrap();
            seen.commands.push(command.clone());
            seen.open
        };
        session.channel_success(channel)?;
        if open && command.contains("/journal") {
            // It goes on until it is stopped.
            return Ok(());
        }
        // The forced command of the line: only this folder, whatever is asked.
        if archives(&command, "'.openclaw'") {
            for chunk in self.folder.chunks(16 * 1024) {
                session.data(channel, bytes::Bytes::copy_from_slice(chunk))?;
            }
            session.exit_status_request(channel, 0)?;
        } else if open {
            let said = "NAME=ada\nTELEGRAM_BOT_TOKEN=123456:sesame\n";
            session.data(channel, bytes::Bytes::from_static(said.as_bytes()))?;
            session.exit_status_request(channel, 0)?;
        } else {
            session.exit_status_request(channel, 2)?;
        }
        session.eof(channel)?;
        session.close(channel)?;
        Ok(())
    }
}

/// Starts the old server on a local port; returns its port, host key fingerprint and state.
async fn old_server() -> (u16, String, Arc<Mutex<Seen>>) {
    let host_key = PrivateKey::from(Ed25519Keypair::from_seed(&[7u8; 32]));
    let fingerprint = host_key.public_key().fingerprint(HashAlg::Sha256).to_string();
    let mut config = ssh::Config::default();
    config.keys = vec![host_key];
    config.auth_rejection_time = std::time::Duration::from_millis(10);
    config.auth_rejection_time_initial = Some(std::time::Duration::from_millis(0));
    let config = Arc::new(config);
    let seen = Arc::new(Mutex::new(Seen::default()));
    let mut server = OldServer {
        seen: seen.clone(),
        folder: Arc::new(folder_targz()),
    };
    let socket = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let port = socket.local_addr().unwrap().port();
    tokio::spawn(async move {
        let _ = server.run_on_socket(config, &socket).await;
    });
    (port, fingerprint, seen)
}

struct World {
    db: Db,
    x: Imports,
    me: Scope,
}

async fn world() -> World {
    let db = fresh_db().await;
    let dir = std::env::temp_dir().join(format!("bragnan-import-ssh-{}", Uuid::now_v7()));
    std::fs::create_dir_all(&dir).unwrap();
    let stores = Stores::new(common::env(), dir);
    let me = common::seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
    let x = Imports {
        db: db.clone(),
        stores,
        env: common::env(),
        mode: Mode::Test,
        limits: Limits {
            default_quota: None,
            scanning: false,
        },
    };
    World { db, x, me }
}

fn code(e: &Error) -> &str {
    e.fields.first().map(|f| f.code.as_str()).unwrap_or("")
}

fn openclaw(port: u16) -> NewRemote {
    NewRemote {
        host: "127.0.0.1".into(),
        port,
        user: "ada".into(),
        folder: Folder::Openclaw,
        path: None,
        mode: Default::default(),
        freedom: Default::default(),
    }
}

async fn key_columns(db: &Db, id: Uuid) -> (Option<i32>, Option<Vec<u8>>, String) {
    sqlx::query_as("SELECT key_version, ciphertext, status FROM agent_import_remotes WHERE id = $1")
        .bind(id)
        .fetch_one(db.system())
        .await
        .unwrap()
}

#[tokio::test]
async fn a_folder_is_fetched_over_ssh_with_a_key_made_for_it_from_the_confirmed_host() {
    let w = world().await;
    let (port, host_fingerprint, seen) = old_server().await;

    let r = remote::create(&w.db, &w.x.env, w.me, &openclaw(port))
        .await
        .unwrap();
    assert_eq!(r.status, "waiting");
    assert_eq!(r.path, "~/.openclaw");
    assert!(r.public_key.starts_with("ssh-ed25519 AAAA"), "{}", r.public_key);
    assert!(
        r.authorized_key.starts_with("restrict,expiry-time=\"")
            && r.authorized_key
                .contains(&format!(",command=\"{}\" ssh-ed25519 ", r.command))
            && archives(&r.command, "'.openclaw'")
            && r.authorized_key.ends_with(&r.public_key),
        "{}",
        r.authorized_key
    );
    let (version, sealed, _) = key_columns(&w.db, r.id).await;
    assert!(
        version.is_some() && sealed.is_some(),
        "the private key is kept sealed while waiting"
    );

    // A server on a private network needs the administrator's word.
    let closed = Settings {
        private_hosts: vec![],
        max_bytes: 50 * 1024 * 1024,
    };
    let e = remote::host_key(&w.db, &closed, w.me, r.id).await.unwrap_err();
    assert_eq!(code(&e), "not_allowed");
    let settings = Settings {
        private_hosts: vec![format!("127.0.0.1:{port}")],
        ..closed
    };

    // The person compares the host key with the old server's own.
    let k = remote::host_key(&w.db, &settings, w.me, r.id).await.unwrap();
    assert_eq!(k.fingerprint, host_fingerprint);
    assert_eq!(k.algorithm, "ssh-ed25519");
    assert_eq!(
        seen.lock().unwrap().auth_attempts,
        0,
        "looking at the host key sends nothing"
    );

    // A fingerprint must look like one.
    for bad in ["MD5:aa:bb", &format!("SHA256:{}", "A".repeat(120))] {
        let e = remote::fetch(&w.x, &settings, w.me, r.id, bad).await.unwrap_err();
        assert_eq!(e.fields[0].field, "host_key", "{bad}");
    }

    // Another host key: nothing is sent, not even the key.
    let other = PrivateKey::from(Ed25519Keypair::from_seed(&[9u8; 32]))
        .public_key()
        .fingerprint(HashAlg::Sha256)
        .to_string();
    let e = remote::fetch(&w.x, &settings, w.me, r.id, &other)
        .await
        .unwrap_err();
    assert_eq!(code(&e), "host_key_changed");
    assert_eq!(seen.lock().unwrap().auth_attempts, 0);

    // The line is not on the server yet: refused, and the import keeps waiting with its key.
    let e = remote::fetch(&w.x, &settings, w.me, r.id, &k.fingerprint)
        .await
        .unwrap_err();
    assert_eq!(code(&e), "key_refused");
    let (_, sealed, status) = key_columns(&w.db, r.id).await;
    assert!(sealed.is_some());
    assert_eq!(status, "waiting");

    // The person adds the line; the folder comes over and is previewed like an archive.
    let public = russh::keys::PublicKey::from_openssh(&r.public_key).unwrap();
    seen.lock().unwrap().allowed = Some(public.fingerprint(HashAlg::Sha256).to_string());
    let import = remote::fetch(&w.x, &settings, w.me, r.id, &k.fingerprint)
        .await
        .unwrap();
    assert_eq!(import.platform, Platform::Openclaw);
    assert_eq!(import.status, "previewed");
    assert_eq!(import.file_name.as_deref(), Some("ada@127.0.0.1:~/.openclaw"));
    assert!(!import.preview.skills.is_empty(), "{:?}", import.preview.skills);
    assert!(!import.preview.secrets.is_empty());
    assert!(
        import
            .preview
            .files
            .iter()
            .all(|f| !f.path.contains("latest-session")),
        "links are left out"
    );
    let commands = seen.lock().unwrap().commands.clone();
    assert!(
        commands.len() == 1 && archives(&commands[0], "'.openclaw'"),
        "{commands:?}"
    );

    // The key is gone; the import is linked; a second fetch is refused.
    let (version, sealed, status) = key_columns(&w.db, r.id).await;
    assert_eq!((version, sealed, status.as_str()), (None, None, "fetched"));
    let mut tx = w.db.scoped(w.me).await.unwrap();
    let after = remote::get(&mut tx, r.id).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(after.import_id, Some(import.id));
    assert_eq!(after.host_key.as_deref(), Some(k.fingerprint.as_str()));
    let e = remote::fetch(&w.x, &settings, w.me, r.id, &k.fingerprint)
        .await
        .unwrap_err();
    assert_eq!(e.kind, ErrorKind::Conflict);

    // Nobody else sees it.
    let bob = common::seed(&w.db, Uuid::now_v7(), "bob@example.test", false).await;
    let mut tx = w.db.scoped(bob).await.unwrap();
    assert_eq!(
        remote::get(&mut tx, r.id).await.unwrap_err().kind,
        ErrorKind::NotFound
    );
    assert!(remote::list(&mut tx).await.unwrap().is_empty());
    tx.commit().await.unwrap();
}

#[tokio::test]
async fn a_folder_too_large_stops_and_a_cancelled_or_expired_import_loses_its_key() {
    let w = world().await;
    let (port, host_fingerprint, seen) = old_server().await;
    let r = remote::create(&w.db, &w.x.env, w.me, &openclaw(port))
        .await
        .unwrap();
    let public = russh::keys::PublicKey::from_openssh(&r.public_key).unwrap();
    seen.lock().unwrap().allowed = Some(public.fingerprint(HashAlg::Sha256).to_string());
    let small = Settings {
        private_hosts: vec![format!("127.0.0.1:{port}")],
        max_bytes: 512,
    };
    let e = remote::fetch(&w.x, &small, w.me, r.id, &host_fingerprint)
        .await
        .unwrap_err();
    assert_eq!(e.kind, ErrorKind::PayloadTooLarge);
    assert_eq!(code(&e), "too_large");

    let mut tx = w.db.scoped(w.me).await.unwrap();
    assert_eq!(remote::list(&mut tx).await.unwrap().len(), 1);
    tx.commit().await.unwrap();
    let cancelled = remote::cancel(&w.db, w.me, r.id).await.unwrap();
    assert_eq!(cancelled.status, "cancelled");
    assert_eq!(key_columns(&w.db, r.id).await.1, None);

    // A key nobody used is deleted by maintenance once it expires.
    let late = remote::create(&w.db, &w.x.env, w.me, &openclaw(port))
        .await
        .unwrap();
    sqlx::query("UPDATE agent_import_remotes SET expires_at = now() - interval '1 minute' WHERE id = $1")
        .bind(late.id)
        .execute(w.db.system())
        .await
        .unwrap();
    assert_eq!(remote::expire(w.db.system()).await.unwrap(), 1);
    let (version, sealed, status) = key_columns(&w.db, late.id).await;
    assert_eq!((version, sealed, status.as_str()), (None, None, "expired"));
}

#[tokio::test]
async fn what_the_person_types_is_checked_before_a_key_is_made() {
    let w = world().await;
    let bad = |host: &str, user: &str, folder: Folder, path: Option<&str>| NewRemote {
        host: host.into(),
        port: 22,
        user: user.into(),
        folder,
        path: path.map(Into::into),
        mode: Default::default(),
        freedom: Default::default(),
    };
    for (req, field) in [
        (bad("-oProxyCommand=id", "ada", Folder::Hermes, None), "host"),
        (bad("old.example.com", "ada;id", Folder::Hermes, None), "user"),
        (
            bad("old.example.com", "ada", Folder::Path, Some("../../etc")),
            "path",
        ),
        (bad("old.example.com", "ada", Folder::Path, None), "path"),
    ] {
        let e = remote::create(&w.db, &w.x.env, w.me, &req).await.unwrap_err();
        assert_eq!(e.kind, ErrorKind::Validation);
        assert_eq!(e.fields[0].field, field);
    }
    let r = remote::create(
        &w.db,
        &w.x.env,
        w.me,
        &bad(
            "Old.Example.com",
            "ada",
            Folder::Path,
            Some("/srv/agents/.hermes"),
        ),
    )
    .await
    .unwrap();
    assert_eq!(r.host, "old.example.com");
    assert!(
        archives(&r.command, "-C '/srv/agents' '.hermes'"),
        "{}",
        r.command
    );
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM agent_import_remotes")
        .fetch_one(w.db.system())
        .await
        .unwrap();
    assert_eq!(count, 1);
}

/// An old server the assistant takes care of, and what the person answers.
struct Moving {
    w: World,
    seen: Arc<Mutex<Seen>>,
    access: Access,
    registry: Registry,
    server: Remote,
}

impl Moving {
    async fn new(freedom: Freedom) -> Self {
        let w = world().await;
        let (port, host_key, seen) = old_server().await;
        let access = Access {
            stores: w.x.stores.clone(),
            env: common::env(),
            mode: Mode::Test,
            limits: w.x.limits,
            private_hosts: vec![format!("127.0.0.1:{port}")],
            max_upload: 50 * 1024 * 1024,
        };
        let req = NewRemote {
            folder: Folder::Unknown,
            mode: remote::Mode::Assistant,
            freedom,
            ..openclaw(port)
        };
        let r = remote::create(&w.db, &w.x.env, w.me, &req).await.unwrap();
        // No forced command, everything else as strict.
        assert!(r.authorized_key.starts_with("restrict,expiry-time=\""));
        assert!(!r.authorized_key.contains("command=") && r.command.is_empty());
        let settings = Settings {
            private_hosts: access.private_hosts.clone(),
            max_bytes: access.max_upload,
        };
        // Its key is not for the other way.
        let e = remote::fetch(&w.x, &settings, w.me, r.id, &host_key)
            .await
            .unwrap_err();
        assert_eq!(e.fields[0].field, "mode");
        // It is only given to a conversation once the server let the key in.
        let e = remote::begin(&w.db, &w.x.env, &settings, w.me, r.id, &host_key)
            .await
            .unwrap_err();
        assert_eq!(code(&e), "key_refused");
        let e = begins(&w, r.id, "x").await.unwrap_err();
        assert_eq!(code(&e), "not_waiting");
        let public = russh::keys::PublicKey::from_openssh(&r.public_key).unwrap();
        {
            let mut seen = seen.lock().unwrap();
            seen.allowed = Some(public.fingerprint(HashAlg::Sha256).to_string());
            seen.open = true;
        }
        let server = remote::begin(&w.db, &w.x.env, &settings, w.me, r.id, &host_key)
            .await
            .unwrap();
        assert_eq!(server.status, "waiting");
        Self {
            registry: Registry::builtin().with_old_server(&access),
            w,
            seen,
            access,
            server,
        }
    }

    fn commands(&self) -> Vec<String> {
        self.seen.lock().unwrap().commands.clone()
    }

    async fn now(&self) -> Remote {
        let mut tx = self.w.db.scoped(self.w.me).await.unwrap();
        remote::get(&mut tx, self.server.id).await.unwrap()
    }

    async fn says(&self, conversation: Uuid, text: &str) -> Uuid {
        let (run, _) = runs::start(
            &self.w.db,
            self.w.me,
            StartRun {
                text: text.into(),
                conversation_id: Some(conversation),
                ..StartRun::default()
            },
        )
        .await
        .unwrap();
        run.id
    }

    /// Carries the request out; returns its status and what waits for the person.
    async fn goes(&self, run: Uuid) -> (String, Vec<approvals::Approval>) {
        let (db, me) = (&self.w.db, self.w.me);
        let job = runs::RunJob {
            run_id: run,
            tenant_id: me.tenant_id,
            user_id: me.user_id,
        };
        let embedders = bragnan_agent::memory::Embedders::new(
            common::env(),
            Mode::Test,
            std::env::temp_dir().join("bragnan-no-models"),
        );
        let cancel = CancellationToken::new();
        bragnan_agent::executor::execute(
            db,
            &common::env(),
            Mode::Test,
            &self.registry,
            &embedders,
            &job,
            &cancel,
        )
        .await
        .unwrap();
        let mut tx = db.scoped(me).await.unwrap();
        let status = runs::get(&mut tx, run).await.unwrap().status;
        let waiting = approvals::list_pending(&mut tx).await.unwrap();
        (status, waiting)
    }

    /// What the steps of every request kept.
    async fn kept(&self) -> String {
        let rows: Vec<String> = sqlx::query_scalar("SELECT to_jsonb(s)::text FROM run_steps s")
            .fetch_all(self.w.db.system())
            .await
            .unwrap();
        rows.join("\n")
    }
}

async fn begins(w: &World, server: Uuid, text: &str) -> Result<runs::Run, Error> {
    let input = StartRun {
        text: text.into(),
        new_topic: true,
        moving: Some(server),
        ..StartRun::default()
    };
    runs::start(&w.db, w.me, input).await.map(|(run, _)| run)
}

fn asks(tool: &str, args: Value) -> String {
    format!("Go on [[tool:{tool} {args}]]")
}

#[tokio::test]
async fn the_assistant_looks_by_itself_and_asks_before_it_changes_anything() {
    let m = Moving::new(Freedom::Ask).await;
    let look = |words: &[&str]| asks(old_server::LOOK, json!({ "command": words }));
    let run = begins(&m.w, m.server.id, &look(&["cat", "~/.openclaw/openclaw.json"]))
        .await
        .unwrap();
    assert_eq!(run.purpose.as_deref(), Some("moving"));
    let (status, waiting) = m.goes(run.id).await;
    assert_eq!((status.as_str(), waiting.len()), ("succeeded", 0));
    let now = m.now().await;
    assert_eq!((now.status.as_str(), now.run_id), ("working", Some(run.id)));
    assert!(m.commands().last().unwrap().contains(".openclaw/openclaw.json"));
    // What looks like a key never reaches the model, nor what is kept.
    let kept = m.kept().await;
    assert!(kept.contains("NAME=ada") && !kept.contains("sesame"), "{kept}");

    // What is not looking, or reads a file of keys, is not run, whatever the model calls it.
    let before = m.commands().len();
    for words in [
        &["rm", "-rf", "~/.openclaw"][..],
        &["cat", "~/.openclaw/.env"],
        &["find", "/srv", "-delete"],
        &["sh", "-c", "cat x"],
    ] {
        let run = m.says(run.conversation_id, &look(words)).await;
        let (status, waiting) = m.goes(run).await;
        assert_eq!((status.as_str(), waiting.len()), ("succeeded", 0), "{words:?}");
    }
    assert_eq!(m.commands().len(), before);

    // A change waits for the person, who reads the whole command.
    let pause = json!({ "command": ["systemctl", "--user", "stop", "openclaw"], "why": "To pause it." });
    let changes = m
        .says(run.conversation_id, &asks(old_server::CHANGE, pause))
        .await;
    let (status, waiting) = m.goes(changes).await;
    assert_eq!((status.as_str(), waiting.len()), ("waiting_user", 1));
    assert_eq!(m.commands().len(), before);
    let shown = serde_json::to_string(&waiting[0]).unwrap();
    assert!(shown.contains("systemctl --user stop openclaw"), "{shown}");
    assert!(shown.contains("ada@127.0.0.1"), "{shown}");
    let def = m.registry.get(old_server::CHANGE).map(|t| t.def());
    approvals::decide(&m.w.db, m.w.me, waiting[0].id, true, Remember::Once, def)
        .await
        .unwrap();
    assert_eq!(m.goes(changes).await.0, "succeeded");
    assert!(
        m.commands()
            .last()
            .unwrap()
            .contains("systemctl --user stop openclaw")
    );

    // Another conversation has none of this, and a second server waits.
    let elsewhere = common::run_job(&m.w.db, m.w.me, &look(&["ls", "~"])).await;
    let count = m.commands().len();
    m.goes(elsewhere.run_id).await;
    assert_eq!(m.commands().len(), count);
    let another = NewRemote {
        mode: remote::Mode::Assistant,
        ..openclaw(22)
    };
    let e = remote::create(&m.w.db, &m.w.x.env, m.w.me, &another)
        .await
        .unwrap_err();
    assert_eq!(code(&e), "one_at_a_time");

    // Once it leaves, the key is gone and the conversation is an ordinary one.
    let leaves = m
        .says(run.conversation_id, &asks(old_server::LEAVE, json!({})))
        .await;
    assert_eq!(m.goes(leaves).await.0, "succeeded");
    let (version, sealed, status) = key_columns(&m.w.db, m.server.id).await;
    assert_eq!((version, sealed, status.as_str()), (None, None, "finished"));
    let after = m.says(run.conversation_id, "Thank you").await;
    let mut tx = m.w.db.scoped(m.w.me).await.unwrap();
    assert_eq!(runs::get(&mut tx, after).await.unwrap().purpose, None);
}

#[tokio::test]
async fn it_does_alone_what_is_undone_as_easily_and_brings_the_folder_without_its_keys() {
    let m = Moving::new(Freedom::Alone).await;
    let pause = json!({ "command": ["systemctl", "--user", "stop", "openclaw"], "why": "To pause it." });
    let run = begins(&m.w, m.server.id, &asks(old_server::CHANGE, pause))
        .await
        .unwrap();
    let (status, waiting) = m.goes(run.id).await;
    assert_eq!((status.as_str(), waiting.len()), ("succeeded", 0));
    assert!(m.commands().last().unwrap().contains("stop openclaw"));
    // Anything else still asks.
    let deletes = json!({ "command": ["rm", "-r", "~/.openclaw"], "why": "No longer needed." });
    let asked = m
        .says(run.conversation_id, &asks(old_server::CHANGE, deletes))
        .await;
    let (status, waiting) = m.goes(asked).await;
    assert_eq!((status.as_str(), waiting.len()), ("waiting_user", 1));
    approvals::decide(&m.w.db, m.w.me, waiting[0].id, false, Remember::Once, None)
        .await
        .unwrap();
    m.goes(asked).await;
    assert!(m.commands().iter().all(|c| !c.contains("rm -r")));

    let bring = asks(
        old_server::FETCH,
        json!({ "folder": "~/.openclaw", "assistant": "openclaw" }),
    );
    let fetches = m.says(run.conversation_id, &bring).await;
    let (status, waiting) = m.goes(fetches).await;
    assert_eq!((status.as_str(), waiting.len()), ("succeeded", 0));
    let id = m.now().await.import_id.unwrap();
    let get = async || -> AgentImport {
        let mut tx = m.w.db.scoped(m.w.me).await.unwrap();
        imports::get(&mut tx, id).await.unwrap()
    };
    // It is here, and the person has not said yes to anything.
    let found = get().await;
    assert_eq!(
        (found.status.as_str(), found.platform),
        ("previewed", Platform::Openclaw)
    );
    assert_eq!(
        (found.run_id, found.busy, found.summary),
        (Some(fetches), false, None)
    );

    // It says what it found, above the list.
    let says = asks(
        import_work::SAY,
        json!({ "words": "All fine but **one** program." }),
    );
    let said = m.says(run.conversation_id, &says).await;
    let (status, waiting) = m.goes(said).await;
    assert_eq!((status.as_str(), waiting.len()), ("succeeded", 0));
    assert_eq!(
        get().await.summary.as_deref(),
        Some("All fine but **one** program.")
    );

    // It proposes what it would do itself instead of what the old one used (ADR-0239).
    let card = |place: &str, instead_of: &str| {
        json!({ "place": place, "title": format!("Your {place} here"), "instead_of": instead_of,
            "what": "I bring what is there.", "advised": true,
            "note": { "warning": true, "text": "People share it there." } })
    };
    let proposes = asks(
        import_work::PROPOSE,
        json!({ "proposals": [card("calendar", "Google Calendar"), card("tables", "Notion")] }),
    );
    let proposed = m.says(run.conversation_id, &proposes).await;
    let (status, waiting) = m.goes(proposed).await;
    assert_eq!((status.as_str(), waiting.len()), ("succeeded", 0));
    let states = async || -> Vec<(String, State)> {
        let all = get().await.proposals.into_iter();
        all.map(|p| (p.id, p.state)).collect()
    };
    let (calendar, tables) = ("calendar_1".to_owned(), "tables_1".to_owned());
    assert_eq!(
        states().await,
        [
            (calendar.clone(), State::Proposed),
            (tables.clone(), State::Proposed)
        ]
    );
    // Nothing is done of one that nobody ticked, whatever the assistant says.
    let says = |id: &str| {
        let finished = json!({ "id": id, "done": true, "words": "12 events are here." });
        asks(import_work::PROPOSE, json!({ "finished": finished }))
    };
    m.goes(m.says(run.conversation_id, &says(&calendar)).await).await;
    assert_eq!(states().await[0].1, State::Proposed);
    // Ticked without the work that does it, or one that is not there: refused.
    for (then, ticked) in [
        (None, calendar.as_str()),
        (Some("Finish the work.".into()), "mail_1"),
    ] {
        let asked = Asked {
            then,
            proposals: vec![ticked.to_owned()],
            ..Asked::default()
        };
        assert!(imports::start(&m.w.x, m.w.me, id, &asked).await.is_err());
    }
    let said = proposed;

    // The person presses Import: once it is done, the same conversation goes on by itself.
    let asked = Asked {
        then: Some("Finish the work.".into()),
        proposals: vec![calendar.clone()],
        ..Asked::default()
    };
    imports::start(&m.w.x, m.w.me, id, &asked).await.unwrap();
    imports::job::carry_out(&m.w.x, m.w.me, id).await.unwrap();
    let done = get().await;
    assert_eq!(done.status, "done");
    assert!(done.busy && done.run_id != Some(said));
    {
        let mut tx = m.w.db.scoped(m.w.me).await.unwrap();
        let next = runs::get(&mut tx, done.run_id.unwrap()).await.unwrap();
        assert_eq!(next.conversation_id, run.conversation_id);
    }
    assert_eq!(
        states().await,
        [
            (calendar.clone(), State::Chosen),
            (tables.clone(), State::Proposed)
        ]
    );
    // What became of it is on its card, and the other one can still be asked for.
    m.goes(done.run_id.unwrap()).await;
    m.goes(m.says(run.conversation_id, &says(&calendar)).await).await;
    let card = get().await.proposals.remove(0);
    assert_eq!(
        (card.state, card.outcome.as_deref()),
        (State::Done, Some("12 events are here."))
    );
    imports::job::ask(&m.w.db, m.w.me, id, "Do the tables.".into(), &[tables])
        .await
        .unwrap();
    assert_eq!(states().await[1].1, State::Chosen);
    let report = done.report.unwrap();
    assert!(!report.secrets.is_empty() && report.secrets.iter().all(|s| s.outcome == "not_chosen"));

    // The person ticks one of the keys afterwards, from the same archive.
    let choice = Choice {
        id: report.secrets[0].id.clone(),
        as_provider: false,
    };
    imports::start(
        &m.w.x,
        m.w.me,
        id,
        &Asked {
            secrets: vec![choice],
            ..Asked::default()
        },
    )
    .await
    .unwrap();
    imports::job::carry_out(&m.w.x, m.w.me, id).await.unwrap();
    let kept = get().await.report.unwrap();
    assert_eq!(kept.secrets.iter().filter(|s| s.outcome == "vault").count(), 1);
    assert_eq!(kept.check.map(|c| c.whole), Some(true));
}

#[tokio::test]
async fn a_command_is_stopped_and_there_is_an_end_to_them() {
    let m = Moving::new(Freedom::Ask).await;
    begins(&m.w, m.server.id, "Look").await.unwrap();
    let stop = CancellationToken::new();
    let run = async |line: &str, limit: u64, stop: &CancellationToken| {
        let limit = std::time::Duration::from_millis(limit);
        remote::run(&m.w.db, &m.access, m.w.me, m.server.id, line, None, limit, stop).await
    };
    // Too long, then stopped by the person.
    let heard = run("tail -f /journal", 200, &stop).await.unwrap();
    assert_eq!(heard.code, None);
    stop.cancel();
    let heard = run("tail -f /journal", 60_000, &stop).await.unwrap();
    assert_eq!(heard.code, None);
    let stop = CancellationToken::new();
    assert_eq!(run("ls", 5_000, &stop).await.unwrap().code, Some(0));

    // Something that never works does not go on for ever.
    sqlx::query("UPDATE agent_import_remotes SET commands = $2 WHERE id = $1")
        .bind(m.server.id)
        .bind(remote::MAX_COMMANDS)
        .execute(m.w.db.system())
        .await
        .unwrap();
    let before = m.commands().len();
    let e = run("ls", 5_000, &stop).await.unwrap_err();
    assert_eq!(code(&e), "too_many_commands");
    let e = remote::bring(
        &m.w.db,
        &m.access,
        m.w.me,
        m.server.id,
        &remote::Bring {
            folder: "~/.openclaw".into(),
            ..Default::default()
        },
    )
    .await
    .unwrap_err();
    assert_eq!(code(&e), "too_many_commands");
    assert_eq!(m.commands().len(), before);

    // The person stops it: the key is gone at once.
    let stopped = remote::cancel(&m.w.db, m.w.me, m.server.id).await.unwrap();
    assert_eq!(stopped.status, "cancelled");
    assert_eq!(key_columns(&m.w.db, m.server.id).await.1, None);
    assert_eq!(code(&run("ls", 5_000, &stop).await.unwrap_err()), "not_waiting");
}

#[tokio::test]
async fn the_old_assistant_is_asked_one_question_that_is_ours() {
    let m = Moving::new(Freedom::Ask).await;
    let hermes = json!({ "assistant": "hermes", "container": "hermes-1", "as_root": true });
    let run = begins(&m.w, m.server.id, &asks(old_server::ASK, hermes))
        .await
        .unwrap();
    let (status, waiting) = m.goes(run.id).await;
    assert_eq!((status.as_str(), waiting.len()), ("waiting_user", 1));
    approvals::decide(&m.w.db, m.w.me, waiting[0].id, true, Remember::Once, None)
        .await
        .unwrap();
    m.goes(run.id).await;
    let sent = m.commands().last().unwrap().clone();
    assert!(sent.contains("sudo -n docker exec hermes-1 hermes -z"), "{sent}");

    // A name that is none is refused before anybody is asked.
    let bad = json!({ "assistant": "hermes", "container": "-it x" });
    let before = m.commands().len();
    let again = m.says(run.conversation_id, &asks(old_server::ASK, bad)).await;
    let (_, waiting) = m.goes(again).await;
    assert!(waiting.is_empty());
    assert_eq!(m.commands().len(), before);
}
