//! Imports over SSH (ADR-0057): the instance itself fetches another agent's folder from the
//! person's old server, so nothing goes through the control plane (ADR-0035).
//!
//! - A key pair is made for each import. The private key is sealed (purpose `import.ssh_key`)
//!   and deleted once the folder is fetched, when the person cancels, or after
//!   [`KEY_HOURS`]. No password is asked for or stored.
//! - The person adds a ready `authorized_keys` line on the old server: `restrict` (no terminal,
//!   no forwarding), an expiry time and a forced command that can only archive the one folder.
//! - The person confirms the server's host key fingerprint before anything is sent to it; a
//!   different key at the fetch stops it.
//! - The server must be public unless an administrator listed its `host:port` in
//!   `BRAGNAN_IMPORT_SSH_PRIVATE_HOSTS` (the same egress guard as everything else).
//! - The folder arrives as a tar.gz, staged with the upload limit, then unpacked with the
//!   archive limits (links left out) and previewed as an uploaded archive.
//!
//! The assistant may also be asked to take care of it (ADR-0181): the same key, for a day at most, without the one
//! command it is held to, and the tools of [`crate::tools::old_server`] in one conversation only.
//!
//! Logs carry the import's id and sizes, never a key, a path's content or the server's output.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use bragnan_core::error::{Error, ErrorKind, FieldError};
use bragnan_db::{Db, Scope, Tx, db_err, sqlx};
use bragnan_vault::{Envelope, Sealed};
use bytes::Bytes;
use russh::keys::ssh_key::private::Ed25519Keypair;
use russh::keys::{HashAlg, PrivateKey, PrivateKeyWithHashAlg, PublicKeyOrCertificate};
use russh::{ChannelMsg, client};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use uuid::Uuid;
use zeroize::Zeroizing;

use super::{AgentImport, Imports, aside};

/// Purpose of the sealed private key (envelope associated data, and the rewrap list).
pub const PURPOSE: &str = "import.ssh_key";
/// A key is accepted (and kept) this long.
pub const KEY_HOURS: i64 = 24;
const CONNECT: Duration = Duration::from_secs(10);
const HANDSHAKE: Duration = Duration::from_secs(30);
const FETCH: Duration = Duration::from_secs(30 * 60);
/// What a command says is read this far, on each of its two outputs.
const HEARD: usize = 64 * 1024;
/// Commands the assistant runs on one server, at most, those that failed included: it never goes on for ever.
pub const MAX_COMMANDS: i32 = 200;

/// What the instance allows: private servers named by the administrator, and the upload limit.
#[derive(Debug, Clone, Default)]
pub struct Settings {
    /// `host:port`, lowercase (`BRAGNAN_IMPORT_SSH_PRIVATE_HOSTS`).
    pub private_hosts: Vec<String>,
    /// The most a fetched folder may weigh, compressed (`BRAGNAN_MAX_UPLOAD_MB`).
    pub max_bytes: u64,
}

/// The folder read on the old server.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = AgentImportFolder)]
pub enum Folder {
    /// `~/.openclaw`
    Openclaw,
    /// `~/.hermes`
    Hermes,
    /// `~/.claude`
    ClaudeCode,
    /// `~/.nanobot`
    Nanobot,
    /// `~/.zeroclaw`
    Zeroclaw,
    /// `~/.nullclaw`
    Nullclaw,
    /// `~/.picoclaw`
    Picoclaw,
    /// A path the person gives.
    Path,
    /// The person does not know, or it is another assistant: Bragnan looks for it.
    Unknown,
}

/// Who does the work there.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = AgentImportMode)]
pub enum Mode {
    /// The server archives one folder, and nothing else can be asked of it.
    #[default]
    Simple,
    /// The assistant looks at the server, brings what it finds and compares.
    Assistant,
}

/// What the assistant changes on the server without asking.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = AgentImportFreedom)]
pub enum Freedom {
    /// Nothing.
    #[default]
    Ask,
    /// What is undone as easily, about the old assistant alone ([`super::commands::Kind::Light`]).
    Alone,
}

impl Mode {
    fn as_str(self) -> &'static str {
        match self {
            Mode::Simple => "simple",
            Mode::Assistant => "assistant",
        }
    }
}

impl Freedom {
    fn as_str(self) -> &'static str {
        match self {
            Freedom::Ask => "ask",
            Freedom::Alone => "alone",
        }
    }
}

impl Folder {
    fn as_str(self) -> &'static str {
        match self {
            Folder::Openclaw => "openclaw",
            Folder::Hermes => "hermes",
            Folder::ClaudeCode => "claude_code",
            Folder::Nanobot => "nanobot",
            Folder::Zeroclaw => "zeroclaw",
            Folder::Nullclaw => "nullclaw",
            Folder::Picoclaw => "picoclaw",
            Folder::Path => "path",
            Folder::Unknown => "unknown",
        }
    }

    fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "openclaw" => Folder::Openclaw,
            "hermes" => Folder::Hermes,
            "claude_code" => Folder::ClaudeCode,
            "nanobot" => Folder::Nanobot,
            "zeroclaw" => Folder::Zeroclaw,
            "nullclaw" => Folder::Nullclaw,
            "picoclaw" => Folder::Picoclaw,
            "path" => Folder::Path,
            "unknown" => Folder::Unknown,
            _ => return None,
        })
    }
}

/// Where to read from.
#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
#[schema(as = NewAgentImportRemote)]
pub struct NewRemote {
    pub host: String,
    #[serde(default = "default_port")]
    pub port: u16,
    /// The account on the old server.
    pub user: String,
    pub folder: Folder,
    /// With `folder: path`: the folder, absolute or from the home directory (`~/…`).
    #[serde(default)]
    pub path: Option<String>,
    #[serde(default)]
    pub mode: Mode,
    /// With `mode: assistant`.
    #[serde(default)]
    pub freedom: Freedom,
}

fn default_port() -> u16 {
    22
}

