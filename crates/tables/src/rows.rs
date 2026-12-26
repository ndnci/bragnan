//! The rows of a table: written after each value was read, never twice where a column says so, and with who did it.

use std::collections::{BTreeMap, BTreeSet};

use bragnan_core::error::{Error, FieldError};
use bragnan_db::{Tx, db_err, sqlx};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::value::{self, Kind, Shape};
use crate::{Actor, Field, MAX_ROWS, fields, find, get, lock, title};

/// Rows written, or deleted, at once.
pub const MAX_AT_ONCE: usize = 500;

#[derive(Debug, Clone, Serialize, sqlx::FromRow, utoipa::ToSchema)]
#[schema(as = TableRow)]
pub struct Row {
    pub id: Uuid,
    /// By the key of their column; an empty cell is absent.
    #[schema(value_type = Object)]
    pub cells: Value,
    pub position: f64,
    pub created_by_agent: bool,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    pub updated_at: OffsetDateTime,
}

pub(crate) const COLUMNS: &str = "r.id, r.cells, r.position, r.created_by_agent, r.created_at, r.updated_at";

/// A row to add or to change.
#[derive(Debug, Clone, Default, Deserialize, utoipa::ToSchema)]
#[schema(as = TableRowRequest)]
pub struct RowRequest {
    /// The row to change; absent, it is a new one, or the one `unique_by` finds.
    pub id: Option<Uuid>,
    /// By the key or the name of their column. What is absent stays, and `null` empties a cell.
    #[serde(default)]
    #[schema(value_type = Object)]
    pub cells: Map<String, Value>,
    pub position: Option<f64>,
}

#[derive(Debug, Clone, Default, Deserialize, utoipa::ToSchema)]
#[schema(as = SaveRowsRequest)]
pub struct Saving {
    pub rows: Vec<RowRequest>,
    /// A column that tells rows apart: a row that is already there with the same value is changed instead of being added
    /// a second time.
    pub unique_by: Option<String>,
    /// Adds to a column the choices it does not have yet, instead of refusing them.
    #[serde(default)]
    pub add_choices: bool,
}

#[derive(Debug, Clone, Default, Serialize, utoipa::ToSchema)]
#[schema(as = SavedRows)]
pub struct Saved {
    pub created: Vec<Uuid>,
    pub updated: Vec<Uuid>,
    /// They were already like this.
    pub unchanged: Vec<Uuid>,
}

pub(crate) fn uniques(fields: &[Field], cells: &Map<String, Value>) -> Vec<String> {
    fields
        .iter()
        .filter(|f| f.unique)
        .filter_map(|f| cells.get(&f.key).map(|v| value::unique_mark(f, v)))
        .collect()
}

/// What a row is given, by the key of each column; `None` empties the cell.
type Cells = BTreeMap<String, Option<Value>>;

