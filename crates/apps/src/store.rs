//! An app's own data: one SQLite file per app and tenant, in the app data volume, reached only
//! through the broker. Never the main database, never another app's file.
//!
//! Every connection is locked down: no ATTACH (so no other file can be opened or written, which
//! also rules out `VACUUM INTO`), defensive mode, no extension loading, untrusted schema, a page
//! budget that enforces the quota, statement size limits, a time limit, and an authorizer that
//! only lets through read-only introspection pragmas.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use rusqlite::{
    Connection, OpenFlags,
    config::DbConfig,
    hooks::{AuthAction, AuthContext, Authorization},
    limits::Limit,
    types::{Value as Sql, ValueRef},
};
use serde_json::{Map, Value, json};

const PAGE_SIZE: u64 = 4096;
const MAX_ROWS: usize = 1000;
const MAX_RESULT_BYTES: usize = 1024 * 1024;
const STATEMENT_TIME: Duration = Duration::from_secs(5);
const MIGRATIONS_TABLE: &str = "_bragnan_migrations";

/// Pragmas an app may run: they only describe its own schema.
const READ_PRAGMAS: &[&str] = &[
    "table_info",
    "table_xinfo",
    "table_list",
    "index_list",
    "index_info",
    "foreign_key_list",
    "user_version",
];

#[derive(Debug, Clone)]
pub struct AppDb {
    path: PathBuf,
    max_bytes: u64,
}

/// Directory names: ids are already restricted to `[a-z0-9.-]` and UUIDs, checked again here.
fn safe_segment(s: &str) -> bool {
    !s.is_empty()
        && s != "."
        && s != ".."
        && s.chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '.')
}