/// An import over SSH waiting for its folder, or what became of it.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
#[schema(as = AgentImportRemote)]
pub struct Remote {
    pub id: Uuid,
    pub host: String,
    pub port: u16,
    pub user: String,
    pub folder: Folder,
    /// The folder read, as shown to the person (`~/.openclaw`).
    pub path: String,
    /// The public key to allow on the old server (OpenSSH format).
    pub public_key: String,
    /// The ready line for `~/.ssh/authorized_keys`: restricted, expiring, one command.
    pub authorized_key: String,
    /// The only command the key can run; empty when the assistant takes care of it.
    pub command: String,
    pub mode: Mode,
    pub freedom: Freedom,
    /// The last request of the conversation where the assistant takes care of it.
    pub run_id: Option<Uuid>,
    /// `waiting`, `working`, `fetched`, `failed`, `cancelled`, `expired` or, once the assistant is done, `finished`.
    pub status: String,
    /// Why the last attempt failed (a code the web app translates).
    pub error: Option<String>,
    /// The host key fingerprint the person confirmed.
    pub host_key: Option<String>,
    /// The import made from the fetched folder.
    pub import_id: Option<Uuid>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    pub expires_at: OffsetDateTime,
}

/// The key the server presents, for the person to compare with the old server's.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
#[schema(as = AgentImportHostKey)]
pub struct HostKey {
    /// `ssh-ed25519`, `ecdsa-sha2-nistp256`, …
    pub algorithm: String,
    /// OpenSSH SHA-256 fingerprint (`SHA256:…`), as `ssh-keygen -lf` prints it.
    pub fingerprint: String,
}

/// An error about the SSH import, with the code the web app translates.
fn ssh_error(kind: ErrorKind, code: &str, m: impl Into<String>) -> Error {
    let mut e = Error::new(kind, m);
    e.fields.push(FieldError {
        field: "ssh".into(),
        code: code.into(),
    });
    e
}

/// A host name or address the person typed (no scheme, user, path or spaces).
pub fn valid_host(host: &str) -> bool {
    !host.is_empty()
        && host.len() <= 253
        && !host.starts_with('-')
        && host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '[' | ']' | ':'))
}

/// A POSIX account name.
pub fn valid_user(user: &str) -> bool {
    !user.is_empty()
        && user.len() <= 64
        && !user.starts_with('-')
        && user
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
}

/// The folder to read and the command that archives it, from the person's choice. Paths are
/// absolute or from the home directory (where an SSH command starts); quotes, `..`, options and
/// the whole home directory are refused.
pub fn folder_command(folder: Folder, path: Option<&str>) -> Result<(String, String), Error> {
    command_for(folder, path, None)
}

/// The same, for a folder known to be of the assistant `known`.
fn command_for(
    folder: Folder,
    path: Option<&str>,
    known: Option<super::Platform>,
) -> Result<(String, String), Error> {
    let raw = match folder {
        Folder::Openclaw => "~/.openclaw",
        Folder::Hermes => "~/.hermes",
        Folder::ClaudeCode => "~/.claude",
        Folder::Nanobot => "~/.nanobot",
        Folder::Zeroclaw => "~/.zeroclaw",
        Folder::Nullclaw => "~/.nullclaw",
        Folder::Picoclaw => "~/.picoclaw",
        Folder::Path => path.map(str::trim).unwrap_or_default(),
        // Nothing to archive before the assistant has found it.
        Folder::Unknown => return Err(Error::field("folder", "invalid")),
    };
    let invalid = || Error::field("path", "invalid");
    let raw = raw.trim_end_matches('/');
    if raw.is_empty() || raw.len() > 512 {
        return Err(invalid());
    }
    let (absolute, rel) = if let Some(r) = raw.strip_prefix("~/") {
        (false, r)
    } else if let Some(r) = raw.strip_prefix('/') {
        (true, r)
    } else {
        (false, raw)
    };
    let segments: Vec<&str> = rel.split('/').collect();
    let ok = |s: &&str| {
        !s.is_empty()
            && *s != "."
            && *s != ".."
            && !s.starts_with('-')
            && s.chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | ' ' | '@' | '+' | ','))
    };
    if rel.is_empty() || !segments.iter().all(ok) {
        return Err(invalid());
    }
    let (name, parent) = segments.split_last().ok_or_else(invalid)?;
    let parent = parent.join("/");
    let shown = if absolute {
        format!("/{rel}")
    } else {
        format!("~/{rel}")
    };
    let from = match (absolute, parent.is_empty()) {
        (true, true) => "-C '/' ".to_owned(),
        (true, false) => format!("-C '/{parent}' "),
        (false, true) => String::new(),
        (false, false) => format!("-C '{parent}' "),
    };
    let without = aside::excludes(folder, name, known);
    let command = format!("tar {without}-czf - {from}'{name}'");
    Ok((shown, command))
}

/// The `authorized_keys` line: no terminal or forwarding, valid until `expires`, and only the
/// command that archives the folder, whatever the client asks.
pub fn authorized_line(public_key: &str, command: &str, expires: OffsetDateTime) -> String {
    format!(
        "restrict,{},command=\"{command}\" {public_key}",
        expiry_time(expires)
    )
}

/// The line for the assistant: no terminal or forwarding, valid until `expires`. What it may run is decided here,
/// one command at a time (ADR-0181).
pub fn open_line(public_key: &str, expires: OffsetDateTime) -> String {
    format!("restrict,{} {public_key}", expiry_time(expires))
}

fn expiry_time(expires: OffsetDateTime) -> String {
    let e = expires.to_offset(time::UtcOffset::UTC);
    format!(
        "expiry-time=\"{:04}{:02}{:02}{:02}{:02}Z\"",
        e.year(),
        u8::from(e.month()),
        e.day(),
        e.hour(),
        e.minute(),
    )
}

