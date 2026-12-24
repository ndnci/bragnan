//! SQLite files of other agents. A file comes from elsewhere: it is opened without triggers,
//! views, extensions or attached databases, statements may only read, and reading stops after a
//! while. It is the import's own copy, so SQLite may apply a write-ahead log found next to it.

use std::collections::HashSet;
use std::path::Path;
use std::time::{Duration, Instant};

use rusqlite::config::DbConfig;
use rusqlite::types::ValueRef;
use rusqlite::{Connection, OpenFlags, Row};

/// Reading one file takes this long at most.
const LONGEST: Duration = Duration::from_secs(600);

pub fn open(path: &Path) -> Result<Connection, String> {
    let mut conn = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX | OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )
    .map_err(|e| e.to_string())?;
    conn.set_db_config(DbConfig::SQLITE_DBCONFIG_DEFENSIVE, true)
        .and_then(|_| conn.set_db_config(DbConfig::SQLITE_DBCONFIG_TRUSTED_SCHEMA, false))
        .and_then(|_| conn.set_db_config(DbConfig::SQLITE_DBCONFIG_ENABLE_TRIGGER, false))
        .and_then(|_| conn.set_db_config(DbConfig::SQLITE_DBCONFIG_ENABLE_VIEW, false))
        .and_then(|_| conn.pragma_update(None, "query_only", true))
        .map_err(|e| e.to_string())?;
    let start = Instant::now();
    conn.progress_handler(10_000, Some(move || start.elapsed() > LONGEST))
        .map_err(|e| e.to_string())?;
    Ok(conn)
}

/// Whether a database is in one piece. One copied while its program was writing in it may not be.
pub fn whole(path: &Path) -> bool {
    open(path)
        .and_then(|c| {
            c.query_row("PRAGMA quick_check(1)", [], |r| r.get::<_, String>(0))
                .map_err(|e| e.to_string())
        })
        .is_ok_and(|said| said == "ok")
}

/// The columns of a table; none when the table is not there.
pub fn columns(conn: &Connection, table: &str) -> Result<HashSet<String>, String> {
    let mut s = conn
        .prepare("SELECT name FROM pragma_table_info(?1)")
        .map_err(|e| e.to_string())?;
    s.query_map([table], |r| r.get::<_, String>(0))
        .and_then(Iterator::collect)
        .map_err(|e| e.to_string())
}

/// The columns asked for, `NULL` in the place of those this version of the table does not have.
/// The names are the program's own, never read from the file.
pub fn select(have: &HashSet<String>, want: &[&str]) -> String {
    want.iter()
        .map(|c| {
            if have.contains(*c) {
                format!("\"{c}\"")
            } else {
                "NULL".to_owned()
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// A column as text, whatever it was stored as.
pub fn text(row: &Row<'_>, i: usize) -> Option<String> {
    match row.get_ref(i).ok()? {
        ValueRef::Null => None,
        ValueRef::Integer(n) => Some(n.to_string()),
        ValueRef::Real(f) => Some(f.to_string()),
        ValueRef::Text(b) | ValueRef::Blob(b) => Some(String::from_utf8_lossy(b).into_owned()),
    }
}

pub fn number(row: &Row<'_>, i: usize) -> Option<f64> {
    match row.get_ref(i).ok()? {
        ValueRef::Integer(n) => Some(n as f64),
        ValueRef::Real(f) => Some(f),
        ValueRef::Text(b) => std::str::from_utf8(b).ok()?.trim().parse().ok(),
        _ => None,
    }
}

pub fn flag(row: &Row<'_>, i: usize) -> bool {
    number(row, i).is_some_and(|n| n != 0.0)
}