impl AppDb {
    /// The database of `app_id` for one user, under `root`. Creates the folder, not the file.
    pub fn new(root: &Path, tenant: &str, user: &str, app_id: &str, max_mb: u32) -> Result<Self, String> {
        if ![tenant, user, app_id].iter().all(|s| safe_segment(s)) {
            return Err("invalid app data location".into());
        }
        let dir = root.join(tenant).join(user).join(app_id);
        std::fs::create_dir_all(&dir).map_err(|e| format!("cannot create the app data folder: {e}"))?;
        Ok(Self {
            path: dir.join("data.sqlite"),
            max_bytes: u64::from(max_mb) * 1024 * 1024,
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Bytes used on disk (database and its write-ahead log).
    pub fn size(&self) -> u64 {
        ["", "-wal", "-shm"]
            .iter()
            .filter_map(|s| std::fs::metadata(format!("{}{s}", self.path.display())).ok())
            .map(|m| m.len())
            .sum()
    }

    fn connect(&self) -> Result<Connection, String> {
        let mut conn = Connection::open_with_flags(
            &self.path,
            OpenFlags::SQLITE_OPEN_READ_WRITE
                | OpenFlags::SQLITE_OPEN_CREATE
                | OpenFlags::SQLITE_OPEN_NO_MUTEX
                | OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )
        .map_err(|e| format!("cannot open the app database: {e}"))?;
        let setup = || -> rusqlite::Result<()> {
            conn.set_db_config(DbConfig::SQLITE_DBCONFIG_DEFENSIVE, true)?;
            conn.set_db_config(DbConfig::SQLITE_DBCONFIG_TRUSTED_SCHEMA, false)?;
            conn.set_db_config(DbConfig::SQLITE_DBCONFIG_ENABLE_TRIGGER, true)?;
            conn.set_limit(Limit::SQLITE_LIMIT_ATTACHED, 0)?;
            conn.set_limit(Limit::SQLITE_LIMIT_LENGTH, 8 * 1024 * 1024)?;
            conn.set_limit(Limit::SQLITE_LIMIT_SQL_LENGTH, 100_000)?;
            conn.busy_timeout(Duration::from_secs(5))?;
            conn.pragma_update(None, "journal_mode", "WAL")?;
            conn.pragma_update(None, "foreign_keys", true)?;
            conn.pragma_update(
                None,
                "max_page_count",
                i64::try_from((self.max_bytes / PAGE_SIZE).max(16)).unwrap_or(i64::MAX),
            )?;
            Ok(())
        };
        setup().map_err(|e| format!("cannot set up the app database: {e}"))?;
        conn.authorizer(Some(|ctx: AuthContext<'_>| match ctx.action {
            AuthAction::Attach { .. } | AuthAction::Detach { .. } => Authorization::Deny,
            AuthAction::Pragma {
                pragma_name,
                pragma_value,
            } => {
                let name = pragma_name.to_ascii_lowercase();
                let read = pragma_value.is_none() || name != "user_version";
                if READ_PRAGMAS.contains(&name.as_str()) && read {
                    Authorization::Allow
                } else {
                    Authorization::Deny
                }
            }
            AuthAction::Function { function_name }
                if function_name.eq_ignore_ascii_case("load_extension") =>
            {
                Authorization::Deny
            }
            _ => Authorization::Allow,
        }))
        .map_err(|e| e.to_string())?;
        let start = Instant::now();
        conn.progress_handler(10_000, Some(move || start.elapsed() > STATEMENT_TIME))
            .map_err(|e| e.to_string())?;
        Ok(conn)
    }

    /// Runs a read statement and returns its rows as JSON objects.
    pub async fn query(&self, sql: String, params: Vec<Value>) -> Result<Value, String> {
        let db = self.clone();
        blocking(move || {
            let conn = db.connect()?;
            let mut stmt = conn.prepare(&sql).map_err(friendly)?;
            let names: Vec<String> = stmt.column_names().map(str::to_string).collect();
            let mut rows = stmt
                .query(rusqlite::params_from_iter(params.iter().map(to_sql)))
                .map_err(friendly)?;
            let (mut out, mut bytes) = (Vec::new(), 0usize);
            while let Some(row) = rows.next().map_err(friendly)? {
                if out.len() >= MAX_ROWS {
                    return Err(format!("more than {MAX_ROWS} rows; add a LIMIT"));
                }
                let mut obj = Map::new();
                for (i, name) in names.iter().enumerate() {
                    let v = from_sql(row.get_ref(i).map_err(friendly)?);
                    bytes += name.len() + v.to_string().len();
                    obj.insert(name.clone(), v);
                }
                if bytes > MAX_RESULT_BYTES {
                    return Err("the result is larger than 1 MB; select fewer rows or columns".into());
                }
                out.push(Value::Object(obj));
            }
            Ok(Value::Array(out))
        })
        .await
    }

    /// Runs a write statement; returns the changed row count and the last inserted row id.
    pub async fn execute(&self, sql: String, params: Vec<Value>) -> Result<Value, String> {
        let db = self.clone();
        blocking(move || {
            let conn = db.connect()?;
            let changed = conn
                .execute(&sql, rusqlite::params_from_iter(params.iter().map(to_sql)))
                .map_err(friendly)?;
            Ok(json!({"changes": changed, "last_insert_rowid": conn.last_insert_rowid()}))
        })
        .await
    }

    /// Applies the app's migrations that have not run yet, each in its own transaction. A
    /// migration that ran before is never run again, even if its text changed.
    pub async fn migrate(&self, migrations: Vec<(String, String)>) -> Result<Vec<String>, String> {
        let db = self.clone();
        blocking(move || {
            let mut conn = db.connect()?;
            conn.execute_batch(&format!(
                "CREATE TABLE IF NOT EXISTS {MIGRATIONS_TABLE} (name TEXT PRIMARY KEY, applied_at TEXT NOT NULL)"
            ))
            .map_err(friendly)?;
            let mut applied = Vec::new();
            for (name, sql) in migrations {
                let done: bool = conn
                    .query_row(
                        &format!("SELECT EXISTS(SELECT 1 FROM {MIGRATIONS_TABLE} WHERE name = ?1)"),
                        [&name],
                        |r| r.get(0),
                    )
                    .map_err(friendly)?;
                if done {
                    continue;
                }
                let tx = conn.transaction().map_err(friendly)?;
                tx.execute_batch(&sql)
                    .map_err(|e| format!("migration {name} failed: {}", friendly(e)))?;
                tx.execute(
                    &format!("INSERT INTO {MIGRATIONS_TABLE} (name, applied_at) VALUES (?1, datetime('now'))"),
                    [&name],
                )
                .map_err(friendly)?;
                tx.commit().map_err(friendly)?;
                applied.push(name);
            }
            Ok(applied)
        })
        .await
    }

    /// A consistent copy of the database, for export and backup.
    pub async fn snapshot(&self) -> Result<Vec<u8>, String> {
        let db = self.clone();
        blocking(move || {
            if !db.path.exists() {
                return Ok(Vec::new());
            }
            let src =
                Connection::open_with_flags(&db.path, OpenFlags::SQLITE_OPEN_READ_ONLY).map_err(friendly)?;
            let tmp = db.path.with_extension(format!("snapshot-{}", std::process::id()));
            let _ = std::fs::remove_file(&tmp);
            {
                let mut dst = Connection::open(&tmp).map_err(friendly)?;
                rusqlite::backup::Backup::new(&src, &mut dst)
                    .and_then(|b| b.run_to_completion(256, Duration::ZERO, None))
                    .map_err(friendly)?;
            }
            let bytes = std::fs::read(&tmp).map_err(|e| e.to_string());
            let _ = std::fs::remove_file(&tmp);
            bytes
        })
        .await
    }

    /// The database of another app of the same person.
    pub fn of(&self, app_id: &str) -> Result<Self, String> {
        if !safe_segment(app_id) {
            return Err("invalid app data location".into());
        }
        let person = self.path.parent().and_then(Path::parent);
        Ok(Self {
            path: person
                .ok_or("invalid app data location")?
                .join(app_id)
                .join("data.sqlite"),
            max_bytes: self.max_bytes,
        })
    }

    /// Moves here the data of an app that took this name. Data that is already here, left by an app
    /// that was uninstalled, is kept beside it. Returns whether there was something to move.
    pub fn take(&self, from: &Self) -> Result<bool, String> {
        let (Some(here), Some(there)) = (self.path.parent(), from.path.parent()) else {
            return Err("invalid app data location".into());
        };
        if !from.path.exists() {
            return Ok(false);
        }
        let failed = |e: std::io::Error| format!("cannot move the app data: {e}");
        if self.path.exists() {
            let now = time::OffsetDateTime::now_utc().unix_timestamp();
            let aside = here.with_file_name(format!(
                "{}.kept-{now}",
                here.file_name().and_then(|n| n.to_str()).unwrap_or("app")
            ));
            std::fs::rename(here, aside).map_err(failed)?;
        } else if here.exists() {
            std::fs::remove_dir_all(here).map_err(failed)?;
        }
        std::fs::rename(there, here).map_err(failed)?;
        Ok(true)
    }

    /// Deletes the app's data for this tenant.
    pub fn erase(&self) -> Result<(), String> {
        match self.path.parent() {
            Some(dir) if dir.exists() => std::fs::remove_dir_all(dir).map_err(|e| e.to_string()),
            _ => Ok(()),
        }
    }
}

async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|_| "the app database task failed".to_string())?
}