/// Adds and changes rows, all of them or none. An error names its column, after the number of its row when there are
/// several (`rows.3.price`).
pub async fn save(tx: &mut Tx, actor: Actor, table: Uuid, req: Saving) -> Result<Saved, Error> {
    if req.rows.is_empty() {
        return Err(Error::field("rows", "required"));
    }
    if req.rows.len() > MAX_AT_ONCE {
        return Err(Error::field("rows", "too_many"));
    }
    let t = lock(tx, table).await?;
    let mut columns = fields(tx, table).await?;
    if req.add_choices {
        add_choices(tx, &mut columns, &req.rows).await?;
    }
    let unique_by = match req.unique_by.as_deref() {
        None => None,
        Some(said) => {
            let f = find(&columns, said).ok_or_else(|| Error::field("unique_by", "invalid"))?;
            if !f.kind.can_be_unique() {
                return Err(Error::field("unique_by", "invalid"));
            }
            Some(f.clone())
        }
    };

    // Everything is read before anything is written.
    let mut read: Vec<(Option<Uuid>, Cells, Option<f64>)> = Vec::new();
    let mut wrong: Vec<FieldError> = Vec::new();
    let several = req.rows.len() > 1;
    for (n, row) in req.rows.into_iter().enumerate() {
        let mut cells = BTreeMap::new();
        for (said, given) in &row.cells {
            let place = if several {
                format!("rows.{n}.{said}")
            } else {
                said.clone()
            };
            let Some(field) = find(&columns, said) else {
                wrong.push(FieldError {
                    field: place,
                    code: "unknown_field".into(),
                });
                continue;
            };
            match value::read(field, given) {
                Ok(v) => {
                    cells.insert(field.key.clone(), v);
                }
                Err(code) => wrong.push(FieldError {
                    field: place,
                    code: code.into(),
                }),
            }
        }
        read.push((row.id, cells, row.position));
    }
    wrong.truncate(50);
    if !wrong.is_empty() {
        return Err(Error::validation(wrong));
    }
    check_named(tx, t.workspace_id, &columns, read.iter().map(|(_, c, _)| c)).await?;

    let mut saved = Saved::default();
    let mut last: f64 =
        sqlx::query_scalar("SELECT coalesce(max(position), 0) FROM data_rows WHERE table_id = $1")
            .bind(table)
            .fetch_one(&mut **tx)
            .await
            .map_err(db_err)?;
    for (id, given, position) in read {
        let id = match (id, &unique_by) {
            (Some(id), _) => Some(id),
            (None, Some(f)) => match given.get(&f.key).and_then(Option::as_ref) {
                Some(v) => same(tx, table, f, v).await?,
                None => None,
            },
            (None, None) => None,
        };
        let known: Option<(Value, f64)> = match id {
            Some(id) => Some(
                sqlx::query_as("SELECT cells, position FROM data_rows WHERE id = $1 AND table_id = $2")
                    .bind(id)
                    .bind(table)
                    .fetch_optional(&mut **tx)
                    .await
                    .map_err(db_err)?
                    .ok_or_else(Error::not_found)?,
            ),
            None => None,
        };
        let is_new = known.is_none();
        let (before, was_at) = known.unwrap_or_else(|| (json!({}), 0.0));
        let Value::Object(before) = before else {
            return Err(Error::new(
                bragnan_core::ErrorKind::Internal,
                "The cells of a row are not readable.",
            ));
        };
        let mut cells = before.clone();
        for (key, v) in given {
            match v {
                Some(v) => cells.insert(key, v),
                None => cells.remove(&key),
            };
        }
        if let Some(f) = columns.iter().find(|f| f.required && !cells.contains_key(&f.key)) {
            return Err(Error::field(&f.key, "required"));
        }
        value::compute(&columns, &mut cells);
        let marks = uniques(&columns, &cells);
        let changes = changes(&before, &cells);
        let moved = position.is_some_and(|p| (p - was_at).abs() > f64::EPSILON);
        if let (Some(id), true, false) = (id, changes.is_empty(), moved) {
            saved.unchanged.push(id);
            continue;
        }
        let row = id.unwrap_or_else(Uuid::now_v7);
        if !marks.is_empty() {
            refuse_twice(tx, table, row, &marks).await?;
        }
        if is_new {
            last += 1.0;
            sqlx::query(
                "INSERT INTO data_rows (id, table_id, tenant_id, workspace_id, cells, words, uniques, position,
                                        created_by, created_by_agent, created_run_id)
                 VALUES ($1, $2, app_tenant(), $3, $4, $5, $6, $7, $8, $9, $10)",
            )
            .bind(row)
            .bind(table)
            .bind(t.workspace_id)
            .bind(Value::Object(cells.clone()))
            .bind(value::words(&columns, &cells))
            .bind(&marks)
            .bind(position.unwrap_or(last))
            .bind(actor.user_id)
            .bind(actor.by_agent())
            .bind(actor.run_id)
            .execute(&mut **tx)
            .await
            .map_err(db_err)?;
            saved.created.push(row);
        } else {
            sqlx::query(
                "UPDATE data_rows SET cells = $2, words = $3, uniques = $4, position = coalesce($5, position),
                     updated_at = CASE WHEN $6 THEN now() ELSE updated_at END
                 WHERE id = $1",
            )
            .bind(row)
            .bind(Value::Object(cells.clone()))
            .bind(value::words(&columns, &cells))
            .bind(&marks)
            .bind(position)
            .bind(!changes.is_empty())
            .execute(&mut **tx)
            .await
            .map_err(db_err)?;
            saved.updated.push(row);
        }
        if is_new || !changes.is_empty() {
            event(
                tx,
                actor,
                row,
                if is_new { "created" } else { "changed" },
                changes,
            )
            .await?;
        }
    }
    if !saved.created.is_empty() {
        let there: i64 = sqlx::query_scalar("SELECT count(*) FROM data_rows WHERE table_id = $1")
            .bind(table)
            .fetch_one(&mut **tx)
            .await
            .map_err(db_err)?;
        if there > MAX_ROWS {
            return Err(Error::conflict(
                "rows",
                "table_full",
                "This table has as many rows as it can hold.",
            ));
        }
    }
    crate::touched(tx, table).await?;
    Ok(saved)
}

