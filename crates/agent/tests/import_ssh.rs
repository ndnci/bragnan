#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Imports over SSH (ADR-0057) against a real SSH server: an in-process russh server on a local
//! port that speaks the whole protocol (key exchange, host key, public key authentication, exec)
//! and, like an `authorized_keys` line with a forced command, archives the OpenClaw fixture
//! folder only for the import's key and only for the expected command.

mod common;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use bragnan_agent::imports::remote::{self, Folder, NewRemote, Settings};
use bragnan_agent::imports::{Imports, Platform};
use bragnan_core::config::Mode;
use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::testing::fresh_db;
use bragnan_db::{Db, Scope, sqlx};
use bragnan_files::{Limits, Stores};
use russh::keys::ssh_key::private::Ed25519Keypair;
use russh::keys::{HashAlg, PrivateKey};
use russh::server::{self as ssh, Auth, Msg, Server as _, Session, VerifiedPublicKey};
use russh::{Channel, ChannelId};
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
        self.seen.lock().unwrap().commands.push(command.clone());
        session.channel_success(channel)?;
        // The forced command of the line: only this folder, whatever is asked.
        if archives(&command, "'.openclaw'") {
            for chunk in self.folder.chunks(16 * 1024) {
                session.data(channel, bytes::Bytes::copy_from_slice(chunk))?;
            }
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
    let config = Arc::new(ssh::Config {
        keys: vec![host_key],
        auth_rejection_time: std::time::Duration::from_millis(10),
        auth_rejection_time_initial: Some(std::time::Duration::from_millis(0)),
        ..Default::default()
    });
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
