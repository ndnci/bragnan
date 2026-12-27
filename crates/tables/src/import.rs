//! A table made from a file, or rows added to one (ADR-0182).
//!
//! 1. [`receive`]: the file is read, and what each column holds is guessed. Nothing is made.
//! 2. [`start`]: the person said where each column goes. The table and its columns are made, and a job is queued.
//! 3. [`run`]: the worker writes the rows, some hundreds at a time, each batch with its place in the file in the same
//!    transaction: a job that is stopped goes on where it was, and no row is written twice.
//!
//! A value that cannot be kept leaves its cell empty, a row the table refuses is left out, and both are counted and shown:
//! one wrong line never loses a file. Rows that are imported start no automation (`bragnan.quiet`).

use std::collections::BTreeMap;

use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{Db, Scope, Tx, db_err, sqlx};
use bragnan_queue::{NewJob, Queue};
use jiff::tz::TimeZone;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::guess::{self, DayOrder, Guess};
use crate::rows::{self, RowRequest, Saving};
use crate::sheet::{self, Sheet};
use crate::value::{self, Kind, MAX_CHOICES, Options};
use crate::{Actor, Field, FieldRequest, MAX_FIELDS, MAX_ROWS, TableRequest, fields, get};

pub const KIND: &str = "tables.import";
const QUEUE: &str = "default";
/// Rows written in one transaction.
const BATCH: usize = 250;
/// What could not be kept, shown one by one; the rest is counted.
const MAX_NOTES: usize = 50;
/// A file nobody decided about, and the account of an import, are kept this long.
const KEPT: Duration = Duration::hours(24);
/// An import whose job is gone says so.
const SILENT: Duration = Duration::hours(6);

/// What a column of a file can become. The others name something of Bragnan, or are computed.
pub const KINDS: [Kind; 12] = [
    Kind::Text,
    Kind::LongText,
    Kind::Number,
    Kind::Money,
    Kind::Checkbox,
    Kind::Date,
    Kind::DateTime,
    Kind::Choice,
    Kind::Tags,
    Kind::Url,
    Kind::Email,
    Kind::Phone,
];

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
#[schema(as = TableFileSheet)]
pub struct SheetFound {
    pub name: String,
    pub rows: usize,
    pub columns: Vec<Guess>,
}

/// A file that was read, before anything is made of it.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
#[schema(as = TableFile)]
pub struct Received {
    pub id: Uuid,
    pub file_name: String,
    /// Those that have too many rows for a table are here too, with their number.
    pub sheets: Vec<SheetFound>,
}

