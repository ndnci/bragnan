//! The app's own SQLite database (needs the `storage` permission). Create tables in the
//! manifest's `migrations`; they run once each, in order, when the app is installed or updated.
//!
//! Parameters are `?1`, `?2`… Values are JSON: numbers, text, booleans (stored as 0/1) and null;
//! arrays and objects are stored as JSON text.

use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::{HostError, host};

/// Runs a read statement and decodes each row (an object keyed by column name).
pub fn query<T: DeserializeOwned>(sql: &str, params: &[Value]) -> Result<Vec<T>, HostError> {
    let rows = host(&json!({"op": "db.query", "sql": sql, "params": params}))?;
    serde_json::from_value(rows).map_err(|e| HostError(format!("unexpected rows: {e}")))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Changes {
    pub changes: u64,
    pub last_insert_rowid: i64,
}

/// Runs a write statement.
pub fn execute(sql: &str, params: &[Value]) -> Result<Changes, HostError> {
    let v = host(&json!({"op": "db.execute", "sql": sql, "params": params}))?;
    Ok(Changes {
        changes: v.get("changes").and_then(Value::as_u64).unwrap_or(0),
        last_insert_rowid: v.get("last_insert_rowid").and_then(Value::as_i64).unwrap_or(0),
    })
}
