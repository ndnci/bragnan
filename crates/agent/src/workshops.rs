//! A person's workshop (ADR-0090): what Bragnan knows about it, and what can be done to it. The
//! home itself is at the sandbox's controller, named by the workshop's id; it is created the first
//! time it is opened.

use std::collections::HashMap;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use bragnan_core::error::{Error, ErrorKind};
use bragnan_core::ids::new_id;
use bragnan_db::{Db, Scope, Tx, db_err, sqlx};
use bragnan_files::{Download, Stores};
use bragnan_queue::{NewJob, Queue};
use bragnan_sandbox::asking::Answers;
use bragnan_sandbox::client::SandboxClient;
use bragnan_sandbox::workshop::{OpenRequest, Reach, SNAPSHOTS};
use bragnan_sandbox::{RunRequest, RunResult};
use bragnan_storage::stage::{Staged, stage};
use futures_util::{StreamExt, stream};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

/// The job that does what the person asked from the screen: it can take minutes.
pub const WORK_KIND: &str = "workshop.work";
/// An installation made soon after a snapshot does not need another one.
const FRESH: Duration = Duration::minutes(10);
/// After this long, work that never ended is taken for lost.
const LOST: Duration = Duration::minutes(45);
/// Attempts at installing again: downloads already made are kept between them.
const ATTEMPTS: usize = 4;
/// Packages of one installation, as the driver limits them.
const AT_ONCE: usize = 50;

pub const OFFLINE: OpenRequest = OpenRequest {
    reach: Reach::Nothing,
    allow: None,
    out: None,
    kits: Vec::new(),
    software_of: None,
};
const REGISTRIES: OpenRequest = OpenRequest {
    reach: Reach::Registries,
    allow: None,
    out: None,
    kits: Vec::new(),
    software_of: None,
};

/// Where software comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, sqlx::Type, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "text", rename_all = "snake_case")]
#[schema(as = WorkshopSource)]
pub enum Source {
    /// PyPI.
    Python,
    /// npm.
    Node,
    /// conda-forge.
    System,
}

impl Source {
    pub const ALL: [Source; 3] = [Source::Python, Source::Node, Source::System];

    pub fn as_str(self) -> &'static str {
        match self {
            Source::Python => "python",
            Source::Node => "node",
            Source::System => "system",
        }
    }

    pub fn registry(self) -> &'static str {
        match self {
            Source::Python => "PyPI",
            Source::Node => "npm",
            Source::System => "conda-forge",
        }
    }

    /// The name of a package, without the version or the extras it was asked with.
    pub fn base(self, spec: &str) -> String {
        let name = match self {
            Source::Node => match spec.char_indices().skip(1).find(|(_, c)| *c == '@') {
                Some((at, _)) => &spec[..at],
                None => spec,
            },
            Source::Python | Source::System => spec
                .split(['=', '<', '>', '!', '~', '[', ' '])
                .next()
                .unwrap_or_default(),
        };
        match self {
            // The same package on PyPI, however it is written.
            Source::Python => name.to_lowercase().replace(['_', '.'], "-"),
            _ => name.to_owned(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, sqlx::FromRow, utoipa::ToSchema)]
#[schema(as = WorkshopPackage)]
pub struct Package {
    pub source: Source,
    pub name: String,
    /// As it was asked for, its version included.
    pub spec: String,
    /// The request that installed it.
    #[serde(default)]
    pub run_id: Option<Uuid>,
    #[serde(with = "time::serde::rfc3339", default = "epoch")]
    #[schema(required = true)]
    pub installed_at: OffsetDateTime,
}

fn epoch() -> OffsetDateTime {
    OffsetDateTime::UNIX_EPOCH
}

/// What the person may ask from the screen.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(tag = "action", rename_all = "snake_case")]
#[schema(as = WorkshopWork)]
pub enum Work {
    Uninstall {
        source: Source,
        name: String,
    },
    Snapshot,
    Restore {
        snapshot: String,
    },
    /// Everything on the list, for a home that was lost (a new server, a backup put back).
    Reinstall,
    /// Deletes the home and its snapshots.
    Reset,
}

impl Work {
    fn as_str(&self) -> &'static str {
        match self {
            Work::Uninstall { .. } => "uninstall",
            Work::Snapshot => "snapshot",
            Work::Restore { .. } => "restore",
            Work::Reinstall => "reinstall",
            Work::Reset => "reset",
        }
    }
}