/// `{key: [before, after]}`, without what is computed: it follows from the rest.
fn changes(before: &Map<String, Value>, after: &Map<String, Value>) -> Map<String, Value> {
    let keys: BTreeSet<&String> = before.keys().chain(after.keys()).collect();
    keys.into_iter()
        .filter(|k| before.get(*k) != after.get(*k))
        .map(|k| {
            let of = |m: &Map<String, Value>| m.get(k).cloned().unwrap_or(Value::Null);
            (k.clone(), json!([of(before), of(after)]))
        })
        .collect()
}

async fn event(
    tx: &mut Tx,
    actor: Actor,
    row: Uuid,
    kind: &str,
    data: Map<String, Value>,
) -> Result<(), Error> {
    sqlx::query(
        "INSERT INTO data_row_events (id, row_id, tenant_id, workspace_id, actor_user_id, by_agent, run_id, kind, data)
         SELECT $1, $2, tenant_id, workspace_id, $3, $4, $5, $6, $7 FROM data_rows WHERE id = $2",
    )
    .bind(Uuid::now_v7())
    .bind(row)
    .bind(actor.user_id)
    .bind(actor.by_agent())
    .bind(actor.run_id)
    .bind(kind)
    .bind(Value::Object(data))
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(())
}

/// The row that already has this value in `field`. Two have it: the change could be for either, so it is for neither.
async fn same(tx: &mut Tx, table: Uuid, field: &Field, v: &Value) -> Result<Option<Uuid>, Error> {
    let mark = value::unique_mark(field, v);
    let found: Vec<Uuid> = if field.unique {
        sqlx::query_scalar("SELECT id FROM data_rows WHERE table_id = $1 AND uniques @> ARRAY[$2] LIMIT 2")
            .bind(table)
            .bind(mark)
            .fetch_all(&mut **tx)
            .await
    } else {
        sqlx::query_scalar(
            "SELECT id FROM data_rows WHERE table_id = $1 AND $2 || '=' || lower(trim(cells->>$2)) = $3 LIMIT 2",
        )
        .bind(table)
        .bind(&field.key)
        .bind(mark)
        .fetch_all(&mut **tx)
        .await
    }
    .map_err(db_err)?;
    match found.as_slice() {
        [] => Ok(None),
        [one] => Ok(Some(*one)),
        _ => Err(Error::conflict(
            &field.key,
            "already_twice",
            "Several rows have this value: name the one to change.",
        )),
    }
}