/// Where a column of the file goes. A column that is not named is left out.
#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
#[schema(as = TableImportColumn)]
pub struct PlannedColumn {
    /// Its place in the file, from 0.
    pub from: usize,
    /// The key of a column the table has; without it, the column is made.
    #[serde(default)]
    pub into: Option<String>,
    /// Of a column to make.
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub kind: Option<Kind>,
    #[serde(default)]
    pub options: Option<Options>,
    #[serde(default)]
    pub day_order: Option<DayOrder>,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
#[schema(as = TableImportRequest)]
pub struct Plan {
    /// Its place among the sheets of the file.
    #[serde(default)]
    pub sheet: usize,
    /// The table to add rows to; without it, one is made.
    #[serde(default)]
    pub table_id: Option<Uuid>,
    /// Of the table to make; its sheet names it otherwise.
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub workspace_id: Option<Uuid>,
    pub columns: Vec<PlannedColumn>,
    /// The column of the file that tells rows apart: a row that is there already is changed instead of being added again.
    #[serde(default)]
    pub unique_by: Option<usize>,
}

/// Something that could not be kept.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[schema(as = TableImportNote)]
pub struct Note {
    /// Its line in the file.
    pub row: usize,
    /// Its column, for a cell; without it, the whole row was left out.
    pub column: Option<String>,
    pub value: Option<String>,
    pub code: String,
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow, utoipa::ToSchema)]
#[schema(as = TableImport)]
pub struct Import {
    pub id: Uuid,
    pub file_name: String,
    /// `running`, `done`, `failed` or `cancelled`.
    pub status: String,
    pub table_id: Option<Uuid>,
    pub made_table: bool,
    pub total: i32,
    pub done: i32,
    pub created: i32,
    pub updated: i32,
    /// Rows left out.
    pub skipped: i32,
    /// Cells left empty because the column cannot hold what the file says.
    pub emptied: i32,
    #[schema(value_type = Vec<Note>)]
    pub notes: Value,
    /// Why it failed: `table_full`, `table_gone`, `stopped`.
    pub error_code: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

const COLUMNS: &str =
    "id, file_name, status, table_id, made_table, total, done, created, updated, skipped, emptied, notes,
    error_code, created_at";

/// Reading a file takes a processor for a moment: never the one that answers everyone.
async fn sheets(file_name: &str, content: Vec<u8>) -> Result<Vec<Sheet>, Error> {
    let name = file_name.to_owned();
    tokio::task::spawn_blocking(move || sheet::read(&name, &content))
        .await
        .map_err(Error::internal)?
}

async fn writes_days(tx: &mut Tx) -> Result<(DayOrder, TimeZone), Error> {
    let (locale, zone): (String, String) =
        sqlx::query_as("SELECT locale, timezone FROM users WHERE id = app_user()")
            .fetch_one(&mut **tx)
            .await
            .map_err(db_err)?;
    Ok((
        guess::usual(&locale, &zone),
        TimeZone::get(&zone).unwrap_or(TimeZone::UTC),
    ))
}

/// Reads a file and says what it holds. One file waits at a time for each person: the one before it goes.
pub async fn receive(tx: &mut Tx, file_name: &str, content: Vec<u8>) -> Result<Received, Error> {
    let file_name: String = file_name
        .chars()
        .filter(|c| !c.is_control())
        .take(255)
        .collect::<String>()
        .trim()
        .to_owned();
    if file_name.is_empty() {
        return Err(Error::field("file_name", "required"));
    }
    let (usual, _) = writes_days(tx).await?;
    let found = sheets(&file_name, content.clone()).await?;
    let sheets = tokio::task::spawn_blocking(move || {
        found
            .into_iter()
            .map(|s| SheetFound {
                rows: s.rows.len(),
                columns: s
                    .columns
                    .iter()
                    .enumerate()
                    .map(|(i, name)| {
                        let values: Vec<&str> = s.rows.iter().map(|r| r[i].as_str()).collect();
                        guess::column(name, i == 0, &values, usual)
                    })
                    .collect(),
                name: s.name,
            })
            .collect()
    })
    .await
    .map_err(Error::internal)?;
    sqlx::query("DELETE FROM data_imports WHERE user_id = app_user() AND status = 'read'")
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    let id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO data_imports (id, tenant_id, user_id, file_name, content) VALUES ($1, app_tenant(), app_user(), $2, $3)",
    )
    .bind(id)
    .bind(&file_name)
    .bind(content)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(Received {
        id,
        file_name,
        sheets,
    })
}