fn describe(key: &PublicKeyOrCertificate) -> HostKey {
    match key {
        PublicKeyOrCertificate::PublicKey { key, .. } => HostKey {
            algorithm: key.algorithm().to_string(),
            fingerprint: key.fingerprint(HashAlg::Sha256).to_string(),
        },
        PublicKeyOrCertificate::Certificate(c) => HostKey {
            algorithm: c.algorithm().to_string(),
            fingerprint: c.public_key().fingerprint(HashAlg::Sha256).to_string(),
        },
    }
}

/// Checks the server's key against the fingerprint the person confirmed (none: only look).
struct Check {
    expected: Option<String>,
    seen: Arc<Mutex<Option<HostKey>>>,
}

impl client::Handler for Check {
    type Error = russh::Error;

    async fn check_server_key(&mut self, key: &PublicKeyOrCertificate) -> Result<bool, Self::Error> {
        let k = describe(key);
        let ok = self.expected.as_deref() == Some(k.fingerprint.as_str());
        if let Ok(mut seen) = self.seen.lock() {
            *seen = Some(k);
        }
        Ok(ok)
    }
}

type Row = (
    Uuid,
    String,
    i32,
    String,
    String,
    String,
    String,
    String,
    Option<String>,
    Option<String>,
    Option<Uuid>,
    OffsetDateTime,
    OffsetDateTime,
    String,
    String,
    Option<Uuid>,
);

const COLUMNS: &str =
    "id, host, port, username, folder, path, public_key, status, error, host_key, import_id, \
                       created_at, expires_at, mode, freedom,
                       (SELECT r.id FROM runs r WHERE r.conversation_id = agent_import_remotes.conversation_id
                           AND r.parent_run_id IS NULL ORDER BY r.created_at DESC LIMIT 1)";

fn from_row(r: Row) -> Result<Remote, Error> {
    let folder = Folder::parse(&r.4).ok_or_else(|| Error::new(ErrorKind::Internal, "unknown folder"))?;
    let path = if folder == Folder::Path {
        Some(r.5.as_str())
    } else {
        None
    };
    let (mode, freedom) = (
        if r.13 == "assistant" {
            Mode::Assistant
        } else {
            Mode::Simple
        },
        if r.14 == "alone" {
            Freedom::Alone
        } else {
            Freedom::Ask
        },
    );
    let (command, authorized_key) = match mode {
        Mode::Simple => {
            let (_, command) = folder_command(folder, path)?;
            let line = authorized_line(&r.6, &command, r.12);
            (command, line)
        }
        Mode::Assistant => (String::new(), open_line(&r.6, r.12)),
    };
    Ok(Remote {
        id: r.0,
        host: r.1,
        port: u16::try_from(r.2).map_err(Error::internal)?,
        user: r.3,
        folder,
        authorized_key,
        mode,
        freedom,
        run_id: r.15,
        path: r.5,
        public_key: r.6,
        command,
        status: r.7,
        error: r.8,
        host_key: r.9,
        import_id: r.10,
        created_at: r.11,
        expires_at: r.12,
    })
}

/// Ends the caller's imports past their time and deletes their keys.
async fn sweep(tx: &mut Tx) -> Result<(), Error> {
    sqlx::query(
        "UPDATE agent_import_remotes SET status = 'expired', key_version = NULL, wrapped_dek = NULL,
                ciphertext = NULL, finished_at = now()
         WHERE status IN ('waiting', 'working') AND expires_at < now()",
    )
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(())
}

/// Deletes the keys of every person's imports past their time (maintenance).
pub async fn expire(pool: &sqlx::PgPool) -> Result<u64, sqlx::Error> {
    Ok(sqlx::query(
        "UPDATE agent_import_remotes SET status = 'expired', key_version = NULL, wrapped_dek = NULL,
                ciphertext = NULL, finished_at = now()
         WHERE status IN ('waiting', 'working') AND expires_at < now()",
    )
    .execute(pool)
    .await?
    .rows_affected())
}

/// Makes the key pair and returns what to allow on the old server.
pub async fn create(db: &Db, env: &Envelope, scope: Scope, req: &NewRemote) -> Result<Remote, Error> {
    let host = req.host.trim().to_ascii_lowercase();
    if !valid_host(&host) {
        return Err(Error::field("host", "invalid"));
    }
    if req.port == 0 {
        return Err(Error::field("port", "invalid"));
    }
    let user = req.user.trim();
    if !valid_user(user) {
        return Err(Error::field("user", "invalid"));
    }
    let path = match (req.mode, req.folder) {
        (Mode::Assistant, Folder::Unknown) => "~".to_owned(),
        _ => folder_command(req.folder, req.path.as_deref())?.0,
    };
    let id = Uuid::now_v7();
    let mut seed = Zeroizing::new([0u8; 32]);
    getrandom::fill(seed.as_mut()).map_err(|_| Error::new(ErrorKind::Internal, "No randomness."))?;
    let mut key = PrivateKey::from(Ed25519Keypair::from_seed(&seed));
    key.set_comment(format!("bragnan-import-{}", &id.simple().to_string()[24..]));
    let public_key = key.public_key().to_openssh().map_err(Error::internal)?;
    let sealed = env.seal(scope.tenant_id, id, PURPOSE, seed.as_ref())?;
    let expires = OffsetDateTime::now_utc() + time::Duration::hours(KEY_HOURS);
    let mut tx = db.scoped(scope).await?;
    sweep(&mut tx).await?;
    if req.mode == Mode::Assistant {
        let another: bool =
            sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM agent_import_remotes WHERE status = 'working')")
                .fetch_one(&mut *tx)
                .await
                .map_err(db_err)?;
        if another {
            return Err(ssh_error(
                ErrorKind::Conflict,
                "one_at_a_time",
                "Your assistant is already taking care of another server.",
            ));
        }
    }
    let row: Row = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "INSERT INTO agent_import_remotes (id, tenant_id, user_id, host, port, username, folder, path, public_key,
                key_version, wrapped_dek, ciphertext, expires_at, mode, freedom)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15) RETURNING {COLUMNS}"
    )))
    .bind(id)
    .bind(scope.tenant_id)
    .bind(scope.user_id)
    .bind(&host)
    .bind(i32::from(req.port))
    .bind(user)
    .bind(req.folder.as_str())
    .bind(&path)
    .bind(&public_key)
    .bind(sealed.key_version as i32)
    .bind(&sealed.wrapped_dek)
    .bind(&sealed.ciphertext)
    .bind(expires)
    .bind(req.mode.as_str())
    .bind(req.freedom.as_str())
    .fetch_one(&mut *tx)
    .await
    .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    tracing::info!(remote = %id, "ssh import key made");
    from_row(row)
}

