//! PostgreSQL access layer.
//!
//! * [`Db::scoped`] opens a transaction that drops privileges to `bragnan_app` and sets the request
//!   identity, so Row-Level Security applies to every statement (ADR-0003).
//! * [`Db::system`] exposes the owner pool for explicitly named system paths (migrations, queue workers,
//!   bootstrap, authentication lookups). Request handlers must not use it for tenant data.

use std::time::Duration;

use bragnan_core::access::{Capabilities, Capability};
use bragnan_core::{Error, ErrorKind};
use sqlx::{
    PgPool, Postgres, Transaction,
    postgres::{PgConnectOptions, PgPoolOptions},
};
use uuid::Uuid;

pub use sqlx;

pub mod tries;

/// Embedded, versioned migrations.
pub static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("./migrations");

/// How long the server and the worker wait for the database when they start
/// ([`Db::connect_patiently`]).
pub const STARTUP_PATIENCE: Duration = Duration::from_secs(60);

/// Role every request transaction switches to. Must be NOBYPASSRLS and must not own tables.
pub const APP_ROLE: &str = "bragnan_app";

/// Identity of the caller for a scoped transaction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Scope {
    pub tenant_id: Uuid,
    pub user_id: Uuid,
}

#[derive(Clone)]
pub struct Db {
    pool: PgPool,
    /// The only space its scoped transactions reach ([`Db::within`]).
    space: Option<Uuid>,
}

pub type Tx = Transaction<'static, Postgres>;

impl Db {
    pub async fn connect(url: &str, max_connections: u32) -> Result<Self, Error> {
        let options: PgConnectOptions = url
            .parse()
            .map_err(|e| Error::new(ErrorKind::Internal, "invalid DATABASE_URL").with_source(e))?;
        let pool = PgPoolOptions::new()
            .max_connections(max_connections)
            .acquire_timeout(Duration::from_secs(10))
            .connect_with(options.application_name("bragnan"))
            .await
            .map_err(|e| Error::new(ErrorKind::Unavailable, "database unavailable").with_source(e))?;
        Ok(Self::from_pool(pool))
    }

    /// Like [`Db::connect`], but waits up to `patience` for the database to become reachable.
    /// At start-up PostgreSQL may still be starting or restarting (a host reboot, a stack
    /// restart): a process that gave up at once would stay down, since a container that exits
    /// within seconds is not restarted. An invalid URL still fails at once.
    pub async fn connect_patiently(
        url: &str,
        max_connections: u32,
        patience: Duration,
    ) -> Result<Self, Error> {
        let deadline = tokio::time::Instant::now() + patience;
        let mut delay = Duration::from_millis(500);
        loop {
            match Self::connect(url, max_connections).await {
                Err(e)
                    if e.kind == ErrorKind::Unavailable && tokio::time::Instant::now() + delay < deadline =>
                {
                    tracing::warn!(
                        retry_in_ms = delay.as_millis() as u64,
                        "database not reachable yet, retrying"
                    );
                    tokio::time::sleep(delay).await;
                    delay = (delay * 2).min(Duration::from_secs(5));
                }
                other => return other,
            }
        }
    }

    pub fn from_pool(pool: PgPool) -> Self {
        Self { pool, space: None }
    }

    /// The same database, whose scoped transactions see one space and none of the person's others, their own
    /// included: what row-level security gives a member of a space is then given for that one alone (ADR-0221).
    #[must_use]
    pub fn within(&self, space: Option<Uuid>) -> Self {
        Self {
            pool: self.pool.clone(),
            space,
        }
    }

    /// Applies pending migrations. Safe to call concurrently (sqlx takes an advisory lock).
    pub async fn migrate(&self) -> Result<(), Error> {
        MIGRATOR
            .run(&self.pool)
            .await
            .map_err(|e| Error::new(ErrorKind::Internal, "database migration failed").with_source(e))
    }

    /// Owner-level pool for explicit system paths only.
    pub fn system(&self) -> &PgPool {
        &self.pool
    }