/// Makes what the person decided, and queues the writing of the rows.
pub async fn start(tx: &mut Tx, scope: Scope, id: Uuid, mut plan: Plan) -> Result<Import, Error> {
    let (file_name, content): (String, Option<Vec<u8>>) = sqlx::query_as(
        "SELECT file_name, content FROM data_imports WHERE id = $1 AND status = 'read' FOR UPDATE",
    )
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?
    .ok_or_else(Error::not_found)?;
    let content = content.ok_or_else(Error::not_found)?;
    let sheet = sheets(&file_name, content)
        .await?
        .into_iter()
        .nth(plan.sheet)
        .ok_or_else(|| Error::field("sheet", "invalid"))?;
    if sheet.rows.is_empty() {
        return Err(Error::field("sheet", "empty"));
    }
    if sheet.rows.len() as i64 > MAX_ROWS {
        return Err(Error::field("sheet", "too_many_rows"));
    }
    if plan.columns.is_empty() {
        return Err(Error::field("columns", "required"));
    }
    if plan.columns.len() > MAX_FIELDS {
        return Err(Error::field("columns", "too_many"));
    }
    let at = |i: usize, what: &str| format!("columns.{i}.{what}");
    for (i, c) in plan.columns.iter().enumerate() {
        if c.from >= sheet.columns.len() || plan.columns[..i].iter().any(|o| o.from == c.from) {
            return Err(Error::field(&at(i, "from"), "invalid"));
        }
        if c.into.is_none() && !c.kind.is_some_and(|k| KINDS.contains(&k)) {
            return Err(Error::field(&at(i, "kind"), "invalid"));
        }
    }

    let made_table = plan.table_id.is_none();
    let new_field = |c: &PlannedColumn| FieldRequest {
        name: Some(
            c.name
                .clone()
                .filter(|n| !n.trim().is_empty())
                .unwrap_or_else(|| sheet.columns[c.from].clone()),
        ),
        kind: c.kind,
        options: c.options.clone(),
        ..FieldRequest::default()
    };
    let table = match plan.table_id {
        Some(table) => {
            let t = crate::lock(tx, table).await?;
            if t.archived_at.is_some() {
                return Err(Error::field("table_id", "invalid"));
            }
            t.id
        }
        None => {
            if let Some(i) = plan.columns.iter().position(|c| c.into.is_some()) {
                return Err(Error::field(&at(i, "into"), "invalid"));
            }
            let mut names: Vec<String> = Vec::new();
            for (i, c) in plan.columns.iter().enumerate() {
                let name = new_field(c).name.unwrap_or_default().trim().to_lowercase();
                if names.contains(&name) {
                    return Err(Error::field(&at(i, "name"), "duplicate"));
                }
                names.push(name);
            }
            let named = plan
                .name
                .clone()
                .filter(|n| !n.trim().is_empty())
                .unwrap_or_else(|| {
                    if sheet.name.is_empty() {
                        file_name.chars().take(120).collect()
                    } else {
                        sheet.name.clone()
                    }
                });
            // With its first column only: the others come one by one, so that an error names its place.
            let first = new_field(&plan.columns[0]);
            crate::create(
                tx,
                Actor::user(scope.user_id),
                TableRequest {
                    workspace_id: plan.workspace_id,
                    name: Some(named),
                    fields: vec![first],
                    ..TableRequest::default()
                },
            )
            .await?
            .table
            .id
        }
    };
    for (i, c) in plan.columns.iter_mut().enumerate() {
        let known = fields(tx, table).await?;
        let key = match &c.into {
            Some(said) => known
                .iter()
                .find(|f| f.key == *said && KINDS.contains(&f.kind))
                .map(|f| f.key.clone())
                .ok_or_else(|| Error::field(&at(i, "into"), "invalid"))?,
            None if made_table && i == 0 => known
                .first()
                .map(|f| f.key.clone())
                .ok_or_else(Error::not_found)?,
            None => {
                let name = new_field(c);
                crate::add_field(tx, table, name)
                    .await
                    .map_err(|mut e| {
                        if e.kind == ErrorKind::Validation {
                            for f in &mut e.fields {
                                f.field = at(i, &f.field);
                            }
                        }
                        e
                    })?
                    .key
            }
        };
        c.into = Some(key);
        c.options = None;
    }
    let mut keys: Vec<&String> = plan.columns.iter().filter_map(|c| c.into.as_ref()).collect();
    keys.sort();
    if let Some(twice) = keys.windows(2).find(|w| w[0] == w[1]) {
        return Err(Error::field(twice[0], "duplicate"));
    }
    if let Some(by) = plan.unique_by {
        let into = plan
            .columns
            .iter()
            .find(|c| c.from == by)
            .and_then(|c| c.into.clone());
        let can = fields(tx, table)
            .await?
            .iter()
            .any(|f| Some(&f.key) == into.as_ref() && f.kind.can_be_unique());
        if !can {
            return Err(Error::field("unique_by", "invalid"));
        }
    }

    let import: Import = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "UPDATE data_imports SET status = 'running', plan = $2, table_id = $3, made_table = $4, total = $5, updated_at = now()
         WHERE id = $1 RETURNING {COLUMNS}"
    )))
    .bind(id)
    .bind(serde_json::to_value(&plan).map_err(Error::internal)?)
    .bind(table)
    .bind(made_table)
    .bind(i32::try_from(sheet.rows.len()).unwrap_or(i32::MAX))
    .fetch_one(&mut **tx)
    .await
    .map_err(db_err)?;
    let mut job = NewJob::new(QUEUE, KIND, json!({ "import_id": id }))
        .idempotency_key(format!("{KIND}:{id}"))
        .max_attempts(3);
    job.tenant_id = Some(scope.tenant_id);
    Queue::enqueue_in(tx, job).await?;
    Ok(import)
}