fn friendly(e: rusqlite::Error) -> String {
    let s = e.to_string();
    if s.contains("not authorized") {
        "this statement is not allowed in app storage".into()
    } else if s.contains("database or disk is full") {
        "the app's storage quota is full".into()
    } else if s.contains("interrupted") {
        "the statement took too long".into()
    } else {
        s
    }
}

fn to_sql(v: &Value) -> Sql {
    match v {
        Value::Null => Sql::Null,
        Value::Bool(b) => Sql::Integer(i64::from(*b)),
        Value::Number(n) => n
            .as_i64()
            .map(Sql::Integer)
            .unwrap_or_else(|| Sql::Real(n.as_f64().unwrap_or(0.0))),
        Value::String(s) => Sql::Text(s.clone()),
        other => Sql::Text(other.to_string()),
    }
}

fn from_sql(v: ValueRef<'_>) -> Value {
    match v {
        ValueRef::Null => Value::Null,
        ValueRef::Integer(i) => json!(i),
        ValueRef::Real(f) => json!(f),
        ValueRef::Text(t) => Value::String(String::from_utf8_lossy(t).into_owned()),
        ValueRef::Blob(b) => Value::String(STANDARD.encode(b)),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    fn db(tag: &str, max_mb: u32) -> (PathBuf, AppDb) {
        let root = std::env::temp_dir().join(format!("bragnan-appdb-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let db = AppDb::new(
            &root,
            "0190a0b1-0000-7000-8000-000000000001",
            "0190a0b1-0000-7000-8000-000000000002",
            "org.example.notes",
            max_mb,
        )
        .unwrap();
        (root, db)
    }

    #[tokio::test]
    async fn migrations_queries_and_snapshots() {
        let (root, db) = db("basic", 5);
        let m = vec![(
            "0001_notes.sql".to_string(),
            "CREATE TABLE notes(id INTEGER PRIMARY KEY, text TEXT NOT NULL, tags TEXT);".to_string(),
        )];
        assert_eq!(db.migrate(m.clone()).await.unwrap(), vec!["0001_notes.sql"]);
        assert!(db.migrate(m).await.unwrap().is_empty(), "never twice");
        let r = db
            .execute(
                "INSERT INTO notes(text, tags) VALUES (?1, ?2)".into(),
                vec![json!("hello"), json!(["a", "b"])],
            )
            .await
            .unwrap();
        assert_eq!(r["changes"], 1);
        let rows = db
            .query(
                "SELECT id, text, tags FROM notes WHERE text = ?1".into(),
                vec![json!("hello")],
            )
            .await
            .unwrap();
        assert_eq!(rows, json!([{"id": 1, "text": "hello", "tags": "[\"a\",\"b\"]"}]));
        assert!(db.query("PRAGMA table_info(notes)".into(), vec![]).await.is_ok());
        let snap = db.snapshot().await.unwrap();
        assert!(snap.starts_with(b"SQLite format 3"));
        assert!(db.size() > 0);
        db.erase().unwrap();
        assert!(!db.path().exists());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn other_files_and_settings_are_out_of_reach() {
        let (root, db) = db("locked", 5);
        let outside = root.join("stolen.sqlite");
        for sql in [
            format!("ATTACH DATABASE '{}' AS x", outside.display()),
            format!("VACUUM INTO '{}'", outside.display()),
            "PRAGMA writable_schema = 1".to_string(),
            "PRAGMA journal_mode = OFF".to_string(),
            "PRAGMA max_page_count = 100000000".to_string(),
            "SELECT load_extension('x')".to_string(),
        ] {
            let err = db.execute(sql.clone(), vec![]).await;
            let err = match err {
                Err(e) => e,
                Ok(_) => db.query(sql.clone(), vec![]).await.unwrap_err(),
            };
            assert!(!err.is_empty(), "{sql} must fail");
        }
        assert!(!outside.exists(), "nothing was written outside");
        assert!(AppDb::new(&root, "..", "u", "x.y", 1).is_err());
        assert!(AppDb::new(&root, "t", "u", "../x", 1).is_err());
        assert!(AppDb::new(&root, "t", "a/b", "x.y", 1).is_err());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn the_quota_is_enforced() {
        let (root, db) = db("quota", 1);
        db.execute("CREATE TABLE blobs(b BLOB)".into(), vec![])
            .await
            .unwrap();
        let big = "x".repeat(200_000);
        let mut full = None;
        for _ in 0..20 {
            if let Err(e) = db
                .execute("INSERT INTO blobs VALUES (?1)".into(), vec![json!(big)])
                .await
            {
                full = Some(e);
                break;
            }
        }
        assert_eq!(full.as_deref(), Some("the app's storage quota is full"));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn long_statements_are_stopped() {
        let (root, db) = db("slow", 5);
        let err = db
            .query(
                "WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM c) SELECT count(*) FROM c".into(),
                vec![],
            )
            .await
            .unwrap_err();
        assert_eq!(err, "the statement took too long");
        std::fs::remove_dir_all(root).unwrap();
    }
}
