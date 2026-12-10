//! PostgreSQL access layer.
//!
//! * [`Db::scoped`] opens a transaction that drops privileges to `bragnan_app` and sets the request
//!   identity, so Row-Level Security applies to every statement (ADR-0003).
//! * [`Db::system`] exposes the owner pool for explicitly named system paths (migrations, queue workers,
//!   bootstrap, authentication lookups). Request handlers must not use it for tenant data.

use std::time::Duration;

use bragnan_core::{Error, ErrorKind};
use sqlx::{
    PgPool, Postgres, Transaction,
    postgres::{PgConnectOptions, PgPoolOptions},
};
use uuid::Uuid;

pub use sqlx;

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
        Ok(Self { pool })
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
        Self { pool }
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
pub mod testing {
    use super::*;
    use sqlx::{Connection, PgConnection};

    /// Returns a migrated, uniquely named database. Dropped databases are cleaned by `make test-db-clean`.
    pub async fn fresh_db() -> Db {
        let base = std::env::var("TEST_DATABASE_URL")
            .or_else(|_| std::env::var("DATABASE_URL"))
            .unwrap_or_else(|_| {
                panic!("TEST_DATABASE_URL or DATABASE_URL must be set for integration tests (run `make up`)")
            });
        let name = format!("bragnan_test_{}", Uuid::new_v4().simple());
        let mut admin = PgConnection::connect(&base)
            .await
            .unwrap_or_else(|e| panic!("connect: {e}"));
        // `name` is generated from a UUID above, never from external input.
        sqlx::query(sqlx::AssertSqlSafe(format!("CREATE DATABASE {name}")))
            .execute(&mut admin)
            .await
            .unwrap_or_else(|e| panic!("create test db: {e}"));
        let _ = admin.close().await;
        let url = replace_db_name(&base, &name);
        {
            let mut c = PgConnection::connect(&url)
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
        }
        let db = Db::connect(&url, 5).await.unwrap_or_else(|e| panic!("pool: {e}"));
        db.migrate().await.unwrap_or_else(|e| panic!("migrate: {e}"));
        db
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
}