/// The caller's imports of the last day, the newest first.
pub async fn list(tx: &mut Tx) -> Result<Vec<Import>, Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM data_imports WHERE user_id = app_user() AND status <> 'read' ORDER BY created_at DESC LIMIT 20"
    )))
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

pub async fn one(tx: &mut Tx, id: Uuid) -> Result<Import, Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM data_imports WHERE id = $1 AND user_id = app_user() AND status <> 'read'"
    )))
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?
    .ok_or_else(Error::not_found)
}

/// Stops it: what is written stays. A file that waits for a decision, and an import that is over, are forgotten.
pub async fn cancel(tx: &mut Tx, id: Uuid) -> Result<(), Error> {
    let stopped = sqlx::query(
        "UPDATE data_imports SET status = 'cancelled', content = NULL, updated_at = now()
         WHERE id = $1 AND user_id = app_user() AND status = 'running'",
    )
    .bind(id)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?
    .rows_affected();
    if stopped > 0 {
        return Ok(());
    }
    let forgotten = sqlx::query("DELETE FROM data_imports WHERE id = $1 AND user_id = app_user()")
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?
        .rows_affected();
    if forgotten == 0 {
        return Err(Error::not_found());
    }
    Ok(())
}

async fn end(db: &Db, id: Uuid, status: &str, code: Option<&str>) -> Result<(), Error> {
    sqlx::query(
        "UPDATE data_imports SET status = $2, error_code = $3, content = NULL, updated_at = now()
         WHERE id = $1 AND status = 'running'",
    )
    .bind(id)
    .bind(status)
    .bind(code)
    .execute(db.system())
    .await
    .map_err(db_err)?;
    Ok(())
}

/// Says that it will not go on: the job had its last try.
pub async fn gave_up(db: &Db, id: Uuid) -> Result<(), Error> {
    end(db, id, "failed", Some("stopped")).await
}