async fn refuse_twice(tx: &mut Tx, table: Uuid, row: Uuid, marks: &[String]) -> Result<(), Error> {
    let taken: Option<Vec<String>> = sqlx::query_scalar(
        "SELECT uniques FROM data_rows WHERE table_id = $1 AND id <> $2 AND uniques && $3 LIMIT 1",
    )
    .bind(table)
    .bind(row)
    .bind(marks)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?;
    let Some(taken) = taken else { return Ok(()) };
    let key = marks
        .iter()
        .find(|m| taken.contains(m))
        .and_then(|m| m.split_once('='))
        .map_or("", |(k, _)| k);
    Err(Error::conflict(
        key,
        "already_there",
        "Another row has this value, and it can be there once only.",
    ))
}

/// What the rows name elsewhere must be there, and seen by the caller: nobody learns of a file by naming it. What a row
/// already named may have gone since.
async fn check_named(
    tx: &mut Tx,
    workspace: Uuid,
    columns: &[Field],
    rows: impl Iterator<Item = &BTreeMap<String, Option<Value>>>,
) -> Result<(), Error> {
    let mut named: BTreeMap<&str, BTreeSet<Uuid>> = BTreeMap::new();
    for cells in rows {
        for f in columns.iter().filter(|f| f.kind.names_another()) {
            if let Some(Some(v)) = cells.get(&f.key) {
                named.entry(&f.key).or_default().extend(ids(v));
            }
        }
    }
    for (key, wanted) in named {
        let Some(f) = columns.iter().find(|f| f.key == key) else {
            continue;
        };
        let wanted: Vec<Uuid> = wanted.into_iter().collect();
        let there: Vec<Uuid> = match f.kind {
            Kind::Person => sqlx::query_scalar(
                "SELECT user_id FROM memberships WHERE workspace_id = $1 AND user_id = ANY ($2)",
            )
            .bind(workspace),
            Kind::File => sqlx::query_scalar("SELECT id FROM files WHERE $1 IS NOT NULL AND id = ANY ($2)")
                .bind(workspace),
            Kind::Task => {
                sqlx::query_scalar("SELECT id FROM tasks WHERE workspace_id = $1 AND id = ANY ($2)")
                    .bind(workspace)
            }
            _ => sqlx::query_scalar("SELECT id FROM data_rows WHERE table_id = $1 AND id = ANY ($2)")
                .bind(f.options.table_id.unwrap_or_default()),
        }
        .bind(&wanted)
        .fetch_all(&mut **tx)
        .await
        .map_err(db_err)?;
        if wanted.iter().any(|w| !there.contains(w)) {
            return Err(Error::field(key, "not_there"));
        }
    }
    Ok(())
}

fn ids(v: &Value) -> Vec<Uuid> {
    v.as_array()
        .map(|a| {
            a.iter()
                .filter_map(|v| v.as_str().and_then(|s| Uuid::parse_str(s).ok()))
                .collect()
        })
        .unwrap_or_default()
}

async fn add_choices(tx: &mut Tx, columns: &mut [Field], rows: &[RowRequest]) -> Result<(), Error> {
    let known = columns.to_vec();
    let mut new: BTreeMap<Uuid, Vec<String>> = BTreeMap::new();
    for row in rows {
        for (said, given) in &row.cells {
            let Some(f) = find(&known, said) else { continue };
            for name in value::missing_choices(f, given) {
                let names = new.entry(f.id).or_default();
                if !names.iter().any(|n| n.to_lowercase() == name.to_lowercase()) {
                    names.push(name);
                }
            }
        }
    }
    for (id, names) in new {
        let Some(f) = columns.iter_mut().find(|f| f.id == id) else {
            continue;
        };
        let mut options = f.options.clone();
        for name in names {
            options.choices.push(value::Choice {
                id: String::new(),
                name,
                color: crate::COLORS[options.choices.len() % crate::COLORS.len()].into(),
            });
        }
        f.options = options
            .checked(f.kind, &[])
            .map_err(|(_, code)| Error::field(&f.key, code))?;
        sqlx::query("UPDATE data_fields SET options = $2 WHERE id = $1")
            .bind(id)
            .bind(serde_json::to_value(&f.options).map_err(Error::internal)?)
            .execute(&mut **tx)
            .await
            .map_err(db_err)?;
    }
    Ok(())
}