    /// Begins a transaction restricted by RLS to the given identity.
    pub async fn scoped(&self, scope: Scope) -> Result<Tx, Error> {
        let mut tx = self.pool.begin().await.map_err(db_err)?;
        // SET LOCAL ROLE cannot take a bind parameter; keep the literal in sync with APP_ROLE.
        sqlx::query("SET LOCAL ROLE bragnan_app")
            .execute(&mut *tx)
            .await
            .map_err(db_err)?;
        sqlx::query("SELECT set_config('app.tenant_id', $1, true), set_config('app.user_id', $2, true)")
            .bind(scope.tenant_id.to_string())
            .bind(scope.user_id.to_string())
            .execute(&mut *tx)
            .await
            .map_err(db_err)?;
        if let Some(space) = self.space {
            sqlx::query("SELECT set_config('app.space', $1, true)")
                .bind(space.to_string())
                .execute(&mut *tx)
                .await
                .map_err(db_err)?;
        }
        Ok(tx)
    }

    /// Lightweight readiness probe.
    pub async fn ping(&self) -> bool {
        sqlx::query_scalar::<_, i32>("SELECT 1")
            .fetch_one(&self.pool)
            .await
            .is_ok()
    }

    /// Returns (applied, pending) migration versions.
    pub async fn migration_status(&self) -> Result<(Vec<i64>, Vec<i64>), Error> {
        let applied: Vec<i64> =
            sqlx::query_scalar("SELECT version FROM _sqlx_migrations WHERE success ORDER BY version")
                .fetch_all(&self.pool)
                .await
                .unwrap_or_default();
        let pending = MIGRATOR
            .iter()
            .map(|m| m.version)
            .filter(|v| !applied.contains(v))
            .collect();
        Ok((applied, pending))
    }
}

/// Whether the person of a scoped transaction may do `c` (their role, ADR-0096).
pub async fn can(tx: &mut Tx, c: Capability) -> Result<bool, Error> {
    sqlx::query_scalar("SELECT app_can($1)")
        .bind(c.as_str())
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)
}

/// What the role of the person of a scoped transaction lets them do.
pub async fn capabilities(tx: &mut Tx) -> Result<Capabilities, Error> {
    let names: Option<Vec<String>> =
        sqlx::query_scalar("SELECT capabilities FROM roles WHERE id = app_role()")
            .fetch_optional(&mut **tx)
            .await
            .map_err(db_err)?;
    Ok(Capabilities::read(&names.unwrap_or_default()))
}

/// The active accounts that may do `c`, with their language: who is told about what needs them
/// (system path). Those of one tenant when it is given.
pub async fn who_can(
    system: &sqlx::PgPool,
    c: Capability,
    tenant: Option<Uuid>,
) -> Result<Vec<(Uuid, String)>, Error> {
    sqlx::query_as(
        "SELECT id, locale FROM users_who_can($1) WHERE $2::uuid IS NULL OR tenant_id = $2
         ORDER BY created_at, id",
    )
    .bind(c.as_str())
    .bind(tenant)
    .fetch_all(system)
    .await
    .map_err(db_err)
}

/// The time zone of the first account that may look after the server: the clock of what the instance
/// does by itself at a chosen hour (system path).
pub async fn clock_of_the_instance(system: &sqlx::PgPool) -> Result<String, Error> {
    let zone: Option<String> = sqlx::query_scalar(
        "SELECT u.timezone FROM users_who_can('server') w JOIN users u ON u.id = w.id
         ORDER BY u.created_at, u.id LIMIT 1",
    )
    .fetch_optional(system)
    .await
    .map_err(db_err)?;
    Ok(zone.unwrap_or_else(|| "UTC".into()))
}