/// Writes the rows that are left. Nothing to do when it was stopped, or is over.
pub async fn run(db: &Db, id: Uuid) -> Result<(), Error> {
    type Waiting = (Uuid, Uuid, String, Option<Vec<u8>>, Option<Value>, Option<Uuid>);
    let found: Option<Waiting> = sqlx::query_as(
        "SELECT tenant_id, user_id, file_name, content, plan, table_id FROM data_imports WHERE id = $1 AND status = 'running'",
    )
    .bind(id)
    .fetch_optional(db.system())
    .await
    .map_err(db_err)?;
    let Some((tenant_id, user_id, file_name, Some(content), Some(plan), table)) = found else {
        return Ok(());
    };
    let Some(table) = table else {
        return end(db, id, "failed", Some("table_gone")).await;
    };
    let scope = Scope { tenant_id, user_id };
    let plan: Plan = serde_json::from_value(plan).map_err(Error::internal)?;
    let Some(sheet) = sheets(&file_name, content).await?.into_iter().nth(plan.sheet) else {
        return end(db, id, "failed", Some("stopped")).await;
    };
    loop {
        let mut tx = db.scoped(scope).await?;
        let place: Option<i32> = sqlx::query_scalar(
            "SELECT done FROM data_imports WHERE id = $1 AND status = 'running' FOR UPDATE",
        )
        .bind(id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(db_err)?;
        let Some(place) = place else { return Ok(()) };
        let from = usize::try_from(place).unwrap_or(0);
        if from >= sheet.rows.len() {
            break;
        }
        // The rows of a file start no automation.
        sqlx::query("SELECT set_config('bragnan.quiet', 'import', true)")
            .execute(&mut *tx)
            .await
            .map_err(db_err)?;
        let batch = &sheet.rows[from..(from + BATCH).min(sheet.rows.len())];
        let done = match write(&mut tx, scope, table, &plan, &sheet, from, batch).await {
            Ok(done) => done,
            Err(e) => {
                let code = match e.kind {
                    ErrorKind::NotFound | ErrorKind::Forbidden => "table_gone",
                    ErrorKind::Conflict if is(&e, "table_full") => "table_full",
                    _ => return Err(e),
                };
                drop(tx);
                return end(db, id, "failed", Some(code)).await;
            }
        };
        sqlx::query(
            "UPDATE data_imports SET done = $2, created = created + $3, updated = updated + $4, skipped = skipped + $5,
                 emptied = emptied + $6, updated_at = now(),
                 notes = (SELECT coalesce(jsonb_agg(n.value ORDER BY n.ordinality), '[]'::jsonb)
                          FROM jsonb_array_elements(notes || $7) WITH ORDINALITY n WHERE n.ordinality <= $8)
             WHERE id = $1",
        )
        .bind(id)
        .bind(i32::try_from(from + batch.len()).unwrap_or(i32::MAX))
        .bind(done.created)
        .bind(done.updated)
        .bind(done.skipped)
        .bind(done.emptied)
        .bind(serde_json::to_value(&done.notes).map_err(Error::internal)?)
        .bind(MAX_NOTES as i64)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
        tx.commit().await.map_err(db_err)?;
    }
    end(db, id, "done", None).await
}

fn is(e: &Error, code: &str) -> bool {
    e.fields.iter().any(|f| f.code == code)
}

#[derive(Default)]
struct Written {
    created: i32,
    updated: i32,
    skipped: i32,
    emptied: i32,
    notes: Vec<Note>,
}

impl Written {
    fn add(&mut self, other: Self) {
        self.created += other.created;
        self.updated += other.updated;
        self.skipped += other.skipped;
        self.emptied += other.emptied;
        self.notes.extend(other.notes);
        self.notes.truncate(MAX_NOTES);
    }
}

async fn point(tx: &mut Tx, sql: &'static str) -> Result<(), Error> {
    sqlx::query(sql).execute(&mut **tx).await.map_err(db_err)?;
    Ok(())
}

/// A batch together; when the table refuses it, its rows one by one, without those it refuses.
async fn write(
    tx: &mut Tx,
    scope: Scope,
    table: Uuid,
    plan: &Plan,
    sheet: &Sheet,
    from: usize,
    batch: &[Vec<String>],
) -> Result<Written, Error> {
    let (usual, zone) = writes_days(tx).await?;
    let how = How {
        scope,
        table,
        plan,
        sheet,
        usual,
        zone,
    };
    point(tx, "SAVEPOINT batch").await?;
    match how.attempt(tx, from, batch).await {
        Ok(done) => return Ok(done),
        Err(e) if refused(&e) => point(tx, "ROLLBACK TO SAVEPOINT batch").await?,
        Err(e) => return Err(e),
    }
    let mut all = Written::default();
    for (i, row) in batch.iter().enumerate() {
        point(tx, "SAVEPOINT line").await?;
        match how.attempt(tx, from + i, std::slice::from_ref(row)).await {
            Ok(done) => all.add(done),
            Err(e) if refused(&e) => {
                point(tx, "ROLLBACK TO SAVEPOINT line").await?;
                all.add(Written {
                    skipped: 1,
                    notes: vec![Note {
                        row: sheet.lines.get(from + i).copied().unwrap_or(0),
                        column: None,
                        value: row.iter().find(|v| !v.is_empty()).map(|v| short(v)),
                        code: e.fields.first().map_or("invalid", |f| &f.code).to_owned(),
                    }],
                    ..Written::default()
                });
            }
            Err(e) => return Err(e),
        }
    }
    Ok(all)
}

/// What is wrong with a row, and not with the table or the server.
fn refused(e: &Error) -> bool {
    matches!(e.kind, ErrorKind::Validation | ErrorKind::Conflict) && !is(e, "table_full")
}

fn short(v: &str) -> String {
    v.chars().take(80).collect()
}

struct How<'a> {
    scope: Scope,
    table: Uuid,
    plan: &'a Plan,
    sheet: &'a Sheet,
    usual: DayOrder,
    zone: TimeZone,
}

