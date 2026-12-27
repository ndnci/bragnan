//! What an automation can wait for in a table: a row is added, or a column takes a value (ADR-0182).
//!
//! The rows tell it themselves, with a trigger of the database (`20270701000009_table_events.sql`).

use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{Tx, db_err, sqlx};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::{Kind, fields, find, get, rows, value};

/// The table an automation follows, and the workspace it works in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Watched {
    pub workspace_id: Uuid,
    /// The key of the column and the value it takes: the id of a choice, or `true` and `false`.
    pub value: Option<(String, String)>,
}

/// What a row says in each column that is not empty: the key of the column, its name, and the words. Nothing when
/// the row is gone.
pub async fn said(tx: &mut Tx, table: Uuid, row: Uuid) -> Result<Vec<(String, String, String)>, Error> {
    let cells: Option<Value> =
        sqlx::query_scalar("SELECT cells FROM data_rows WHERE table_id = $1 AND id = $2")
            .bind(table)
            .bind(row)
            .fetch_optional(&mut **tx)
            .await
            .map_err(db_err)?;
    let Some(cells) = cells else {
        return Ok(Vec::new());
    };
    let columns = fields(tx, table).await?;
    let names = rows::labels(tx, &columns, std::iter::once(&cells)).await?;
    Ok(columns
        .iter()
        .filter_map(|f| {
            let words = value::shown(f, cells.get(&f.key)?, &names);
            (!words.is_empty()).then(|| (f.key.clone(), f.name.clone(), words))
        })
        .collect())
}

/// `text` where `{key}` or `{Name}` of a column became what the row says there. What is no column stays as it was
/// written, and nothing is read twice: a cell that holds `{another}` is only words.
pub fn filled(text: &str, row: &[(String, String, String)]) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('{') {
        let (before, from) = rest.split_at(at);
        out.push_str(before);
        let named = from.find('}').and_then(|end| {
            let said = from[1..end].trim();
            let low = said.to_lowercase();
            row.iter()
                .find(|(key, name, _)| key == said || name.to_lowercase() == low)
                .map(|(_, _, words)| (words, end + 1))
        });
        match named {
            Some((words, end)) => {
                out.push_str(words);
                rest = &from[end..];
            }
            None => {
                out.push('{');
                rest = &from[1..];
            }
        }
    }
    out.push_str(rest);
    out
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

#[cfg(test)]
mod tests {
    use super::filled;

    #[test]
    fn what_names_a_column_becomes_what_the_row_says() {
        let of = |key: &str, name: &str, words: &str| (key.to_owned(), name.to_owned(), words.to_owned());
        let row = [
            of("company", "Company", "Acme {role}"),
            of("role", "Rôle", "Designer"),
        ];
        assert_eq!(
            filled("Answer {company}: { RÔLE }, {date}, {", &row),
            "Answer Acme {role}: Designer, {date}, {"
        );
        assert_eq!(filled("{{role}} {", &row), "{Designer} {");
        assert_eq!(filled("Nothing", &[]), "Nothing");
    }
}