/// The caller's imports over SSH that still have their key, newest first.
pub async fn list(tx: &mut Tx) -> Result<Vec<Remote>, Error> {
    sweep(tx).await?;
    let rows: Vec<Row> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM agent_import_remotes WHERE status IN ('waiting', 'working')
         ORDER BY created_at DESC LIMIT 20"
    )))
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    rows.into_iter().map(from_row).collect()
}

pub async fn get(tx: &mut Tx, id: Uuid) -> Result<Remote, Error> {
    let row: Option<Row> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM agent_import_remotes WHERE id = $1"
    )))
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?;
    from_row(row.ok_or_else(Error::not_found)?)
}

/// Stops waiting and deletes the key.
pub async fn cancel(db: &Db, scope: Scope, id: Uuid) -> Result<Remote, Error> {
    let mut tx = db.scoped(scope).await?;
    let current = get(&mut tx, id).await?;
    match current.status.as_str() {
        "waiting" => end(&mut tx, id, "cancelled", None, None).await?,
        "working" => end(&mut tx, id, "cancelled", None, current.import_id).await?,
        _ => {}
    }
    let out = get(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(out)
}

async fn end(
    tx: &mut Tx,
    id: Uuid,
    status: &str,
    error: Option<&str>,
    import: Option<Uuid>,
) -> Result<(), Error> {
    sqlx::query(
        "UPDATE agent_import_remotes SET status = $2, error = $3, import_id = $4, key_version = NULL,
                wrapped_dek = NULL, ciphertext = NULL, finished_at = now()
         WHERE id = $1",
    )
    .bind(id)
    .bind(status)
    .bind(error)
    .bind(import)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(())
}

async fn note(db: &Db, scope: Scope, id: Uuid, error: &str) {
    let r = async {
        let mut tx = db.scoped(scope).await?;
        sqlx::query("UPDATE agent_import_remotes SET error = $2 WHERE id = $1")
            .bind(id)
            .bind(error)
            .execute(&mut *tx)
            .await
            .map_err(db_err)?;
        tx.commit().await.map_err(db_err)
    }
    .await;
    if let Err(e) = r {
        tracing::warn!(remote = %id, error = %e.message, "ssh import error not recorded");
    }
}

/// A waiting import with its sealed key.
async fn waiting(db: &Db, scope: Scope, id: Uuid) -> Result<(Remote, Sealed), Error> {
    keyed(db, scope, id, "waiting").await
}

/// An import that is at `status`, with its sealed key.
async fn keyed(db: &Db, scope: Scope, id: Uuid, status: &str) -> Result<(Remote, Sealed), Error> {
    let mut tx = db.scoped(scope).await?;
    sweep(&mut tx).await?;
    let remote = get(&mut tx, id).await?;
    let sealed: (Option<i32>, Option<Vec<u8>>, Option<Vec<u8>>) =
        sqlx::query_as("SELECT key_version, wrapped_dek, ciphertext FROM agent_import_remotes WHERE id = $1")
            .bind(id)
            .fetch_one(&mut *tx)
            .await
            .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    match (remote.status.as_str(), sealed) {
        (is, (Some(v), Some(w), Some(c))) if is == status => Ok((
            remote,
            Sealed {
                key_version: u32::try_from(v).map_err(Error::internal)?,
                wrapped_dek: w,
                ciphertext: c,
            },
        )),
        _ => Err(ssh_error(
            ErrorKind::Conflict,
            "not_waiting",
            "This import is no longer waiting for its folder.",
        )),
    }
}

/// Resolves the server through the egress guard and opens a TCP connection to a checked address.
async fn connect(settings: &Settings, host: &str, port: u16) -> Result<tokio::net::TcpStream, Error> {
    let private = settings
        .private_hosts
        .contains(&format!("{}:{port}", host.to_ascii_lowercase()));
    let policy = if private {
        bragnan_net::Policy::AllowPrivate
    } else {
        bragnan_net::Policy::PublicOnly
    };
    // The guard works on URLs; the scheme only selects its HTTPS rule.
    let url = bragnan_net::Url::parse(&format!("https://{host}:{port}/"))
        .map_err(|_| Error::field("host", "invalid"))?;
    let addrs = bragnan_net::resolve_checked(&url, policy)
        .await
        .map_err(|e| match e {
            bragnan_net::NetError::Forbidden => ssh_error(
                ErrorKind::Validation,
                "not_allowed",
                "This server is on a private network the administrator has not allowed.",
            ),
            bragnan_net::NetError::Unresolvable => unreachable(),
            _ => Error::field("host", "invalid"),
        })?;
    for a in &addrs {
        if let Ok(Ok(s)) = tokio::time::timeout(CONNECT, tokio::net::TcpStream::connect(a)).await {
            return Ok(s);
        }
    }
    Err(unreachable())
}

fn unreachable() -> Error {
    ssh_error(
        ErrorKind::Validation,
        "unreachable",
        "The server could not be reached.",
    )
}

fn config() -> Arc<client::Config> {
    let mut config = client::Config::default();
    config.inactivity_timeout = Some(Duration::from_secs(120));
    Arc::new(config)
}

/// Connects and returns the server's host key, sending nothing else.
pub async fn host_key(db: &Db, settings: &Settings, scope: Scope, id: Uuid) -> Result<HostKey, Error> {
    let (remote, _) = waiting(db, scope, id).await?;
    let stream = connect(settings, &remote.host, remote.port).await?;
    let seen = Arc::new(Mutex::new(None));
    let check = Check {
        expected: None,
        seen: seen.clone(),
    };
    let _ = tokio::time::timeout(HANDSHAKE, client::connect_stream(config(), stream, check)).await;
    let key = seen.lock().ok().and_then(|mut s| s.take());
    key.ok_or_else(|| {
        ssh_error(
            ErrorKind::Validation,
            "not_ssh",
            "The server did not answer as an SSH server.",
        )
    })
}

/// Fetches the folder with the import's key from the server whose host key the person confirmed,
/// then previews it like an uploaded archive. The key is deleted once the folder is here.
pub async fn fetch(
    x: &Imports,
    settings: &Settings,
    scope: Scope,
    id: Uuid,
    confirmed: &str,
) -> Result<AgentImport, Error> {
    let (remote, sealed) = waiting(&x.db, scope, id).await?;
    if remote.mode != Mode::Simple {
        return Err(Error::field("mode", "invalid"));
    }
    let confirmed = fingerprint(confirmed)?;
    let staged =
        match tokio::time::timeout(FETCH, download(x, settings, scope, &remote, &sealed, confirmed)).await {
            Ok(Ok(s)) => s,
            Ok(Err(e)) => {
                let code = code_of(&e);
                note(&x.db, scope, id, &code).await;
                tracing::info!(remote = %id, code = %code, "ssh import fetch failed");
                return Err(e);
            }
            Err(_) => {
                note(&x.db, scope, id, "timeout").await;
                return Err(ssh_error(
                    ErrorKind::Validation,
                    "timeout",
                    "Fetching the folder took too long.",
                ));
            }
        };
    tracing::info!(remote = %id, bytes = staged.size, "ssh import folder fetched");
    let name = format!("{}@{}:{}", remote.user, remote.host, remote.path);
    let created = super::create(x, scope, &staged, Some(name)).await;
    staged.discard().await;
    let mut tx = x.db.scoped(scope).await?;
    sqlx::query("UPDATE agent_import_remotes SET host_key = $2 WHERE id = $1")
        .bind(id)
        .bind(confirmed)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    match &created {
        Ok(import) => end(&mut tx, id, "fetched", None, Some(import.id)).await?,
        Err(e) => {
            let code = e.fields.first().map(|f| f.code.as_str()).unwrap_or("failed");
            end(&mut tx, id, "failed", Some(code), None).await?;
        }
    }
    tx.commit().await.map_err(db_err)?;
    created
}

/// The fingerprint a person confirmed, when it looks like one.
fn fingerprint(confirmed: &str) -> Result<&str, Error> {
    let confirmed = confirmed.trim();
    if !confirmed.starts_with("SHA256:") || confirmed.len() > 100 {
        return Err(Error::field("host_key", "invalid"));
    }
    Ok(confirmed)
}

fn code_of(e: &Error) -> String {
    e.fields
        .first()
        .map_or_else(|| "failed".to_owned(), |f| f.code.clone())
}

async fn download(
    x: &Imports,
    settings: &Settings,
    scope: Scope,
    remote: &Remote,
    sealed: &Sealed,
    confirmed: &str,
) -> Result<bragnan_storage::Staged, Error> {
    let session = open(&x.env, settings, scope, remote, sealed, confirmed).await?;
    archive(x, settings, session, &remote.command).await
}

/// Opens a session with the import's key, on the server whose host key was confirmed.
async fn open(
    env: &Envelope,
    settings: &Settings,
    scope: Scope,
    remote: &Remote,
    sealed: &Sealed,
    confirmed: &str,
) -> Result<client::Handle<Check>, Error> {
    let stream = connect(settings, &remote.host, remote.port).await?;
    let seen = Arc::new(Mutex::new(None));
    let check = Check {
        expected: Some(confirmed.to_owned()),
        seen: seen.clone(),
    };
    let mut session =
        match tokio::time::timeout(HANDSHAKE, client::connect_stream(config(), stream, check)).await {
            Ok(Ok(s)) => s,
            Ok(Err(_)) | Err(_) => {
                let presented = seen.lock().ok().and_then(|s| s.clone());
                return Err(match presented {
                    Some(k) if k.fingerprint != confirmed => ssh_error(
                        ErrorKind::Validation,
                        "host_key_changed",
                        "The server presented another host key than the one confirmed.",
                    ),
                    Some(_) => unreachable(),
                    None => ssh_error(
                        ErrorKind::Validation,
                        "not_ssh",
                        "The server did not answer as an SSH server.",
                    ),
                });
            }
        };
    let key = {
        let seed = env.open(scope.tenant_id, remote.id, PURPOSE, sealed)?;
        let seed: &[u8; 32] = seed
            .as_slice()
            .try_into()
            .map_err(|_| Error::new(ErrorKind::Internal, "The import's key is damaged."))?;
        PrivateKey::from(Ed25519Keypair::from_seed(seed))
    };
    let auth = session
        .authenticate_publickey(&remote.user, PrivateKeyWithHashAlg::new(Arc::new(key), None))
        .await
        .map_err(|_| unreachable())?;
    if !auth.success() {
        return Err(ssh_error(
            ErrorKind::Validation,
            "key_refused",
            "The server did not accept the key: add the line to authorized_keys of this account.",
        ));
    }
    Ok(session)
}

/// What `command` writes, an archive, staged here.
async fn archive(
    x: &Imports,
    settings: &Settings,
    session: client::Handle<Check>,
    command: &str,
) -> Result<bragnan_storage::Staged, Error> {
    let channel = session.channel_open_session().await.map_err(|_| unreachable())?;
    channel.exec(true, command).await.map_err(|_| unreachable())?;
    let exit: Arc<Mutex<Option<u32>>> = Arc::new(Mutex::new(None));
    let status = exit.clone();
    let body = futures_util::stream::unfold(channel, move |mut ch| {
        let status = status.clone();
        async move {
            loop {
                match ch.wait().await {
                    Some(ChannelMsg::Data { data }) => return Some((Ok::<Bytes, std::io::Error>(data), ch)),
                    Some(ChannelMsg::ExitStatus { exit_status }) => {
                        if let Ok(mut s) = status.lock() {
                            *s = Some(exit_status);
                        }
                    }
                    Some(ChannelMsg::Close) | None => return None,
                    Some(_) => {}
                }
            }
        }
    });
    let staged = bragnan_storage::stage(&x.stores.staging_dir(), Box::pin(body), settings.max_bytes)
        .await
        .map_err(|e| match e {
            bragnan_storage::StoreError::TooLarge => ssh_error(
                ErrorKind::PayloadTooLarge,
                "too_large",
                "The folder is larger than this instance accepts.",
            ),
            _ => unreachable(),
        })?;
    let _ = session
        .disconnect(russh::Disconnect::ByApplication, "", "en")
        .await;
    let code = exit.lock().ok().and_then(|s| *s);
    // tar exits with 1 when a file changed while it was read: the archive is
    // still whole, and a database caught half written is told when it is read.
    if !matches!(code, Some(0 | 1)) || staged.size == 0 {
        staged.discard().await;
        return Err(ssh_error(
            ErrorKind::Validation,
            "remote_failed",
            "The folder could not be archived on the server (is the path right?).",
        ));
    }
    Ok(staged)
}

// ── The assistant takes care of it (ADR-0181) ───────────────────────────────

/// The instance's part in what the assistant does on a server.
#[derive(Clone)]
pub struct Access {
    pub stores: Arc<bragnan_files::Stores>,
    pub env: Envelope,
    pub mode: bragnan_core::config::Mode,
    pub limits: bragnan_files::Limits,
    /// Private servers named by the administrator.
    pub private_hosts: Vec<String>,
    pub max_upload: u64,
}

impl Access {
    pub fn from_config(
        cfg: &bragnan_core::config::Config,
        env: Envelope,
        stores: Arc<bragnan_files::Stores>,
    ) -> Self {
        Self {
            stores,
            env,
            mode: cfg.mode,
            limits: bragnan_files::Limits {
                default_quota: cfg.files.default_quota_bytes,
                scanning: cfg.files.clamav_addr.is_some(),
            },
            private_hosts: cfg.import_ssh_private_hosts.clone(),
            max_upload: cfg.files.max_upload_bytes,
        }
    }

    pub fn imports(&self, db: &Db) -> Imports {
        Imports {
            db: db.clone(),
            stores: self.stores.clone(),
            env: self.env.clone(),
            mode: self.mode,
            limits: self.limits,
        }
    }

    fn settings(&self) -> Settings {
        Settings {
            private_hosts: self.private_hosts.clone(),
            max_bytes: super::largest(self.max_upload, &self.stores.staging_dir()),
        }
    }
}

/// Checks that the server lets the key in and that it is the one the person confirmed, then lets the assistant work
/// there: the request is made next, and takes the import with [`give`].
pub async fn begin(
    db: &Db,
    env: &Envelope,
    settings: &Settings,
    scope: Scope,
    id: Uuid,
    confirmed: &str,
) -> Result<Remote, Error> {
    let (remote, sealed) = waiting(db, scope, id).await?;
    if remote.mode != Mode::Assistant {
        return Err(Error::field("mode", "invalid"));
    }
    let confirmed = fingerprint(confirmed)?;
    match open(env, settings, scope, &remote, &sealed, confirmed).await {
        Ok(session) => {
            let _ = session
                .disconnect(russh::Disconnect::ByApplication, "", "en")
                .await;
        }
        Err(e) => {
            note(db, scope, id, &code_of(&e)).await;
            return Err(e);
        }
    }
    let mut tx = db.scoped(scope).await?;
    sqlx::query(
        "UPDATE agent_import_remotes SET host_key = $2, error = NULL WHERE id = $1 AND status = 'waiting'",
    )
    .bind(id)
    .bind(confirmed)
    .execute(&mut *tx)
    .await
    .map_err(db_err)?;
    let out = get(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(out)
}

/// Gives a server whose key was checked to a conversation, with the request that starts there.
pub async fn give(tx: &mut Tx, id: Uuid, conversation: Uuid) -> Result<(), Error> {
    let given = sqlx::query(
        "UPDATE agent_import_remotes SET status = 'working', conversation_id = $2
         WHERE id = $1 AND status = 'waiting' AND mode = 'assistant' AND host_key IS NOT NULL
           AND NOT EXISTS (SELECT 1 FROM agent_import_remotes o WHERE o.status = 'working')",
    )
    .bind(id)
    .bind(conversation)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?
    .rows_affected();
    if given == 0 {
        return Err(ssh_error(
            ErrorKind::Conflict,
            "not_waiting",
            "This import is no longer waiting for its folder.",
        ));
    }
    Ok(())
}

/// The server a conversation takes care of, while it has its key.
pub async fn of_conversation(tx: &mut Tx, conversation: Uuid) -> Result<Option<Remote>, Error> {
    sweep(tx).await?;
    let row: Option<Row> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM agent_import_remotes WHERE conversation_id = $1 AND status = 'working'"
    )))
    .bind(conversation)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?;
    row.map(from_row).transpose()
}