/// A workshop as Bragnan knows it.
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct Workshop {
    pub id: Uuid,
    pub work: Option<String>,
    pub work_since: Option<OffsetDateTime>,
    pub work_error: Option<String>,
    pub created_at: OffsetDateTime,
}

impl Workshop {
    /// What is being done now, as asked from the screen.
    pub fn working(&self) -> Option<&str> {
        let since = self.work_since?;
        (OffsetDateTime::now_utc() - since < LOST)
            .then_some(self.work.as_deref())
            .flatten()
    }
}

/// A snapshot of the home.
#[derive(Debug, Clone, PartialEq, Serialize, utoipa::ToSchema)]
#[schema(as = WorkshopSnapshot)]
pub struct Snapshot {
    pub name: String,
    pub bytes: u64,
    /// What was about to be installed; empty when the person asked for it.
    pub before: Vec<String>,
    /// How many packages were installed then.
    pub packages: usize,
    #[serde(with = "time::serde::rfc3339::option")]
    pub created_at: Option<OffsetDateTime>,
}

/// What the home holds, measured now.
#[derive(Debug, Clone, Default, PartialEq, Serialize, utoipa::ToSchema)]
#[schema(as = WorkshopSpace)]
pub struct Space {
    pub used_bytes: u64,
    /// The home may not hold more.
    pub limit_bytes: u64,
    /// Newest first; they are kept beside the home and do not count in what it holds.
    pub snapshots: Vec<Snapshot>,
}

pub async fn get(tx: &mut Tx) -> Result<Option<Workshop>, Error> {
    sqlx::query_as("SELECT id, work, work_since, work_error, created_at FROM workshops")
        .fetch_optional(&mut **tx)
        .await
        .map_err(db_err)
}

/// The person's workshop, created when they have none.
pub async fn ensure(tx: &mut Tx, scope: Scope) -> Result<Workshop, Error> {
    sqlx::query(
        "INSERT INTO workshops (id, tenant_id, user_id) VALUES ($1, $2, $3)
         ON CONFLICT (user_id) DO NOTHING",
    )
    .bind(new_id())
    .bind(scope.tenant_id)
    .bind(scope.user_id)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    get(tx).await?.ok_or_else(none)
}

fn none() -> Error {
    Error::new(ErrorKind::NotFound, "There is no workshop yet.")
}