impl How<'_> {
    async fn attempt(&self, tx: &mut Tx, from: usize, batch: &[Vec<String>]) -> Result<Written, Error> {
        get(tx, self.table).await?;
        let columns: BTreeMap<String, Field> = fields(tx, self.table)
            .await?
            .into_iter()
            .map(|f| (f.key.clone(), f))
            .collect();
        let mut written = Written::default();
        let mut requests = Vec::with_capacity(batch.len());
        for (i, line) in batch.iter().enumerate() {
            let mut cells = Map::new();
            for c in &self.plan.columns {
                // A column that was deleted meanwhile takes nothing.
                let Some(field) = c.into.as_ref().and_then(|k| columns.get(k)) else {
                    continue;
                };
                let said = line.get(c.from).map_or("", String::as_str);
                if said.is_empty() {
                    continue;
                }
                let read = if matches!(field.kind, Kind::Choice | Kind::Tags) {
                    let more = value::missing_choices(field, &json!(said)).len();
                    if said.chars().count() > 80 && field.kind == Kind::Choice {
                        Err("too_long")
                    } else if field.options.choices.len() + more > MAX_CHOICES {
                        Err("too_many")
                    } else {
                        // The choices it lacks are added with the rows.
                        Ok(Some(json!(said)))
                    }
                } else {
                    guess::read(field, said, c.day_order.unwrap_or(self.usual), &self.zone)
                };
                match read {
                    Ok(Some(v)) => {
                        cells.insert(field.key.clone(), v);
                    }
                    Ok(None) => {}
                    Err(code) => {
                        written.emptied += 1;
                        if written.notes.len() < MAX_NOTES {
                            written.notes.push(Note {
                                row: self.sheet.lines.get(from + i).copied().unwrap_or(0),
                                column: self.sheet.columns.get(c.from).cloned(),
                                // What looks like a secret is not repeated.
                                value: (code != "contains_secret").then(|| short(said)),
                                code: code.into(),
                            });
                        }
                    }
                }
            }
            if cells.is_empty() {
                written.skipped += 1;
                if written.notes.len() < MAX_NOTES {
                    written.notes.push(Note {
                        row: self.sheet.lines.get(from + i).copied().unwrap_or(0),
                        column: None,
                        value: None,
                        code: "empty".into(),
                    });
                }
                continue;
            }
            requests.push(RowRequest {
                cells,
                ..RowRequest::default()
            });
        }
        if requests.is_empty() {
            return Ok(written);
        }
        let unique_by = self
            .plan
            .unique_by
            .and_then(|by| self.plan.columns.iter().find(|c| c.from == by))
            .and_then(|c| c.into.clone());
        let saved = rows::save(
            tx,
            Actor::user(self.scope.user_id),
            self.table,
            Saving {
                rows: requests,
                unique_by,
                add_choices: true,
            },
        )
        .await?;
        written.created = i32::try_from(saved.created.len()).unwrap_or(i32::MAX);
        written.updated = i32::try_from(saved.updated.len()).unwrap_or(i32::MAX);
        Ok(written)
    }
}

/// Files nobody decided about, the account of old imports, and those whose job is gone.
pub async fn sweep(db: &Db, now: OffsetDateTime) -> Result<u64, Error> {
    sqlx::query(
        "UPDATE data_imports SET status = 'failed', error_code = 'stopped', content = NULL
         WHERE status = 'running' AND updated_at < $1",
    )
    .bind(now - SILENT)
    .execute(db.system())
    .await
    .map_err(db_err)?;
    sqlx::query("DELETE FROM data_imports WHERE status <> 'running' AND updated_at < $1")
        .bind(now - KEPT)
        .execute(db.system())
        .await
        .map_err(db_err)
        .map(|r| r.rows_affected())
}