/// The server the request `run` takes care of: the one of its conversation, and of no other.
pub async fn of_run(db: &Db, scope: Scope, run: Uuid) -> Result<Option<Remote>, Error> {
    let mut tx = db.scoped(scope).await?;
    let conversation: Option<Uuid> =
        sqlx::query_scalar("SELECT conversation_id FROM runs WHERE id = $1 AND parent_run_id IS NULL")
            .bind(run)
            .fetch_optional(&mut *tx)
            .await
            .map_err(db_err)?;
    let found = match conversation {
        Some(c) => of_conversation(&mut tx, c).await?,
        None => None,
    };
    tx.commit().await.map_err(db_err)?;
    Ok(found)
}

/// The assistant is done, or the person stops it: the key is deleted.
pub async fn leave(db: &Db, scope: Scope, remote: &Remote) -> Result<(), Error> {
    let mut tx = db.scoped(scope).await?;
    end(&mut tx, remote.id, "finished", None, remote.import_id).await?;
    tx.commit().await.map_err(db_err)
}

/// What a command answered.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Heard {
    pub out: Vec<u8>,
    pub err: Vec<u8>,
    /// It said more than what is kept.
    pub cut: bool,
    /// `None`: it did not end by itself.
    pub code: Option<u32>,
}

/// Counts one more command, or refuses it: there is an end to them.
async fn count(db: &Db, scope: Scope, id: Uuid) -> Result<(), Error> {
    let mut tx = db.scoped(scope).await?;
    let counted = sqlx::query(
        "UPDATE agent_import_remotes SET commands = commands + 1
         WHERE id = $1 AND status = 'working' AND commands < $2",
    )
    .bind(id)
    .bind(MAX_COMMANDS)
    .execute(&mut *tx)
    .await
    .map_err(db_err)?
    .rows_affected();
    tx.commit().await.map_err(db_err)?;
    if counted == 0 {
        return Err(ssh_error(
            ErrorKind::Conflict,
            "too_many_commands",
            "No more commands may be run on this server. Finish with what is known, and tell the person.",
        ));
    }
    Ok(())
}