pub async fn packages(tx: &mut Tx) -> Result<Vec<Package>, Error> {
    sqlx::query_as(
        "SELECT source, name, spec, run_id, installed_at FROM workshop_packages
         ORDER BY installed_at DESC, source, name",
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

/// A workshop and the controller that holds its home.
pub struct Bench<'a> {
    pub db: &'a Db,
    pub client: &'a SandboxClient,
    pub scope: Scope,
}

/// How an installation went, as its program reported it.
pub struct Installed {
    pub result: Value,
    /// The snapshot taken just before, when one was.
    pub snapshot: Option<String>,
}

impl Installed {
    pub fn ok(&self) -> bool {
        self.result["exit_code"].as_i64() == Some(0)
    }

    pub fn timed_out(&self) -> bool {
        self.result["timed_out"].as_bool() == Some(true)
    }
}

impl Bench<'_> {
    async fn tx(&self) -> Result<Tx, Error> {
        self.db.scoped(self.scope).await
    }

    /// The person's workshop, created the first time.
    pub async fn workshop(&self) -> Result<Workshop, Error> {
        let mut tx = self.tx().await?;
        let w = ensure(&mut tx, self.scope).await?;
        tx.commit().await.map_err(db_err)?;
        Ok(w)
    }

    /// One request to the driver of the workshop.
    /// The instance's kits are always there, read-only (ADR-0100).
    pub async fn call(&self, open: &OpenRequest, method: &str, params: &Value) -> Result<Value, Error> {
        let (id, open) = self.opened(open).await?;
        self.client.workshop_call(id, &open, method, params).await
    }

    /// The person's workshop, and how it is opened with the instance's kits.
    pub async fn opened(&self, open: &OpenRequest) -> Result<(Uuid, OpenRequest), Error> {
        let w = self.workshop().await?;
        let kits = crate::kits::folders(self.db).await?;
        Ok((w.id, OpenRequest { kits, ..open.clone() }))
    }

    /// Runs the program of an automation beside the workshop (ADR-0234): `home` holds what it keeps.
    /// `answers`: who answers it while it runs, when it uses Bragnan (ADR-0290).
    pub async fn beside(
        &self,
        home: Uuid,
        req: &RunRequest,
        answers: Option<&dyn Answers>,
    ) -> Result<RunResult, Error> {
        let w = self.workshop().await?;
        let kits = crate::kits::folders(self.db).await?;
        self.client
            .run_beside_workshop(home, w.id, kits, req, answers)
            .await
    }

    /// Archives the home. `before`: what is about to be installed.
    pub async fn snapshot(&self, before: &[String]) -> Result<String, Error> {
        let w = self.workshop().await?;
        let name = snapshot_name(OffsetDateTime::now_utc());
        self.client.snapshot_workshop(w.id, &name).await?;
        let mut tx = self.tx().await?;
        let installed = packages(&mut tx).await?;
        sqlx::query(
            "INSERT INTO workshop_snapshots (workshop_id, tenant_id, user_id, name, before, packages)
             VALUES ($1, $2, $3, $4, $5, $6) ON CONFLICT (workshop_id, name) DO NOTHING",
        )
        .bind(w.id)
        .bind(self.scope.tenant_id)
        .bind(self.scope.user_id)
        .bind(&name)
        .bind(before)
        .bind(json!(installed))
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
        // The controller keeps the latest only.
        sqlx::query(
            "DELETE FROM workshop_snapshots WHERE name NOT IN
                (SELECT name FROM workshop_snapshots ORDER BY name DESC LIMIT $1)",
        )
        .bind(SNAPSHOTS as i64)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
        tx.commit().await.map_err(db_err)?;
        Ok(name)
    }

    /// Whether the latest snapshot is recent enough for another installation.
    async fn saved_lately(&self) -> Result<bool, Error> {
        let mut tx = self.tx().await?;
        let last: Option<OffsetDateTime> =
            sqlx::query_scalar("SELECT max(created_at) FROM workshop_snapshots")
                .fetch_one(&mut *tx)
                .await
                .map_err(db_err)?;
        tx.commit().await.map_err(db_err)?;
        Ok(last.is_some_and(|at| OffsetDateTime::now_utc() - at < FRESH))
    }

    /// Installs packages, after a snapshot of what is there. The list is updated when it worked.
    pub async fn install(
        &self,
        source: Source,
        specs: &[String],
        run_id: Option<Uuid>,
    ) -> Result<Installed, Error> {
        // Nothing to bring back in a home that was never used.
        let used = self.space().await?.used_bytes > 64 * 1024;
        let snapshot = if used && !self.saved_lately().await? {
            Some(self.snapshot(specs).await?)
        } else {
            None
        };
        let params = json!({ "source": source, "packages": specs });
        let result = self.call(&REGISTRIES, "install", &params).await?;
        let done = Installed { result, snapshot };
        if done.ok() {
            let w = self.workshop().await?;
            let mut tx = self.tx().await?;
            for spec in specs {
                sqlx::query(
                    "INSERT INTO workshop_packages (workshop_id, tenant_id, user_id, source, name, spec, run_id)
                     VALUES ($1, $2, $3, $4, $5, $6, $7)
                     ON CONFLICT (workshop_id, source, name) DO UPDATE
                     SET spec = excluded.spec, run_id = excluded.run_id, installed_at = now()",
                )
                .bind(w.id)
                .bind(self.scope.tenant_id)
                .bind(self.scope.user_id)
                .bind(source)
                .bind(source.base(spec))
                .bind(spec)
                .bind(run_id)
                .execute(&mut *tx)
                .await
                .map_err(db_err)?;
            }
            tx.commit().await.map_err(db_err)?;
        }
        Ok(done)
    }

    /// Uninstalls packages, without network.
    pub async fn uninstall(&self, source: Source, names: &[String]) -> Result<Value, Error> {
        let names: Vec<String> = names.iter().map(|n| source.base(n)).collect();
        let params = json!({ "source": source, "packages": names });
        let result = self.call(&OFFLINE, "uninstall", &params).await?;
        if result["exit_code"].as_i64() == Some(0) {
            let mut tx = self.tx().await?;
            sqlx::query("DELETE FROM workshop_packages WHERE source = $1 AND name = ANY($2)")
                .bind(source)
                .bind(&names)
                .execute(&mut *tx)
                .await
                .map_err(db_err)?;
            tx.commit().await.map_err(db_err)?;
        }
        Ok(result)
    }

    /// Puts the home, and the list of what is installed, back as they were.
    pub async fn restore(&self, name: &str) -> Result<(), Error> {
        let w = self.workshop().await?;
        let mut tx = self.tx().await?;
        let then: Option<Value> =
            sqlx::query_scalar("SELECT packages FROM workshop_snapshots WHERE name = $1")
                .bind(name)
                .fetch_optional(&mut *tx)
                .await
                .map_err(db_err)?;
        tx.commit().await.map_err(db_err)?;
        let then = then.ok_or_else(|| Error::new(ErrorKind::NotFound, "There is no such snapshot."))?;
        self.client.restore_workshop(w.id, name).await?;
        let mut tx = self.tx().await?;
        sqlx::query("DELETE FROM workshop_packages")
            .execute(&mut *tx)
            .await
            .map_err(db_err)?;
        sqlx::query(
            "INSERT INTO workshop_packages (workshop_id, tenant_id, user_id, source, name, spec, run_id, installed_at)
             SELECT $1, $2, $3, p.source, p.name, p.spec,
                    (SELECT r.id FROM runs r WHERE r.id = p.run_id), p.installed_at
             FROM jsonb_to_recordset($4) AS p(source text, name text, spec text, run_id uuid, installed_at timestamptz)",
        )
        .bind(w.id)
        .bind(self.scope.tenant_id)
        .bind(self.scope.user_id)
        .bind(then)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
        tx.commit().await.map_err(db_err)
    }

    /// Installs everything on the list again.
    async fn reinstall(&self) -> Result<(), Error> {
        let mut tx = self.tx().await?;
        let all = packages(&mut tx).await?;
        tx.commit().await.map_err(db_err)?;
        for source in Source::ALL {
            let specs: Vec<(String, Option<Uuid>)> = all
                .iter()
                .filter(|p| p.source == source)
                .map(|p| (p.spec.clone(), p.run_id))
                .collect();
            for some in specs.chunks(AT_ONCE) {
                let names: Vec<String> = some.iter().map(|(s, _)| s.clone()).collect();
                let mut tries = 0;
                loop {
                    tries += 1;
                    let params = json!({ "source": source, "packages": names });
                    let result = self.call(&REGISTRIES, "install", &params).await?;
                    if result["exit_code"].as_i64() == Some(0) {
                        break;
                    }
                    if result["timed_out"].as_bool() != Some(true) || tries == ATTEMPTS {
                        return Err(Error::new(ErrorKind::Validation, end_of(&result)));
                    }
                }
            }
        }
        Ok(())
    }

    /// Deletes the home, its snapshots and the list. The next use starts a new workshop.
    pub async fn reset(&self) -> Result<(), Error> {
        let mut tx = self.tx().await?;
        sqlx::query("DELETE FROM workshops")
            .execute(&mut *tx)
            .await
            .map_err(db_err)?;
        tx.commit().await.map_err(db_err)?;
        remove_homes(self.db, self.client).await
    }

    /// What the home holds now, and its snapshots. Never creates anything.
    pub async fn space(&self) -> Result<Space, Error> {
        let mut tx = self.tx().await?;
        let w = get(&mut tx).await?;
        let known: Vec<(String, Vec<String>, i32, OffsetDateTime)> = sqlx::query_as(
            "SELECT name, before, jsonb_array_length(packages), created_at FROM workshop_snapshots",
        )
        .fetch_all(&mut *tx)
        .await
        .map_err(db_err)?;
        tx.commit().await.map_err(db_err)?;
        let Some(w) = w else {
            return Ok(Space::default());
        };
        let usage = self.client.workshop_usage(w.id).await?;
        let mut known: HashMap<String, _> = known.into_iter().map(|(n, b, p, at)| (n, (b, p, at))).collect();
        Ok(Space {
            used_bytes: usage.used_bytes,
            limit_bytes: usage.limit_bytes,
            snapshots: usage
                .snapshots
                .into_iter()
                // One Bragnan knows nothing about cannot be put back with its list.
                .filter_map(|s| {
                    let (before, packages, at) = known.remove(&s.name)?;
                    Some(Snapshot {
                        name: s.name,
                        bytes: s.bytes,
                        before,
                        packages: usize::try_from(packages).unwrap_or_default(),
                        created_at: Some(at),
                    })
                })
                .collect(),
        })
    }

    async fn perform(&self, work: &Work) -> Result<(), Error> {
        match work {
            Work::Uninstall { source, name } => {
                let result = self.uninstall(*source, std::slice::from_ref(name)).await?;
                if result["exit_code"].as_i64() == Some(0) {
                    Ok(())
                } else {
                    Err(Error::new(ErrorKind::Validation, end_of(&result)))
                }
            }
            Work::Snapshot => self.snapshot(&[]).await.map(|_| ()),
            Work::Restore { snapshot } => self.restore(snapshot).await,
            Work::Reinstall => self.reinstall().await,
            Work::Reset => self.reset().await,
        }
    }

    /// Does what [`ask`] recorded, and writes down how it ended.
    pub async fn work(&self, work: &Work) -> Result<(), Error> {
        let done = self.perform(work).await;
        let error = done
            .err()
            .map(|e| e.message.chars().take(2000).collect::<String>());
        let mut tx = self.tx().await?;
        sqlx::query("UPDATE workshops SET work = NULL, work_since = NULL, work_error = $1")
            .bind(error)
            .execute(&mut *tx)
            .await
            .map_err(db_err)?;
        tx.commit().await.map_err(db_err)
    }
}

