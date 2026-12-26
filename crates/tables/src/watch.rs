//! What an automation can wait for in a table: a row is added, or a column takes a value (ADR-0182).
//!
//! The rows tell it themselves, with a trigger of the database (`20270701000009_table_events.sql`).

use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::Tx;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::{Kind, fields, find, get, value};

/// The table an automation follows, and the workspace it works in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Watched {
    pub workspace_id: Uuid,
    /// The key of the column and the value it takes: the id of a choice, or `true` and `false`.
    pub value: Option<(String, String)>,
}

/// Reads what is to be followed: the column by its key or its name, the value by its id or its name.
pub async fn read(tx: &mut Tx, table: Uuid, wanted: Option<(&str, &str)>) -> Result<Watched, Error> {
    let t = get(tx, table).await.map_err(|e| {
        if e.kind == ErrorKind::NotFound {
            Error::field("event_filter.table_id", "invalid")
        } else {
            e
        }
    })?;
    let Some((field, said)) = wanted else {
        return Ok(Watched {
            workspace_id: t.workspace_id,
            value: None,
        });
    };
    let columns = fields(tx, table).await?;
    let column = find(&columns, field)
        .filter(|f| matches!(f.kind, Kind::Choice | Kind::Tags | Kind::Checkbox))
        .ok_or_else(|| Error::field("event_filter.field", "invalid"))?;
    let wrong = || Error::field("event_filter.value", "invalid");
    // A choice is taken whole, with its commas.
    let given = match column.kind {
        Kind::Tags => json!([said]),
        _ => json!(said),
    };
    let taken = match value::read(column, &given).map_err(|_| wrong())? {
        Some(Value::String(id)) => id,
        Some(Value::Bool(yes)) => yes.to_string(),
        Some(Value::Array(ids)) => ids
            .first()
            .and_then(Value::as_str)
            .map(str::to_owned)
            .ok_or_else(wrong)?,
        _ => return Err(wrong()),
    };
    Ok(Watched {
        workspace_id: t.workspace_id,
        value: Some((column.key.clone(), taken)),
    })
}