/// Runs one command there. It is stopped, here and there, after `limit` or when `stop` is heard.
#[allow(clippy::too_many_arguments)]
pub async fn run(
    db: &Db,
    access: &Access,
    scope: Scope,
    id: Uuid,
    line: &str,
    input: Option<&str>,
    limit: Duration,
    stop: &tokio_util::sync::CancellationToken,
) -> Result<Heard, Error> {
    let (remote, sealed) = keyed(db, scope, id, "working").await?;
    count(db, scope, id).await?;
    let confirmed = remote.host_key.clone().unwrap_or_default();
    let session = open(
        &access.env,
        &access.settings(),
        scope,
        &remote,
        &sealed,
        &confirmed,
    )
    .await?;
    let mut channel = session.channel_open_session().await.map_err(|_| unreachable())?;
    channel.exec(true, line).await.map_err(|_| unreachable())?;
    if let Some(text) = input {
        channel.data(text.as_bytes()).await.map_err(|_| unreachable())?;
    }
    channel.eof().await.map_err(|_| unreachable())?;
    let mut heard = Heard::default();
    let listening = async {
        while let Some(message) = channel.wait().await {
            let (to, data) = match message {
                ChannelMsg::Data { data } => (&mut heard.out, data),
                ChannelMsg::ExtendedData { data, .. } => (&mut heard.err, data),
                ChannelMsg::ExitStatus { exit_status } => {
                    heard.code = Some(exit_status);
                    continue;
                }
                ChannelMsg::Close => break,
                _ => continue,
            };
            let room = HEARD.saturating_sub(to.len());
            heard.cut |= data.len() > room;
            to.extend_from_slice(&data[..data.len().min(room)]);
        }
    };
    let ended = tokio::select! {
        () = listening => true,
        () = tokio::time::sleep(limit) => false,
        () = stop.cancelled() => false,
    };
    if !ended {
        // Its own time limit there ends it too, should this not be heard.
        let _ = channel.signal(russh::Sig::KILL).await;
        let _ = channel.close().await;
    }
    let _ = session
        .disconnect(russh::Disconnect::ByApplication, "", "en")
        .await;
    Ok(heard)
}