/// Maps a database error to the shared error model (unique violations become conflicts).
pub fn db_err(e: sqlx::Error) -> Error {
    if let sqlx::Error::Database(ref dbe) = e {
        match dbe.code().as_deref() {
            Some("23505") => {
                return Error::new(ErrorKind::Conflict, "The resource already exists.").with_source(e);
            }
            Some("42501") => return Error::forbidden().with_source(e),
            Some("23503") | Some("23514") | Some("22P02") => {
                return Error::new(ErrorKind::BadRequest, "The request violates a data constraint.")
                    .with_source(e);
            }
            _ => {}
        }
    }
    if matches!(e, sqlx::Error::RowNotFound) {
        return Error::not_found();
    }
    Error::internal(e)
}

/// Writes an audit entry inside the given transaction. `metadata` is redacted before insert.
pub async fn audit(tx: &mut Tx, entry: AuditEntry<'_>) -> Result<(), Error> {
    let metadata = bragnan_core::redact::redact_json(&entry.metadata);
    sqlx::query(
        "INSERT INTO audit_log (tenant_id, actor_type, actor_id, action, target_type, target_id, outcome, ip, request_id, metadata)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8::inet, $9, $10)",
    )
    .bind(entry.tenant_id)
    .bind(entry.actor_type)
    .bind(entry.actor_id)
    .bind(entry.action)
    .bind(entry.target_type)
    .bind(entry.target_id)
    .bind(entry.outcome)
    .bind(entry.ip)
    .bind(entry.request_id)
    .bind(metadata)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(())
}

#[derive(Debug, Clone)]
pub struct AuditEntry<'a> {
    pub tenant_id: Option<Uuid>,
    pub actor_type: &'a str,
    pub actor_id: Option<Uuid>,
    pub action: &'a str,
    pub target_type: Option<&'a str>,
    pub target_id: Option<String>,
    pub outcome: &'a str,
    pub ip: Option<String>,
    pub request_id: Option<String>,
    pub metadata: serde_json::Value,
}

impl<'a> AuditEntry<'a> {
    pub fn new(action: &'a str, outcome: &'a str) -> Self {
        Self {
            tenant_id: None,
            actor_type: "system",
            actor_id: None,
            action,
            target_type: None,
            target_id: None,
            outcome,
            ip: None,
            request_id: None,
            metadata: serde_json::Value::Object(Default::default()),
        }
    }
}

/// Test support: creates an isolated database per test from `TEST_DATABASE_URL` (owner role with CREATEDB).
///
/// A test process cannot drop its databases when it ends, so the names carry their creation time
/// and the first test of each run drops the ones an earlier run left behind (`drop_stale`).
pub mod testing {
    use super::*;
    use sqlx::{Connection, PgConnection};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    /// The prefix of every per-test database.
    pub const TEST_PREFIX: &str = "bragnan_test_";

    /// No test lasts an hour: a test database older than this belongs to a run that is over.
    pub const TEST_MAX_AGE: Duration = Duration::from_secs(60 * 60);

    static SWEPT: AtomicBool = AtomicBool::new(false);