/// The end of what a failed program wrote: where its reason is.
pub fn end_of(result: &Value) -> String {
    if result["timed_out"].as_bool() == Some(true) {
        return "It took too long and was stopped.".into();
    }
    let text = [&result["stderr"], &result["stdout"]]
        .into_iter()
        .filter_map(Value::as_str)
        .map(str::trim)
        .find(|s| !s.is_empty())
        .unwrap_or("It failed without saying why.");
    let skip = text.chars().count().saturating_sub(600);
    text.chars().skip(skip).collect()
}

/// `20261220-081500`: sorted by time.
fn snapshot_name(at: OffsetDateTime) -> String {
    format!(
        "{:04}{:02}{:02}-{:02}{:02}{:02}",
        at.year(),
        u8::from(at.month()),
        at.day(),
        at.hour(),
        at.minute(),
        at.second()
    )
}

/// Records what the person asks from the screen and queues it. One thing at a time.
pub async fn ask(tx: &mut Tx, scope: Scope, work: &Work) -> Result<(), Error> {
    let free = sqlx::query(
        "UPDATE workshops SET work = $1, work_since = now(), work_error = NULL
         WHERE work IS NULL OR work_since < now() - make_interval(secs => $2)",
    )
    .bind(work.as_str())
    .bind(LOST.as_seconds_f64())
    .execute(&mut **tx)
    .await
    .map_err(db_err)?
    .rows_affected();
    if free == 0 {
        return Err(match get(tx).await? {
            None => none(),
            Some(_) => Error::new(
                ErrorKind::Conflict,
                "The workshop is busy: wait for it to finish.",
            ),
        });
    }
    let job = NewJob::new(
        "default",
        WORK_KIND,
        json!({ "user_id": scope.user_id, "work": work }),
    )
    .tenant(scope.tenant_id)
    .priority(5)
    .max_attempts(1);
    Queue::enqueue_in(tx, job).await?;
    Ok(())
}