/// Deletes rows for good, and their names in the rows that had them. How many there were.
pub async fn delete(tx: &mut Tx, table: Uuid, rows: &[Uuid]) -> Result<u64, Error> {
    if rows.is_empty() {
        return Err(Error::field("rows", "required"));
    }
    if rows.len() > MAX_AT_ONCE {
        return Err(Error::field("rows", "too_many"));
    }
    lock(tx, table).await?;
    let gone: Vec<Uuid> =
        sqlx::query_scalar("DELETE FROM data_rows WHERE table_id = $1 AND id = ANY ($2) RETURNING id")
            .bind(table)
            .bind(rows)
            .fetch_all(&mut **tx)
            .await
            .map_err(db_err)?;
    let naming: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT table_id, key FROM data_fields WHERE kind = 'row' AND options->>'table_id' = $1::text",
    )
    .bind(table)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    for (other, key) in naming {
        for id in &gone {
            sqlx::query(
                "UPDATE data_rows
                 SET cells = CASE WHEN jsonb_array_length(cells->$2) = 1 THEN cells - $2
                                  ELSE jsonb_set(cells, ARRAY[$2], (cells->$2) - $3::text) END
                 WHERE table_id = $1 AND cells @> jsonb_build_object($2, jsonb_build_array($3::text))",
            )
            .bind(other)
            .bind(&key)
            .bind(id.to_string())
            .execute(&mut **tx)
            .await
            .map_err(db_err)?;
        }
    }
    if !gone.is_empty() {
        crate::touched(tx, table).await?;
    }
    Ok(gone.len() as u64)
}

// ── Reading one ────────────────────────────────────────────────────────────

/// Something a row names, or that names it.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
#[schema(as = TableRowReference)]
pub struct Reference {
    pub table_id: Uuid,
    pub table_name: String,
    /// The column of that table that names this row.
    pub field_name: String,
    pub row_id: Uuid,
    pub title: String,
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow, utoipa::ToSchema)]
#[schema(as = TableRowEvent)]
pub struct Event {
    pub id: Uuid,
    pub actor_user_id: Option<Uuid>,
    pub actor_name: Option<String>,
    pub by_agent: bool,
    pub run_id: Option<Uuid>,
    /// `created` or `changed`.
    pub kind: String,
    /// `{"<key of the column>": [before, after]}`
    #[schema(value_type = Object)]
    pub data: Value,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
#[schema(as = TableRowDetail)]
pub struct Detail {
    pub row: Row,
    /// The names of the people, files, rows and tasks this row names, by their id. What the caller cannot see is absent.
    pub labels: BTreeMap<Uuid, String>,
    /// The rows that name this one.
    pub named_by: Vec<Reference>,
    /// What happened to it, newest first.
    pub events: Vec<Event>,
}

pub async fn detail(tx: &mut Tx, table: Uuid, id: Uuid) -> Result<Detail, Error> {
    get(tx, table).await?;
    let columns = fields(tx, table).await?;
    let row: Row = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM data_rows r WHERE r.id = $1 AND r.table_id = $2"
    )))
    .bind(id)
    .bind(table)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?
    .ok_or_else(Error::not_found)?;
    let events = sqlx::query_as(
        "SELECT e.id, e.actor_user_id, u.display_name AS actor_name, e.by_agent, e.run_id, e.kind, e.data, e.created_at
         FROM data_row_events e LEFT JOIN users u ON u.id = e.actor_user_id
         WHERE e.row_id = $1 ORDER BY e.created_at DESC, e.id DESC LIMIT 100",
    )
    .bind(id)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    let labels = labels(tx, &columns, std::iter::once(&row.cells)).await?;
    let named_by = named_by(tx, table, id).await?;
    Ok(Detail {
        row,
        labels,
        named_by,
        events,
    })
}