/// A folder to bring, and how it is reached.
#[derive(Debug, Clone, Default)]
pub struct Bring {
    pub folder: String,
    /// The assistant it is of, when it is known: what is its own program stays there.
    pub platform: Option<super::Platform>,
    /// The container it is in, when the assistant runs in one.
    pub inside: Option<Inside>,
}

/// A container of the old server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Inside {
    pub container: String,
    /// The account reaches Docker with `sudo`, without a password.
    pub as_root: bool,
}

impl Inside {
    /// The words before a program that runs in the container.
    pub fn words(&self) -> Result<Vec<String>, Error> {
        if !super::commands::container_name(&self.container) {
            return Err(Error::field("container", "invalid"));
        }
        let sudo: &[&str] = if self.as_root { &["sudo", "-n"] } else { &[] };
        Ok(sudo
            .iter()
            .chain(&["docker", "exec", self.container.as_str()])
            .map(|w| (*w).to_owned())
            .collect())
    }
}

impl Bring {
    /// Where it is, as a person reads it, and the command that archives it.
    fn command(&self) -> Result<(String, String), Error> {
        let (path, command) = command_for(Folder::Path, Some(&self.folder), self.platform)?;
        let Some(inside) = &self.inside else {
            return Ok((path, command));
        };
        // From where a program starts in a container, `~` says nothing.
        if !path.starts_with('/') {
            return Err(Error::field("path", "invalid"));
        }
        Ok((
            format!("{}:{path}", inside.container),
            format!("{} {command}", inside.words()?.join(" ")),
        ))
    }
}