/// Largest file copied in or out.
pub const MAX_COPY: u64 = 512 * 1024 * 1024;
/// Parts a file is copied in; the driver reads at most 2 MB at a time.
const PART: usize = 2 * 1024 * 1024;

/// A workshop opened one way, for the files copied in and out.
pub struct Opened<'a> {
    pub client: &'a SandboxClient,
    pub id: Uuid,
    pub open: &'a OpenRequest,
}

impl Opened<'_> {
    pub async fn call(&self, method: &str, params: &Value) -> Result<Value, Error> {
        self.client
            .workshop_call(self.id, self.open, method, params)
            .await
    }

    /// Writes a small file.
    pub async fn write(&self, path: &str, bytes: &[u8]) -> Result<(), Error> {
        self.part(path, false, bytes).await
    }

    async fn part(&self, path: &str, append: bool, bytes: &[u8]) -> Result<(), Error> {
        let params = json!({ "path": path, "append": append, "content_base64": STANDARD.encode(bytes) });
        self.call("write", &params).await.map(drop)
    }

    /// Copies a file of Files to `path`.
    pub async fn bring(&self, db: &Db, stores: &Stores, d: &Download, path: &str) -> Result<(), Error> {
        let unreadable = || Error::new(ErrorKind::Unavailable, "The file could not be read from Files.");
        let mut body = bragnan_files::open(stores, db.system(), d)
            .await
            .map_err(|_| unreadable())?;
        let mut part = Vec::with_capacity(PART);
        let mut append = false;
        loop {
            let chunk = body.next().await.transpose().map_err(|_| unreadable())?;
            let last = chunk.is_none();
            part.extend_from_slice(&chunk.unwrap_or_default());
            while part.len() >= PART || (last && (!part.is_empty() || !append)) {
                let now: Vec<u8> = part.drain(..part.len().min(PART)).collect();
                self.part(path, append, &now).await?;
                append = true;
            }
            if last {
                return Ok(());
            }
        }
    }

    /// Copies the file `path` out, to be stored; the caller discards it.
    pub async fn take(&self, stores: &Stores, path: &str, max: u64) -> Result<Staged, Error> {
        let read = |offset: u64| async move {
            self.call("read", &json!({ "path": path, "offset": offset }))
                .await
        };
        // The size first: a file too large is refused before it is copied.
        let first = read(0).await?;
        let size = first["size"].as_u64().unwrap_or_default();
        if size > max {
            return Err(Error::new(
                ErrorKind::Validation,
                format!(
                    "{path} is {}: files of at most {} are copied.",
                    crate::tools::files::size_text(size as i64),
                    crate::tools::files::size_text(max as i64)
                ),
            ));
        }
        let bytes = |r: &Value| {
            STANDARD
                .decode(r["content_base64"].as_str().unwrap_or_default())
                .map_err(|e| std::io::Error::other(e.to_string()))
        };
        let parts = stream::try_unfold((Some(first), 0u64), |(next, at)| async move {
            if at >= size && at > 0 {
                return Ok(None);
            }
            let r = match next {
                Some(r) => r,
                None => read(at).await.map_err(|e| std::io::Error::other(e.message))?,
            };
            let part = bytes(&r)?;
            if part.is_empty() {
                return Ok::<_, std::io::Error>(None);
            }
            let at = at + part.len() as u64;
            Ok(Some((bytes::Bytes::from(part), (None, at))))
        });
        stage(&stores.staging_dir(), Box::pin(parts), max)
            .await
            .map_err(|_| Error::new(ErrorKind::Unavailable, "The file could not be copied."))
    }
}