async fn named_by(tx: &mut Tx, table: Uuid, row: Uuid) -> Result<Vec<Reference>, Error> {
    let naming: Vec<(Uuid, String, String, String)> = sqlx::query_as(
        "SELECT f.table_id, t.name, f.key, f.name FROM data_fields f JOIN data_tables t ON t.id = f.table_id
         WHERE f.kind = 'row' AND f.options->>'table_id' = $1::text ORDER BY t.name, f.position",
    )
    .bind(table)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)?;
    let mut out = Vec::new();
    for (other, table_name, key, field_name) in naming {
        let there: Vec<(Uuid, Value)> = sqlx::query_as(
            "SELECT id, cells FROM data_rows
             WHERE table_id = $1 AND cells @> jsonb_build_object($2, jsonb_build_array($3::text))
             ORDER BY position, id LIMIT 100",
        )
        .bind(other)
        .bind(&key)
        .bind(row.to_string())
        .fetch_all(&mut **tx)
        .await
        .map_err(db_err)?;
        if there.is_empty() {
            continue;
        }
        let columns = fields(tx, other).await?;
        out.extend(there.into_iter().map(|(row_id, cells)| Reference {
            table_id: other,
            table_name: table_name.clone(),
            field_name: field_name.clone(),
            row_id,
            title: named(&columns, &cells),
        }));
    }
    Ok(out)
}

/// What a row is called: what its first text says.
pub fn named(columns: &[Field], cells: &Value) -> String {
    title(columns)
        .and_then(|f| cells.get(&f.key).map(|v| value::shown(f, v, &BTreeMap::new())))
        .unwrap_or_default()
        .chars()
        .take(200)
        .collect()
}

/// The names of what `rows` name elsewhere, as far as the caller can see it (row-level security).
pub async fn labels(
    tx: &mut Tx,
    columns: &[Field],
    rows: impl Iterator<Item = &Value> + Clone,
) -> Result<BTreeMap<Uuid, String>, Error> {
    let mut out = BTreeMap::new();
    for f in columns.iter().filter(|f| f.kind.names_another()) {
        let mut wanted: Vec<Uuid> = rows.clone().filter_map(|c| c.get(&f.key)).flat_map(ids).collect();
        wanted.sort_unstable();
        wanted.dedup();
        if wanted.is_empty() {
            continue;
        }
        if f.kind == Kind::Row {
            let Some(other) = f.options.table_id else { continue };
            let theirs = fields(tx, other).await?;
            let there: Vec<(Uuid, Value)> =
                sqlx::query_as("SELECT id, cells FROM data_rows WHERE table_id = $1 AND id = ANY ($2)")
                    .bind(other)
                    .bind(&wanted)
                    .fetch_all(&mut **tx)
                    .await
                    .map_err(db_err)?;
            out.extend(there.into_iter().map(|(id, cells)| (id, named(&theirs, &cells))));
            continue;
        }
        let there: Vec<(Uuid, String)> = sqlx::query_as(match f.kind {
            Kind::Person => "SELECT id, display_name FROM users WHERE id = ANY ($1)",
            Kind::File => "SELECT id, name FROM files WHERE id = ANY ($1)",
            _ => "SELECT id, title FROM tasks WHERE id = ANY ($1)",
        })
        .bind(&wanted)
        .fetch_all(&mut **tx)
        .await
        .map_err(db_err)?;
        out.extend(there);
    }
    Ok(out)
}

/// Whether `shape` holds several values in a cell.
pub(crate) fn many(shape: Shape) -> bool {
    shape == Shape::Many
}