/// Brings a folder from the server and previews it, whatever assistant it is from. Nothing is imported yet.
pub async fn bring(
    db: &Db,
    access: &Access,
    scope: Scope,
    id: Uuid,
    what: &Bring,
) -> Result<AgentImport, Error> {
    let x = &access.imports(db);
    let (path, command) = what.command()?;
    let (remote, sealed) = keyed(&x.db, scope, id, "working").await?;
    count(&x.db, scope, id).await?;
    let confirmed = remote.host_key.clone().unwrap_or_default();
    let settings = access.settings();
    let session = open(&x.env, &settings, scope, &remote, &sealed, &confirmed).await?;
    let staged = tokio::time::timeout(FETCH, archive(x, &settings, session, &command))
        .await
        .map_err(|_| {
            ssh_error(
                ErrorKind::Validation,
                "timeout",
                "Fetching the folder took too long.",
            )
        })??;
    let name = format!("{}@{}:{path}", remote.user, remote.host);
    let created = super::create_any(x, scope, &staged, Some(name)).await;
    staged.discard().await;
    let import = created?;
    let mut tx = x.db.scoped(scope).await?;
    sqlx::query("UPDATE agent_import_remotes SET import_id = $2 WHERE id = $1 AND status = 'working'")
        .bind(id)
        .bind(import.id)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    // The conversation that brought it goes on with it.
    sqlx::query(
        "UPDATE agent_imports SET conversation_id =
             (SELECT conversation_id FROM agent_import_remotes WHERE id = $1) WHERE id = $2",
    )
    .bind(id)
    .bind(import.id)
    .execute(&mut *tx)
    .await
    .map_err(db_err)?;
    let import = super::get(&mut tx, import.id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(import)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;

    #[test]
    fn known_folders_and_paths_become_one_safe_command() {
        let c = |f, p| {
            folder_command(f, p)
                .map(|(shown, command)| {
                    let words: Vec<&str> = command
                        .split(' ')
                        .filter(|w| !w.starts_with("--exclude='"))
                        .collect();
                    (shown, words.join(" "))
                })
                .map_err(|e| e.fields[0].code.clone())
        };
        assert_eq!(
            c(Folder::Openclaw, None).unwrap(),
            ("~/.openclaw".into(), "tar -czf - '.openclaw'".into())
        );
        assert_eq!(c(Folder::ClaudeCode, None).unwrap().1, "tar -czf - '.claude'");
        // The program and its older copies stay there, wherever the folder is.
        for path in ["~/.hermes", "/srv/bots/.hermes"] {
            let (_, command) = folder_command(Folder::Path, Some(path)).unwrap();
            for left in ["node_modules", ".hermes/hermes-agent", ".hermes/backups"] {
                assert!(command.contains(&format!("--exclude='{left}' ")), "{command}");
            }
        }
        assert!(
            !folder_command(Folder::Path, Some("/srv/agent"))
                .unwrap()
                .1
                .contains("agent/")
        );
        assert_eq!(
            c(Folder::Path, Some("~/bots/ada/.hermes/")).unwrap(),
            (
                "~/bots/ada/.hermes".into(),
                "tar -czf - -C 'bots/ada' '.hermes'".into()
            )
        );
        assert_eq!(
            c(Folder::Path, Some("/srv/agent")).unwrap(),
            ("/srv/agent".into(), "tar -czf - -C '/srv' 'agent'".into())
        );
        assert_eq!(
            c(Folder::Path, Some("/data")).unwrap().1,
            "tar -czf - -C '/' 'data'"
        );
        for bad in [
            "",
            "~",
            "~/",
            "/",
            "../etc",
            "~/a/../../etc",
            "a'; rm -rf ~ '",
            "a\"b",
            "a\nb",
            "-rf",
            "a/-x",
            "a//b",
            "$(id)",
            "`id`",
            "a\\b",
        ] {
            assert_eq!(c(Folder::Path, Some(bad)), Err("invalid".into()), "{bad:?}");
        }
    }

    #[test]
    fn a_folder_in_a_container_is_archived_from_inside_it() {
        let bring = |folder: &str, container: &str, as_root| {
            Bring {
                folder: folder.into(),
                platform: Some(super::super::Platform::Hermes),
                inside: Some(Inside {
                    container: container.into(),
                    as_root,
                }),
            }
            .command()
        };
        let (shown, command) = bring("/opt/data", "hermes-1", true).unwrap();
        assert_eq!(shown, "hermes-1:/opt/data");
        assert!(
            command.starts_with("sudo -n docker exec hermes-1 tar --exclude="),
            "{command}"
        );
        assert!(
            command.contains("--exclude='data/installs' ") && command.ends_with("-czf - -C '/opt' 'data'")
        );
        assert!(
            bring("/opt/data", "hermes-1", false)
                .unwrap()
                .1
                .starts_with("docker exec hermes-1 tar ")
        );
        for (folder, container) in [
            ("~/.hermes", "hermes"),
            ("/opt/data", "-it"),
            ("/opt/data", "a b"),
            ("/opt/data", "a;id"),
        ] {
            assert!(bring(folder, container, false).is_err(), "{folder} {container}");
        }
    }

    #[test]
    fn the_authorized_line_is_restricted_expiring_and_forced() {
        let at = time::macros::datetime!(2026-12-15 09:05 UTC);
        let line = authorized_line("ssh-ed25519 AAAAC3Nza x", "tar -czf - '.hermes'", at);
        assert_eq!(
            line,
            "restrict,expiry-time=\"202612150905Z\",command=\"tar -czf - '.hermes'\" ssh-ed25519 AAAAC3Nza x"
        );
        assert_eq!(
            open_line("ssh-ed25519 AAAAC3Nza x", at),
            "restrict,expiry-time=\"202612150905Z\" ssh-ed25519 AAAAC3Nza x"
        );
    }

    #[test]
    fn hosts_and_users_are_plain_names() {
        for ok in ["old.example.com", "203.0.113.7", "[2001:db8::1]", "box-1"] {
            assert!(valid_host(ok), "{ok}");
        }
        for bad in ["", "-oProxyCommand=x", "a b", "user@host", "host/path", "h;x"] {
            assert!(!valid_host(bad), "{bad}");
        }
        for ok in ["ada", "ada.l", "svc_bot-1"] {
            assert!(valid_user(ok), "{ok}");
        }
        for bad in ["", "-l", "a b", "root;id", "a@b"] {
            assert!(!valid_user(bad), "{bad}");
        }
    }
}