/// Has a home deleted by the job of every hour.
pub async fn remove_later(db: &Db, id: Uuid) -> Result<(), Error> {
    sqlx::query("INSERT INTO workshop_removals (workshop_id) VALUES ($1) ON CONFLICT DO NOTHING")
        .bind(id)
        .execute(db.system())
        .await
        .map_err(db_err)?;
    Ok(())
}

/// Deletes, at the controller, the homes of workshops that are gone: started over, or of people
/// deleted. Those it cannot delete now are tried again every hour.
pub async fn remove_homes(db: &Db, client: &SandboxClient) -> Result<(), Error> {
    let gone: Vec<Uuid> =
        sqlx::query_scalar("SELECT workshop_id FROM workshop_removals ORDER BY created_at LIMIT 1000")
            .fetch_all(db.system())
            .await
            .map_err(db_err)?;
    let mut failed = None;
    for id in gone {
        // One that cannot be deleted does not keep the others.
        if let Err(e) = client.delete_workshop(id).await {
            failed = Some(e);
            continue;
        }
        sqlx::query("DELETE FROM workshop_removals WHERE workshop_id = $1")
            .bind(id)
            .execute(db.system())
            .await
            .map_err(db_err)?;
    }
    failed.map_or(Ok(()), Err)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packages_are_named_without_their_version() {
        for (source, spec, name) in [
            (Source::Python, "Pillow>=10,<12", "pillow"),
            (Source::Python, "ruamel_yaml[jinja2]==0.18", "ruamel-yaml"),
            (Source::Python, "pandas", "pandas"),
            (Source::Node, "prettier@3.8.1", "prettier"),
            (Source::Node, "@scope/tool@next", "@scope/tool"),
            (Source::Node, "@scope/tool", "@scope/tool"),
            (Source::System, "ffmpeg=8", "ffmpeg"),
            (Source::System, "libstdcxx-ng", "libstdcxx-ng"),
        ] {
            assert_eq!(source.base(spec), name, "{spec}");
        }
    }

    #[test]
    fn snapshots_are_named_by_their_time() {
        let at = OffsetDateTime::UNIX_EPOCH + Duration::days(1) + Duration::seconds(3_661);
        assert_eq!(snapshot_name(at), "19700102-010101");
        assert!(bragnan_sandbox::workshop::valid_snapshot(&snapshot_name(at)));
    }

    #[test]
    fn a_failure_says_why() {
        let failed = json!({ "exit_code": 1, "stdout": "much\n", "stderr": "  no such package: x\n" });
        assert_eq!(end_of(&failed), "no such package: x");
        assert!(end_of(&json!({ "timed_out": true, "stderr": "x" })).contains("too long"));
        assert!(end_of(&json!({ "exit_code": 2 })).contains("without saying why"));
    }
}