    fn now() -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs())
    }

    /// A new database name, `<prefix><unix seconds>_<random>`, safe to use as an identifier.
    pub fn throwaway_name(prefix: &str) -> String {
        let random = Uuid::new_v4().simple().to_string();
        format!("{prefix}{}_{}", now(), &random[..12])
    }

    /// What `drop_stale` does with an existing database name.
    #[derive(Debug, PartialEq, Eq)]
    pub enum Leftover {
        /// Not one of ours, or too young: kept.
        Keep,
        /// Created by a run that is over: dropped, even if a connection is still open.
        Stale,
        /// Named before the creation time was part of the name: dropped unless in use.
        Unknown,
    }

    /// Classifies `name` for `drop_stale`, given the current time in Unix seconds.
    pub fn leftover(name: &str, prefix: &str, max_age: Duration, now: u64) -> Leftover {
        let Some(rest) = name.strip_prefix(prefix) else {
            return Leftover::Keep;
        };
        if !rest
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
        {
            return Leftover::Keep;
        }
        match rest.split_once('_') {
            Some((secs, _)) => match secs.parse::<u64>() {
                Ok(created) if now.saturating_sub(created) > max_age.as_secs() => Leftover::Stale,
                _ => Leftover::Keep,
            },
            // The former `<prefix><uuid>` names.
            None if rest.len() == 32 && rest.bytes().all(|b| b.is_ascii_hexdigit()) => Leftover::Unknown,
            None => Leftover::Keep,
        }
    }

    /// Drops the `prefix` databases left behind by earlier runs and returns how many went away.
    /// A database this role cannot drop is skipped; the cleanup never fails a test.
    pub async fn drop_stale(admin: &mut PgConnection, prefix: &str, max_age: Duration) -> usize {
        let pattern = format!("{}%", prefix.replace('_', "\\_"));
        let names: Vec<(String, bool)> = match sqlx::query_as(
            "SELECT d.datname::text, EXISTS (SELECT 1 FROM pg_stat_activity a WHERE a.datname = d.datname) \
             FROM pg_database d WHERE d.datname LIKE $1",
        )
        .bind(pattern)
        .fetch_all(&mut *admin)
        .await
        {
            Ok(rows) => rows,
            Err(_) => return 0,
        };
        let now = now();
        let mut dropped = 0;
        for (name, in_use) in names {
            let statement = match leftover(&name, prefix, max_age, now) {
                Leftover::Stale => format!("DROP DATABASE IF EXISTS \"{name}\" WITH (FORCE)"),
                Leftover::Unknown if !in_use => format!("DROP DATABASE IF EXISTS \"{name}\""),
                _ => continue,
            };
            // `leftover` only accepts names made of lowercase letters, digits and underscores.
            if sqlx::query(sqlx::AssertSqlSafe(statement))
                .execute(&mut *admin)
                .await
                .is_ok()
            {
                dropped += 1;
            }
        }
        dropped
    }

    /// Deletes what tests of earlier runs left in the temporary folder: entries named
    /// `bragnan-<what>-<uuid>` that nothing changed for `max_age`. On many computers that folder
    /// is in memory. Returns how many went away; what cannot be deleted is skipped.
    pub fn drop_stale_files(dir: &std::path::Path, max_age: Duration) -> usize {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return 0;
        };
        let mut dropped = 0;
        for entry in entries.flatten() {
            let name = entry.file_name();
            let ours = name
                .to_str()
                .and_then(|n| n.strip_prefix("bragnan"))
                .is_some_and(|n| {
                    n.len()
                        .checked_sub(37)
                        .and_then(|at| n.get(at..))
                        .and_then(|tail| tail.strip_prefix('-'))
                        .is_some_and(|id| Uuid::try_parse(id).is_ok())
                });
            // Not followed: a link is not ours to empty.
            let Ok(meta) = entry.metadata() else { continue };
            let old = meta
                .modified()
                .ok()
                .and_then(|at| at.elapsed().ok())
                .is_some_and(|age| age > max_age);
            if !ours || !old || meta.is_symlink() {
                continue;
            }
            let gone = if meta.is_dir() {
                std::fs::remove_dir_all(entry.path())
            } else {
                std::fs::remove_file(entry.path())
            };
            dropped += usize::from(gone.is_ok());
        }
        dropped
    }

    /// Gives an account one of the provided roles (`owner`, `member`, `guest`…), as the system.
    pub async fn give_role(db: &Db, user: Uuid, key: &str) {
        let n = sqlx::query("UPDATE users SET role_id = provided_role(tenant_id, $2) WHERE id = $1")
            .bind(user)
            .bind(key)
            .execute(db.system())
            .await
            .expect("giving a role")
            .rows_affected();
        assert_eq!(n, 1, "no such account");
    }

    /// Returns a migrated, uniquely named database. The first call of a test process also drops
    /// the test databases and the temporary files of runs that are over; `make test-db-clean` drops
    /// all the databases.
    pub async fn fresh_db() -> Db {
        let base = std::env::var("TEST_DATABASE_URL")
            .or_else(|_| std::env::var("DATABASE_URL"))
            .unwrap_or_else(|_| {
                panic!("TEST_DATABASE_URL or DATABASE_URL must be set for integration tests (run `make up`)")
            });
        let name = throwaway_name(TEST_PREFIX);
        let mut admin = PgConnection::connect(&base)
            .await
            .unwrap_or_else(|e| panic!("connect: {e}"));
        if !SWEPT.swap(true, Ordering::SeqCst) {
            drop_stale(&mut admin, TEST_PREFIX, TEST_MAX_AGE).await;
            let _ =
                tokio::task::spawn_blocking(|| drop_stale_files(&std::env::temp_dir(), TEST_MAX_AGE)).await;
        }
        let template = template(&mut admin, &base).await;
        // Both names are generated here, never taken from external input.
        run(&mut admin, format!("CREATE DATABASE {name} TEMPLATE {template}")).await;
        let _ = admin.close().await;
        Db::connect(&replace_db_name(&base, &name), 5)
            .await
            .unwrap_or_else(|e| panic!("pool: {e}"))
    }

    /// How long a template is copied from: it is dropped with the databases of its age, later on.
    const TEMPLATE_MAX_AGE: Duration = Duration::from_secs(30 * 60);

    /// The end of the name of a template of these very migrations.
    fn template_mark() -> String {
        // FNV-1a over the checksums: the same in every test program, and nothing to protect here.
        let hash = MIGRATOR
            .iter()
            .flat_map(|m| m.checksum.iter())
            .fold(0xcbf2_9ce4_8422_2325_u64, |h, b| {
                (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3)
            });
        format!("_template{hash:016x}")
    }

    /// The database every test starts from a copy of: running all the migrations takes seconds,
    /// copying their result a fraction of one. The first test that needs it makes it.
    async fn template(admin: &mut PgConnection, base: &str) -> String {
        let mark = template_mark();
        // One at a time, whatever the test program; released at the latest with the connection.
        sqlx::query("SELECT pg_advisory_lock(hashtext($1))")
            .bind(&mark)
            .execute(&mut *admin)
            .await
            .unwrap_or_else(|e| panic!("lock the template: {e}"));
        let known: Vec<String> =
            sqlx::query_scalar("SELECT datname::text FROM pg_database WHERE datname LIKE $1 ORDER BY 1 DESC")
                .bind(format!("{}%{}", TEST_PREFIX, mark).replace('_', "\\_"))
                .fetch_all(&mut *admin)
                .await
                .unwrap_or_else(|e| panic!("look for a template: {e}"));
        let ready = known
            .into_iter()
            .find(|n| leftover(n, TEST_PREFIX, TEMPLATE_MAX_AGE, now()) == Leftover::Keep);
        let name = match ready {
            Some(name) => name,
            None => {
                // Made under another name: one that carries the mark is always complete.
                let making = throwaway_name(TEST_PREFIX);
                run(admin, format!("CREATE DATABASE {making}")).await;
                migrated(&replace_db_name(base, &making)).await;
                let name = format!("{TEST_PREFIX}{}{mark}", now());
                run(admin, format!("ALTER DATABASE {making} RENAME TO {name}")).await;
                name
            }
        };
        sqlx::query("SELECT pg_advisory_unlock(hashtext($1))")
            .bind(&mark)
            .execute(&mut *admin)
            .await
            .unwrap_or_else(|e| panic!("release the template: {e}"));
        name
    }

    async fn run(admin: &mut PgConnection, statement: String) {
        sqlx::query(sqlx::AssertSqlSafe(statement.clone()))
            .execute(admin)
            .await
            .unwrap_or_else(|e| panic!("{statement}: {e}"));
    }

    /// Prepares an empty database, and leaves no connection open: a template cannot have any.
    async fn migrated(url: &str) {
        {
            let mut c = PgConnection::connect(url)
                .await
                .unwrap_or_else(|e| panic!("connect test db: {e}"));
            for stmt in [
                "CREATE EXTENSION IF NOT EXISTS vector",
                "CREATE EXTENSION IF NOT EXISTS pgcrypto",
                "CREATE EXTENSION IF NOT EXISTS citext",
            ] {
                sqlx::query(stmt)
                    .execute(&mut c)
                    .await
                    .unwrap_or_else(|e| panic!("{stmt}: {e}"));
            }
            c.close().await.unwrap_or_else(|e| panic!("close: {e}"));
        }
        let db = Db::connect(url, 1).await.unwrap_or_else(|e| panic!("pool: {e}"));
        db.migrate().await.unwrap_or_else(|e| panic!("migrate: {e}"));
        db.pool.close().await;
    }

    fn replace_db_name(url: &str, name: &str) -> String {
        let (head, tail) = match url.split_once('?') {
            Some((h, t)) => (h, Some(t)),
            None => (url, None),
        };
        let base = head.rsplit_once('/').map(|(b, _)| b).unwrap_or(head);
        match tail {
            Some(t) => format!("{base}/{name}?{t}"),
            None => format!("{base}/{name}"),
        }
    }

    #[cfg(test)]
    #[allow(clippy::unwrap_used)]
    mod tests {
        use super::*;

        const HOUR: Duration = Duration::from_secs(3600);

        #[test]
        fn new_names_carry_their_creation_time() {
            let name = throwaway_name(TEST_PREFIX);
            assert_eq!(leftover(&name, TEST_PREFIX, HOUR, now()), Leftover::Keep);
            assert_eq!(leftover(&name, TEST_PREFIX, HOUR, now() + 3601), Leftover::Stale);
            assert!(name.len() < 64, "PostgreSQL cuts names at 63 bytes: {name}");
        }

        #[test]
        fn a_template_is_cleaned_up_like_the_other_databases() {
            let name = format!("{TEST_PREFIX}{}{}", now(), template_mark());
            assert_eq!(leftover(&name, TEST_PREFIX, HOUR, now()), Leftover::Keep);
            assert_eq!(leftover(&name, TEST_PREFIX, HOUR, now() + 3601), Leftover::Stale);
            assert!(name.len() < 64, "PostgreSQL cuts names at 63 bytes: {name}");
        }

        #[test]
        fn files_of_earlier_runs_are_deleted_and_nothing_else() {
            let id = Uuid::now_v7();
            let dir = std::env::temp_dir().join(format!("bragnan-sweep-{id}"));
            let old = [format!("bragnan-apps-{id}"), format!("bragnan-{id}")];
            let kept = [
                format!("other-{id}"),
                "bragnan-no-models".to_owned(),
                "bragnan-é".to_owned(),
            ];
            for name in old.iter().chain(&kept) {
                std::fs::create_dir_all(dir.join(name).join("inside")).unwrap();
            }
            assert_eq!(drop_stale_files(&dir, HOUR), 0, "too young");
            for name in old.iter().chain(&kept) {
                let folder = std::fs::File::open(dir.join(name)).unwrap();
                folder.set_modified(SystemTime::now() - 2 * HOUR).unwrap();
            }
            assert_eq!(drop_stale_files(&dir, HOUR), 2);
            assert!(old.iter().all(|n| !dir.join(n).exists()));
            assert!(kept.iter().all(|n| dir.join(n).exists()));
            std::fs::remove_dir_all(dir).unwrap();
        }

        #[test]
        fn only_our_own_databases_are_touched() {
            let old = "bragnan_test_0123456789abcdef0123456789abcdef";
            assert_eq!(leftover(old, TEST_PREFIX, HOUR, 0), Leftover::Unknown);
            for name in [
                "bragnan",
                "bragnan_lab",
                "bragnan_eval_1_abc",
                "bragnan_test_1_A\"; DROP",
                "bragnan_test_yesterday_abc",
                "bragnan_test_short",
            ] {
                assert_eq!(
                    leftover(name, TEST_PREFIX, HOUR, u64::MAX),
                    Leftover::Keep,
                    "{name}"
                );
            }
        }
    }
}
