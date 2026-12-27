// cspell:ignore Soci Société Chiffre affaires
//! Training (ADR-0114): a person's own models, trained on their tables.
//!
//! The program is Bragnan's (`kits/training/table.py`), never the model's: how a training is judged is not
//! a choice. It runs step by step in a workshop named by the training, with the machine learning kit and
//! without network; each step is a job, so a server that restarts goes on where it was. The model comes
//! back as an ONNX file, numbers and no program, and is only ever opened in a workshop.

use std::collections::BTreeMap;

use bragnan_core::error::{Error, ErrorKind};
use bragnan_core::ids::new_id;
use bragnan_db::{Db, Scope, Tx, db_err, sqlx};
use bragnan_files::{self as files, Limits, Stores, Upload};
use bragnan_queue::{NewJob, Queue};
use bragnan_sandbox::client::SandboxClient;
use bragnan_sandbox::workshop::{OpenRequest, Reach};
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use sqlx::types::Json;
use time::OffsetDateTime;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::workshops::Opened;

/// The worker's everyday queue.
const QUEUE: &str = "default";
/// One step of a training.
pub const STEP_KIND: &str = "training.step";
/// One use of a model.
pub const PREDICT_KIND: &str = "training.predict";

const PROGRAM: &str = include_str!("../../../kits/training/table.py");
/// The kit it needs, since the version that has what the program uses.
pub const KIT: &str = "ml";
const KIT_SINCE: [u32; 3] = [2026, 12, 1];
/// What one command may take, as the driver limits it.
const STEP_SECONDS: u64 = 290;
/// The largest table, and the largest model.
pub const MAX_TABLE: u64 = 200 * 1024 * 1024;
const MAX_MODEL: u64 = 512 * 1024 * 1024;
const MAX_REPORT: u64 = 4 * 1024 * 1024;
/// How much of a table is read to know its columns.
const HEAD: u64 = 256 * 1024;
/// Rows typed by hand at once.
pub const MAX_TYPED: usize = 20;
/// Uses of models a person may have waiting.
const MAX_WAITING: i64 = 5;
const MAX_NAME: usize = 120;

/// What is foreseen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = TrainingGoal)]
pub enum Goal {
    /// How much: a price, a duration.
    Number,
    /// Which one: leaves or stays, a kind.
    Category,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, sqlx::Type, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "text", rename_all = "snake_case")]
#[schema(as = TrainingStatus)]
pub enum Status {
    Queued,
    Training,
    Ready,
    Failed,
    Stopped,
}

impl Status {
    pub fn working(self) -> bool {
        matches!(self, Self::Queued | Self::Training)
    }
}

/// What the program is asked, as it reads it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
#[schema(as = TrainingJob)]
pub struct Job {
    pub goal: Goal,
    /// The column to foresee.
    pub target: String,
    pub separator: String,
    /// A column of dates: the model is judged on the last rows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub order: Option<String>,
    /// Columns left out at the person's request.
    #[serde(default)]
    pub ignore: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
#[schema(as = TrainingColumnUsed)]
pub struct Used {
    pub name: String,
    /// `number`, `date` or `category`.
    pub kind: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
#[schema(as = TrainingColumnLeftOut)]
pub struct LeftOut {
    pub name: String,
    /// `asked`, `empty`, `constant`, `identifier` or `text`.
    pub why: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
#[schema(as = TrainingRows)]
pub struct Rows {
    pub learned: u64,
    /// Never seen by the model: what it is measured on.
    pub aside: u64,
    /// The column of dates the rows were ordered by.
    pub by_time: Option<String>,
}

/// Something to know when reading the report.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
#[schema(as = TrainingNote)]
pub struct Note {
    /// `first_rows`, `few_rows`, `rare_values` or `too_good`.
    pub code: String,
    #[serde(default)]
    pub count: Option<u64>,
    #[serde(default)]
    pub values: Vec<String>,
}

/// For a category: `accuracy`, `balanced`, `f1`. For a number: `mean_error`, `large_errors`, `explained`.
pub type Measures = BTreeMap<String, Option<f64>>;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
#[schema(as = TrainingTried)]
pub struct Tried {
    /// `linear`, `forest` or `boosting`.
    pub method: String,
    /// None when it was too slow for this server.
    pub score: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = TrainingBetter)]
pub enum Better {
    Yes,
    Unsure,
    No,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
#[schema(as = TrainingMatter)]
pub struct Matter {
    pub name: String,
    /// From 0 to 1, of what all the columns count for.
    pub share: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
#[schema(as = TrainingConfusion)]
pub struct Confusion {
    pub values: Vec<String>,
    /// For each true value, how many times the model said each one.
    pub counts: Vec<Vec<u64>>,
}

/// What was measured, on rows the model never saw. Read from the program's file: anything else in it is
/// dropped.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
#[schema(as = TrainingReport)]
pub struct Report {
    pub rows: Rows,
    pub columns: Vec<Used>,
    pub left_out: Vec<LeftOut>,
    pub notes: Vec<Note>,
    /// The same measures for a guess: the usual value, or the middle one.
    pub baseline: Measures,
    pub tried: Vec<Tried>,
    pub method: String,
    pub measures: Measures,
    /// Better than the guess.
    pub better: Better,
    pub matters: Vec<Matter>,
    #[serde(default)]
    pub confusion: Option<Confusion>,
    /// For a number: some true values, each with what the model said.
    #[serde(default)]
    #[schema(value_type = Vec<Vec<Option<f64>>>)]
    pub pairs: Vec<(Option<f64>, Option<f64>)>,
}

#[derive(Debug, Clone, PartialEq, Serialize, sqlx::FromRow, utoipa::ToSchema)]
pub struct Training {
    pub id: Uuid,
    pub name: String,
    pub status: Status,
    #[schema(value_type = Job)]
    pub job: Json<Job>,
    /// The table; none once it is deleted from Files.
    pub file_id: Option<Uuid>,
    pub file_name: String,
    /// Steps done, of how many.
    pub part: i32,
    pub parts: i32,
    #[schema(value_type = Option<Report>)]
    pub report: Option<Json<Report>>,
    /// The ONNX file in Files.
    pub model_file_id: Option<Uuid>,
    /// Why it failed (a code).
    pub error: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339::option")]
    pub finished_at: Option<OffsetDateTime>,
}

/// A file in the trash is no longer there, until it is taken out of it.
const TRAINING: &str =
    "SELECT id, name, status, job, file_name, part, parts, report, error, created_at, finished_at,
    (SELECT f.id FROM files f WHERE f.id = trainings.file_id AND f.deleted_at IS NULL) AS file_id,
    (SELECT f.id FROM files f WHERE f.id = trainings.model_file_id AND f.deleted_at IS NULL) AS model_file_id
    FROM trainings";

/// What a model said.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
#[schema(as = TrainingAnswer)]
pub struct Answer {
    pub rows: u64,
    /// The column that was added.
    pub column: String,
    /// Columns the model knows and the table does not have.
    pub missing: Vec<String>,
    /// The first rows, with what the model said.
    pub first: Vec<Map<String, Value>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, sqlx::Type, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "text", rename_all = "snake_case")]
#[schema(as = PredictionStatus)]
pub enum UseStatus {
    Queued,
    Ready,
    Failed,
}

/// One use of a model: a table, or rows typed by hand.
#[derive(Debug, Clone, PartialEq, Serialize, sqlx::FromRow, utoipa::ToSchema)]
#[schema(as = TrainingPrediction)]
pub struct Prediction {
    pub id: Uuid,
    pub training_id: Uuid,
    pub file_id: Option<Uuid>,
    /// None for rows typed by hand.
    pub file_name: Option<String>,
    pub status: UseStatus,
    #[schema(value_type = Option<Answer>)]
    pub result: Option<Json<Answer>>,
    /// The table with the answers, in Files.
    pub result_file_id: Option<Uuid>,
    pub error: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

const PREDICTION: &str = "SELECT id, training_id, file_name, status, result, error, created_at,
    (SELECT f.id FROM files f WHERE f.id = training_predictions.file_id AND f.deleted_at IS NULL) AS file_id,
    (SELECT f.id FROM files f WHERE f.id = training_predictions.result_file_id AND f.deleted_at IS NULL)
        AS result_file_id
    FROM training_predictions";

/// What is asked of a new training.
#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
#[schema(as = NewTraining)]
pub struct New {
    pub name: String,
    pub file_id: Uuid,
    pub goal: Goal,
    /// The column to foresee.
    pub target: String,
    /// A column of dates, when what comes later is to be foreseen.
    #[serde(default)]
    pub order: Option<String>,
    /// Columns the model must not use.
    #[serde(default)]
    pub ignore: Vec<String>,
}

/// What a model is asked: a table of Files, or rows typed by hand.
#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
#[schema(as = NewPrediction)]
pub struct Ask {
    #[serde(default)]
    pub file_id: Option<Uuid>,
    /// Values by column, at most 20 rows.
    #[serde(default)]
    pub rows: Option<Vec<BTreeMap<String, String>>>,
}

/// Why nothing can be trained here now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = TrainingMissing)]
pub enum Missing {
    /// The workshop is off, or there is no code sandbox.
    Workshop,
    /// The machine learning kit is not installed.
    Kit,
    /// It is, in a version before training.
    KitUpdate,
}

fn since(folder: &str) -> bool {
    let version: Vec<u32> = folder
        .split_once('-')
        .map(|(_, v)| v.split('.').map(|n| n.parse().unwrap_or(0)).collect())
        .unwrap_or_default();
    version.as_slice() >= KIT_SINCE.as_slice()
}

/// The folder of the kit, or what is missing. `workshop`: the feature is on.
pub async fn kit(db: &Db, workshop: bool) -> Result<Result<String, Missing>, Error> {
    kit_of(db, workshop, KIT, since).await
}

/// The same for another kit, in a version `since` accepts.
pub(crate) async fn kit_of(
    db: &Db,
    workshop: bool,
    id: &str,
    since: fn(&str) -> bool,
) -> Result<Result<String, Missing>, Error> {
    if !workshop {
        return Ok(Err(Missing::Workshop));
    }
    let folder = crate::kits::installed(db)
        .await?
        .into_iter()
        .find_map(|(k, folder)| (k.id == id).then_some(folder));
    Ok(match folder {
        None => Err(Missing::Kit),
        Some(f) if !since(&f) => Err(Missing::KitUpdate),
        Some(f) => Ok(f),
    })
}

// ── Tables ──────────────────────────────────────────────────────────────────

/// A column of a table, from its first rows.
#[derive(Debug, Clone, PartialEq, Serialize, utoipa::ToSchema)]
#[schema(as = TableColumn)]
pub struct Column {
    pub name: String,
    /// Some of its values.
    pub examples: Vec<String>,
    /// Those are all numbers.
    pub number: bool,
    /// Those are all dates.
    pub date: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, utoipa::ToSchema)]
#[schema(as = TableColumns)]
pub struct Table {
    pub separator: String,
    pub columns: Vec<Column>,
}

/// Windows' own letters, for the tables spreadsheets save there.
const WINDOWS: [char; 32] = [
    '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž', '\u{8f}', '\u{90}',
    '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9d}', 'ž', 'Ÿ',
];

/// The text of the start of a file, up to its last whole line when it was cut.
fn text_of(head: &[u8], cut: bool) -> String {
    let head = match head.iter().rposition(|b| *b == b'\n') {
        Some(end) if cut => &head[..=end],
        _ => head,
    };
    match std::str::from_utf8(head) {
        Ok(text) => text.trim_start_matches('\u{feff}').to_owned(),
        Err(_) => head
            .iter()
            .map(|b| match b {
                0x80..=0x9f => WINDOWS[usize::from(b - 0x80)],
                _ => char::from(*b),
            })
            .collect(),
    }
}

fn is_number(v: &str) -> bool {
    let v: String = v.chars().filter(|c| !c.is_whitespace()).collect();
    v.parse::<f64>().is_ok_and(f64::is_finite)
        || v.replace('.', "")
            .replace(',', ".")
            .parse::<f64>()
            .is_ok_and(f64::is_finite)
}

fn is_date(v: &str) -> bool {
    let day = v.get(..10).unwrap_or_default().as_bytes();
    day.len() == 10
        && day.iter().enumerate().all(|(i, b)| match i {
            4 | 7 => *b == b'-',
            _ => b.is_ascii_digit(),
        })
}

/// The columns of a table, read from its start. `None`: this is not one.
fn read_table(head: &[u8], cut: bool) -> Option<Table> {
    let text = text_of(head, cut);
    let rows_with = |separator: u8| -> Vec<Vec<String>> {
        csv::ReaderBuilder::new()
            .delimiter(separator)
            .has_headers(false)
            .flexible(true)
            .from_reader(text.as_bytes())
            .records()
            .take(200)
            .map_while(Result::ok)
            .map(|r| r.iter().map(|v| v.trim().to_owned()).collect())
            .collect()
    };
    // The separator that cuts every row the same way, in the most columns.
    let (separator, rows) = (*b",;\t|")
        .into_iter()
        .map(|s| (s, rows_with(s)))
        .filter(|(_, rows)| {
            let wide = rows.first().map_or(0, Vec::len);
            let same = rows.iter().filter(|r| r.len() == wide).count();
            wide > 1 && rows.len() > 1 && same * 20 >= rows.len() * 19
        })
        .max_by_key(|(_, rows)| rows[0].len())?;
    let columns = rows[0]
        .iter()
        .enumerate()
        .map(|(i, name)| {
            let filled: Vec<&String> = rows[1..]
                .iter()
                .filter_map(|r| r.get(i))
                .filter(|v| !v.is_empty())
                .collect();
            let mut examples: Vec<String> = Vec::new();
            for v in &filled {
                let v: String = v.chars().take(60).collect();
                if examples.len() < 3 && !examples.contains(&v) {
                    examples.push(v);
                }
            }
            Column {
                name: name.clone(),
                examples,
                number: !filled.is_empty() && filled.iter().all(|v| is_number(v)),
                date: !filled.is_empty() && filled.iter().all(|v| is_date(v)),
            }
        })
        .collect();
    Some(Table {
        separator: char::from(separator).to_string(),
        columns,
    })
}

/// The columns of a table of Files.
pub async fn table(db: &Db, stores: &Stores, scope: Scope, file_id: Uuid) -> Result<(Table, String), Error> {
    let mut tx = db.scoped(scope).await?;
    if files::get(&mut tx, file_id).await?.deleted_at.is_some() {
        return Err(Error::not_found());
    }
    let d = files::download(&mut tx, file_id, None).await?;
    tx.commit().await.map_err(db_err)?;
    if d.size == 0 {
        return Err(Error::field("file_id", "unreadable"));
    }
    if d.size > MAX_TABLE as i64 {
        return Err(Error::field("file_id", "too_large"));
    }
    let size = d.size as u64;
    let mut body = files::open_range(stores, db.system(), &d, 0, size.min(HEAD) - 1).await?;
    let mut head = Vec::new();
    while let Some(chunk) = body.next().await {
        head.extend_from_slice(
            &chunk
                .map_err(|_| Error::new(ErrorKind::Unavailable, "The file could not be read from Files."))?,
        );
    }
    let table = read_table(&head, size > HEAD).ok_or_else(|| Error::field("file_id", "unreadable"))?;
    let mut names: Vec<&str> = table.columns.iter().map(|c| c.name.as_str()).collect();
    names.sort_unstable();
    if names.windows(2).any(|w| w[0] == w[1]) {
        return Err(Error::field("file_id", "same_names"));
    }
    Ok((table, d.name))
}

// ── What people ask ─────────────────────────────────────────────────────────

pub async fn list(tx: &mut Tx) -> Result<Vec<Training>, Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{TRAINING} ORDER BY created_at DESC, id LIMIT 200"
    )))
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

pub async fn get(tx: &mut Tx, id: Uuid) -> Result<Training, Error> {
    find(tx, id).await?.ok_or_else(Error::not_found)
}

async fn find(tx: &mut Tx, id: Uuid) -> Result<Option<Training>, Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!("{TRAINING} WHERE id = $1")))
        .bind(id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db_err)
}

/// The latest uses of a model.
pub async fn predictions(tx: &mut Tx, training: Uuid) -> Result<Vec<Prediction>, Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{PREDICTION} WHERE training_id = $1 ORDER BY created_at DESC, id LIMIT 20"
    )))
    .bind(training)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

pub async fn prediction(tx: &mut Tx, id: Uuid) -> Result<Prediction, Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!("{PREDICTION} WHERE id = $1")))
        .bind(id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db_err)?
        .ok_or_else(Error::not_found)
}

pub(crate) fn a_name(raw: &str) -> Result<String, Error> {
    let name = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    if name.is_empty() || name.chars().count() > MAX_NAME || name.chars().any(char::is_control) {
        return Err(Error::field("name", "invalid"));
    }
    Ok(name)
}

fn a_job(scope: Scope, kind: &str, id: Uuid) -> NewJob {
    NewJob::new(QUEUE, kind, json!({ "user_id": scope.user_id, "id": id }))
        .tenant(scope.tenant_id)
        .max_attempts(4)
}

pub(crate) async fn enqueue(
    tx: &mut Tx,
    scope: Scope,
    kind: &str,
    id: Uuid,
    key: String,
) -> Result<(), Error> {
    let job = a_job(scope, kind, id).idempotency_key(key);
    Queue::enqueue_in(tx, job).await.map(drop)
}

/// Puts a job off: the server is at another training.
pub async fn later(queue: &Queue, scope: Scope, kind: &str, id: Uuid) -> Result<(), Error> {
    let at = OffsetDateTime::now_utc() + time::Duration::seconds(5);
    queue.enqueue(a_job(scope, kind, id).run_at(at)).await.map(drop)
}

/// Starts a training: the table is looked at first, so that a wrong column is said at once.
pub async fn start(
    db: &Db,
    stores: &Stores,
    scope: Scope,
    new: &New,
    run_id: Option<Uuid>,
) -> Result<Training, Error> {
    let name = a_name(&new.name)?;
    let (table, file_name) = table(db, stores, scope, new.file_id).await?;
    let known = |column: &str| table.columns.iter().any(|c| c.name == column);
    if !known(&new.target) {
        return Err(Error::field("target", "unknown_column"));
    }
    if new.order.as_ref().is_some_and(|o| !known(o) || *o == new.target) {
        return Err(Error::field("order", "unknown_column"));
    }
    if new.ignore.iter().any(|c| !known(c) || *c == new.target) {
        return Err(Error::field("ignore", "unknown_column"));
    }
    let job = Job {
        goal: new.goal,
        target: new.target.clone(),
        separator: table.separator,
        order: new.order.clone(),
        ignore: new.ignore.clone(),
    };
    let id = new_id();
    let mut tx = db.scoped(scope).await?;
    // The index refuses a second one at the same time.
    let added = sqlx::query(
        "INSERT INTO trainings (id, tenant_id, user_id, name, job, file_id, file_name, run_id)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
         ON CONFLICT (user_id) WHERE status IN ('queued', 'training') DO NOTHING",
    )
    .bind(id)
    .bind(scope.tenant_id)
    .bind(scope.user_id)
    .bind(name)
    .bind(Json(&job))
    .bind(new.file_id)
    .bind(file_name)
    .bind(run_id)
    .execute(&mut *tx)
    .await
    .map_err(db_err)?;
    if added.rows_affected() == 0 {
        return Err(Error::new(
            ErrorKind::Conflict,
            "A model is being trained already: wait for it, or stop it.",
        ));
    }
    enqueue(&mut tx, scope, STEP_KIND, id, format!("training:{id}:0")).await?;
    let t = get(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(t)
}

pub async fn rename(tx: &mut Tx, id: Uuid, name: &str) -> Result<Training, Error> {
    let name = a_name(name)?;
    sqlx::query("UPDATE trainings SET name = $2 WHERE id = $1")
        .bind(id)
        .bind(name)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    get(tx, id).await
}

/// Stops a training: the worker ends the step it is at.
pub async fn stop(tx: &mut Tx, id: Uuid) -> Result<Training, Error> {
    sqlx::query(
        "UPDATE trainings SET status = 'stopped', finished_at = now()
         WHERE id = $1 AND status IN ('queued', 'training')",
    )
    .bind(id)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    get(tx, id).await
}

/// Deletes a training and its report. The model stays in Files, where the person deletes it.
pub async fn delete(tx: &mut Tx, id: Uuid) -> Result<(), Error> {
    let gone = sqlx::query("DELETE FROM trainings WHERE id = $1")
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    if gone.rows_affected() == 0 {
        return Err(Error::not_found());
    }
    Ok(())
}

/// Asks a model.
pub async fn ask(db: &Db, stores: &Stores, scope: Scope, id: Uuid, what: &Ask) -> Result<Prediction, Error> {
    let mut tx = db.scoped(scope).await?;
    let t = get(&mut tx, id).await?;
    let waiting: i64 =
        sqlx::query_scalar("SELECT count(*) FROM training_predictions WHERE status = 'queued'")
            .fetch_one(&mut *tx)
            .await
            .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    let Some(report) = t.report.as_ref().filter(|_| t.status == Status::Ready) else {
        return Err(Error::new(ErrorKind::Conflict, "This model is not ready."));
    };
    if t.model_file_id.is_none() {
        return Err(Error::field("training", "model_gone"));
    }
    if waiting >= MAX_WAITING {
        return Err(Error::new(
            ErrorKind::RateLimited,
            "Several tables are waiting already: wait for the first answers.",
        ));
    }
    let (file, rows, separator) = match (what.file_id, &what.rows) {
        (Some(file), None) => {
            let (table, name) = table(db, stores, scope, file).await?;
            let known = |c: &Used| table.columns.iter().any(|t| t.name == c.name);
            if !report.columns.iter().any(known) {
                return Err(Error::field("file_id", "no_known_column"));
            }
            (Some((file, name)), None, table.separator)
        }
        (None, Some(rows)) => {
            if rows.is_empty() || rows.len() > MAX_TYPED {
                return Err(Error::field("rows", "invalid"));
            }
            let known = |c: &String| report.columns.iter().any(|u| u.name == *c);
            if rows
                .iter()
                .any(|r| !r.keys().all(known) || r.values().any(|v| v.len() > 2000))
            {
                return Err(Error::field("rows", "unknown_column"));
            }
            if rows.iter().any(|r| r.values().all(|v| v.trim().is_empty())) {
                return Err(Error::field("rows", "empty"));
            }
            (None, Some(Json(rows)), ",".to_owned())
        }
        _ => return Err(Error::field("file_id", "required")),
    };
    let (file_id, file_name) = file.unzip();
    let use_id = new_id();
    let mut tx = db.scoped(scope).await?;
    sqlx::query(
        "INSERT INTO training_predictions (id, tenant_id, user_id, training_id, file_id, file_name, separator, rows)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
    )
    .bind(use_id)
    .bind(scope.tenant_id)
    .bind(scope.user_id)
    .bind(id)
    .bind(file_id)
    .bind(file_name)
    .bind(separator)
    .bind(rows)
    .execute(&mut *tx)
    .await
    .map_err(db_err)?;
    enqueue(
        &mut tx,
        scope,
        PREDICT_KIND,
        use_id,
        format!("prediction:{use_id}"),
    )
    .await?;
    let p = prediction(&mut tx, use_id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(p)
}

// ── The work ────────────────────────────────────────────────────────────────

/// Why the program refuses a table, as it says it. Anything else it could say is `crashed`.
pub const REFUSALS: &[&str] = &[
    "unreadable",
    "same_names",
    "no_target",
    "target_not_a_number",
    "too_few_rows",
    "target_constant",
    "target_changes",
    "too_many_values",
    "too_many_columns",
    "no_column",
    "too_slow",
    "no_known_column",
];

/// Why a training or a use of a model ends without a result, besides [`REFUSALS`].
pub const FAILURES: &[&str] = &[
    "crashed",
    "file_gone",
    "model_gone",
    "no_workshop",
    "no_space",
    "unavailable",
];

/// What the worker works with.
pub struct Desk<'a> {
    pub db: &'a Db,
    pub client: &'a SandboxClient,
    pub stores: &'a Stores,
    pub limits: Limits,
    /// The workshop feature is on.
    pub workshop: bool,
    pub scope: Scope,
}

/// A program of Bragnan that runs in a workshop, and where the state of its work is.
#[derive(Clone, Copy)]
pub(crate) struct Program {
    pub file: &'static str,
    pub kit: &'static str,
    /// Whether the work goes on, by its id.
    pub status: &'static str,
}

const TABLES: Program = Program {
    file: "table.py",
    kit: KIT,
    status: "SELECT status FROM trainings WHERE id = $1",
};

/// How a piece of work ended, short of an error worth trying again.
pub(crate) enum Ended {
    Refused(&'static str),
    Said(Value),
    /// Out of time or of memory.
    TooMuch,
    /// Stopped by the person, or deleted.
    Gone,
}

/// The program's last line. `None` when it is not what it says.
fn said(result: &Value) -> Option<Value> {
    let line = result["stdout"].as_str()?.trim_end().lines().last()?;
    serde_json::from_str::<Value>(line).ok().filter(Value::is_object)
}

fn refusal(said: &Value) -> Option<&'static str> {
    let code = said.get("refused")?.as_str().unwrap_or_default();
    Some(
        REFUSALS
            .iter()
            .find(|c| **c == code)
            .copied()
            .unwrap_or("crashed"),
    )
}

/// The rows typed by hand, as the program reads a table.
fn as_table(rows: &[BTreeMap<String, String>]) -> Result<Vec<u8>, Error> {
    let mut names: Vec<&String> = rows.iter().flat_map(BTreeMap::keys).collect();
    names.sort_unstable();
    names.dedup();
    let mut w = csv::Writer::from_writer(Vec::new());
    w.write_record(&names).map_err(Error::internal)?;
    for row in rows {
        w.write_record(names.iter().map(|n| row.get(*n).map_or("", String::as_str)))
            .map_err(Error::internal)?;
    }
    w.into_inner().map_err(|e| Error::internal(e.into_error()))
}

fn stem(name: &str) -> &str {
    name.rsplit_once('.')
        .map_or(name, |(s, _)| s)
        .trim_end_matches('.')
}

impl Desk<'_> {
    pub(crate) async fn tx(&self) -> Result<Tx, Error> {
        self.db.scoped(self.scope).await
    }

    async fn status(&self, of: Program, id: Uuid) -> Result<Option<Status>, Error> {
        let mut tx = self.tx().await?;
        let s = sqlx::query_scalar(of.status)
            .bind(id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(db_err)?;
        tx.commit().await.map_err(db_err)?;
        Ok(s)
    }

    /// Runs the program, and gives up when the training is stopped or deleted.
    pub(crate) async fn run(
        &self,
        program: Program,
        there: &Opened<'_>,
        word: &str,
        training: Option<Uuid>,
    ) -> Result<Ended, Error> {
        let Program { file, kit, .. } = program;
        let command = format!("\"$KIT_{}/bin/python\" {file} {word}", kit.to_uppercase());
        let params = json!({ "command": command, "timeout_secs": STEP_SECONDS });
        let stopped = async {
            loop {
                tokio::time::sleep(std::time::Duration::from_secs(2)).await;
                if let Some(id) = training
                    && let Ok(s) = self.status(program, id).await
                    && !s.is_some_and(Status::working)
                {
                    return;
                }
            }
        };
        let result = tokio::select! {
            r = there.call("run", &params) => r,
            () = stopped => return Ok(Ended::Gone),
        };
        let result = match result {
            Ok(r) => r,
            // The controller stopped the workshop: no more memory, or no more space.
            Err(e) if e.kind == ErrorKind::Validation => return Ok(Ended::TooMuch),
            Err(e) => return Err(e),
        };
        // Linux stops a program that has no more memory with a signal: bash says 137.
        if result["timed_out"].as_bool() == Some(true)
            || matches!(result["exit_code"].as_i64(), Some(137 | -9))
        {
            return Ok(Ended::TooMuch);
        }
        Ok(match said(&result) {
            Some(v) if result["exit_code"].as_i64() == Some(0) => match refusal(&v) {
                Some(code) => Ended::Refused(code),
                None => Ended::Said(v),
            },
            _ => {
                tracing::warn!(
                    said = crate::workshops::end_of(&result),
                    "the training program did not answer"
                );
                Ended::Refused("crashed")
            }
        })
    }

    pub(crate) fn opened(folder: &str) -> OpenRequest {
        OpenRequest {
            reach: Reach::Nothing,
            allow: None,
            out: None,
            kits: vec![folder.to_owned()],
        }
    }

    /// Deletes a workshop now; the hourly job does it when this fails.
    pub(crate) async fn leave(&self, id: Uuid) {
        if self.client.delete_workshop(id).await.is_err() {
            let kept =
                sqlx::query("INSERT INTO workshop_removals (workshop_id) VALUES ($1) ON CONFLICT DO NOTHING")
                    .bind(id)
                    .execute(self.db.system())
                    .await;
            if let Err(e) = kept {
                tracing::warn!(error = %e, "a workshop could not be marked for removal");
            }
        }
    }

    /// Does the next step of a training, and asks for the one after.
    pub async fn step(&self, id: Uuid) -> Result<(), Error> {
        let mut tx = self.tx().await?;
        let t = find(&mut tx, id).await?;
        tx.commit().await.map_err(db_err)?;
        let Some(t) = t.filter(|t| t.status.working()) else {
            self.leave(id).await;
            return Ok(());
        };
        let folder = match kit(self.db, self.workshop).await? {
            Ok(folder) => folder,
            Err(_) => return self.fail(&t, "no_workshop").await,
        };
        let open = Self::opened(&folder);
        let there = Opened {
            client: self.client,
            id,
            open: &open,
        };
        if t.status == Status::Queued
            && let Some(code) = self.prepare(&there, &t).await?
        {
            return self.fail(&t, code).await;
        }
        let ended = match self.run(TABLES, &there, "step", Some(id)).await? {
            Ended::TooMuch => self.run(TABLES, &there, "skip", Some(id)).await?,
            other => other,
        };
        let progress = match ended {
            Ended::Gone => {
                self.leave(id).await;
                return Ok(());
            }
            Ended::TooMuch => return self.fail(&t, "too_slow").await,
            Ended::Refused(code) => return self.fail(&t, code).await,
            Ended::Said(v) => v,
        };
        let count = |k: &str| progress[k].as_i64().and_then(|n| i32::try_from(n).ok());
        let (Some(part), Some(parts)) = (count("part"), count("parts")) else {
            return self.fail(&t, "crashed").await;
        };
        if progress["done"].as_bool() == Some(true) {
            return self.finish(&there, &t, parts).await;
        }
        let mut tx = self.tx().await?;
        sqlx::query(
            "UPDATE trainings SET part = least($2, $3), parts = $3
             WHERE id = $1 AND status IN ('queued', 'training') AND $2 >= 0 AND $3 > 0",
        )
        .bind(id)
        .bind(part)
        .bind(parts)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
        enqueue(
            &mut tx,
            self.scope,
            STEP_KIND,
            id,
            format!("training:{id}:{part}"),
        )
        .await?;
        tx.commit().await.map_err(db_err)
    }

    /// Puts the table and the program in the workshop.
    async fn prepare(&self, there: &Opened<'_>, t: &Training) -> Result<Option<&'static str>, Error> {
        let Some(file) = t.file_id else {
            return Ok(Some("file_gone"));
        };
        let mut tx = self.tx().await?;
        let d = files::download(&mut tx, file, None).await;
        tx.commit().await.map_err(db_err)?;
        let Ok(d) = d else {
            return Ok(Some("file_gone"));
        };
        there.bring(self.db, self.stores, &d, "data.csv").await?;
        there.write("table.py", PROGRAM.as_bytes()).await?;
        let job = serde_json::to_vec(&t.job.0).map_err(Error::internal)?;
        there.write("job.json", &job).await?;
        let mut tx = self.tx().await?;
        sqlx::query("UPDATE trainings SET status = 'training' WHERE id = $1 AND status = 'queued'")
            .bind(t.id)
            .execute(&mut *tx)
            .await
            .map_err(db_err)?;
        tx.commit().await.map_err(db_err)?;
        Ok(None)
    }

    /// Stores a file of the workshop in Files. `Err` inside: a code.
    pub(crate) async fn keep(
        &self,
        there: &Opened<'_>,
        path: &str,
        name: String,
        training: Uuid,
    ) -> Result<Result<Uuid, &'static str>, Error> {
        let staged = there.take(self.stores, path, MAX_MODEL).await?;
        let up = Upload {
            name,
            provenance: Some(json!({ "source": "agent", "from": "training", "training_id": training })),
            ..Default::default()
        };
        let stored = files::store_upload(self.db, self.stores, self.scope, &up, &staged, self.limits).await;
        staged.discard().await;
        match stored {
            Ok(f) => {
                let mut tx = self.tx().await?;
                files::places::put(&mut tx, f.id, files::places::Place::Made).await?;
                tx.commit().await.map_err(db_err)?;
                Ok(Ok(f.id))
            }
            // The person's quota.
            Err(e)
                if matches!(
                    e.kind,
                    ErrorKind::PayloadTooLarge | ErrorKind::Validation | ErrorKind::Conflict
                ) =>
            {
                Ok(Err("no_space"))
            }
            Err(e) => Err(e),
        }
    }

    async fn finish(&self, there: &Opened<'_>, t: &Training, parts: i32) -> Result<(), Error> {
        let staged = there.take(self.stores, "report.json", MAX_REPORT).await?;
        let read = tokio::fs::read(&staged.path).await;
        staged.discard().await;
        let read = read.map_err(Error::internal)?;
        let Ok(report) = serde_json::from_slice::<Report>(&read) else {
            return self.fail(t, "crashed").await;
        };
        let model = match self
            .keep(
                there,
                "model.onnx",
                format!("{}.onnx", t.name.replace(['/', '\\'], "-")),
                t.id,
            )
            .await?
        {
            Ok(file) => file,
            Err(code) => return self.fail(t, code).await,
        };
        let mut tx = self.tx().await?;
        let done = sqlx::query(
            "UPDATE trainings SET status = 'ready', part = $2, parts = $2, report = $3, model_file_id = $4,
                    finished_at = now()
             WHERE id = $1 AND status = 'training'",
        )
        .bind(t.id)
        .bind(parts)
        .bind(Json(&report))
        .bind(model)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
        if done.rows_affected() == 1 {
            self.tell(&mut tx, t, Some(report.better)).await?;
        } else {
            // Stopped in between: nothing is left of it.
            files::trash(&mut tx, model).await?;
        }
        tx.commit().await.map_err(db_err)?;
        self.leave(t.id).await;
        Ok(())
    }

    /// Ends a training without a model.
    async fn fail(&self, t: &Training, code: &str) -> Result<(), Error> {
        let mut tx = self.tx().await?;
        let done = sqlx::query(
            "UPDATE trainings SET status = 'failed', error = $2, finished_at = now()
             WHERE id = $1 AND status IN ('queued', 'training')",
        )
        .bind(t.id)
        .bind(code)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
        if done.rows_affected() == 1 {
            self.tell(&mut tx, t, None).await?;
        }
        tx.commit().await.map_err(db_err)?;
        self.leave(t.id).await;
        Ok(())
    }

    /// The worker tried enough times.
    pub async fn give_up(&self, id: Uuid) -> Result<(), Error> {
        let mut tx = self.tx().await?;
        let t = find(&mut tx, id).await?;
        tx.commit().await.map_err(db_err)?;
        match t {
            Some(t) => self.fail(&t, "unavailable").await,
            None => Ok(()),
        }
    }

    /// Says in the inbox how it ended.
    async fn tell(&self, tx: &mut Tx, t: &Training, better: Option<Better>) -> Result<(), Error> {
        let locale: String = sqlx::query_scalar("SELECT locale FROM users WHERE id = app_user()")
            .fetch_one(&mut **tx)
            .await
            .map_err(db_err)?;
        let texts = bragnan_notify::text::texts(&locale);
        let (title, body) = match better {
            Some(Better::Yes) => (texts.training_ready_title, texts.training_better),
            Some(Better::Unsure) => (texts.training_ready_title, texts.training_unsure),
            Some(Better::No) => (texts.training_ready_title, texts.training_no_better),
            None => (texts.training_failed_title, texts.training_failed_body),
        };
        bragnan_notify::notify(
            tx,
            bragnan_notify::New {
                user_id: self.scope.user_id,
                kind: "training.finished",
                title: bragnan_notify::text::fill(title, &[("name", &t.name)]),
                body: Some(body.to_owned()),
                subject: json!({ "kind": "training", "id": t.id }),
                priority: bragnan_notify::Priority::Normal,
                group_key: Some("training".into()),
                dedup_key: Some(format!("training:{}", t.id)),
            },
        )
        .await
        .map(drop)
    }

    /// Answers one use of a model.
    pub async fn predict(&self, id: Uuid) -> Result<(), Error> {
        type Waiting = (
            Uuid,
            Option<Uuid>,
            Option<String>,
            String,
            Option<Json<Vec<BTreeMap<String, String>>>>,
        );
        let mut tx = self.tx().await?;
        let asked: Option<Waiting> = sqlx::query_as(
            "SELECT training_id,
                    (SELECT f.id FROM files f WHERE f.id = p.file_id AND f.deleted_at IS NULL),
                    file_name, separator, rows
             FROM training_predictions p WHERE id = $1 AND status = 'queued'",
        )
        .bind(id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(db_err)?;
        let Some((training, file, file_name, separator, rows)) = asked else {
            return Ok(());
        };
        let t = get(&mut tx, training).await?;
        let model = match t.model_file_id {
            Some(m) => files::download(&mut tx, m, None).await.ok(),
            None => None,
        };
        let data = match file {
            Some(f) => files::download(&mut tx, f, None).await.ok(),
            None => None,
        };
        tx.commit().await.map_err(db_err)?;

        let Some(model) = model else {
            return self.cannot(id, "model_gone").await;
        };
        if rows.is_none() && data.is_none() {
            return self.cannot(id, "file_gone").await;
        }
        let folder = match kit(self.db, self.workshop).await? {
            Ok(folder) => folder,
            Err(_) => return self.cannot(id, "no_workshop").await,
        };
        let open = Self::opened(&folder);
        let there = Opened {
            client: self.client,
            id,
            open: &open,
        };
        there.write("table.py", PROGRAM.as_bytes()).await?;
        let job = json!({ "separator": separator }).to_string();
        there.write("job.json", job.as_bytes()).await?;
        there.bring(self.db, self.stores, &model, "model.onnx").await?;
        match (&rows, &data) {
            (Some(rows), _) => there.write("rows.csv", &as_table(rows)?).await?,
            (None, Some(d)) => there.bring(self.db, self.stores, d, "rows.csv").await?,
            (None, None) => {}
        }
        let answer = match self.run(TABLES, &there, "predict", None).await? {
            Ended::Said(v) => v,
            Ended::Refused(code) => return self.cannot(id, code).await,
            Ended::TooMuch | Ended::Gone => return self.cannot(id, "too_slow").await,
        };
        let Ok(answer) = serde_json::from_value::<Answer>(answer) else {
            return self.cannot(id, "crashed").await;
        };
        let kept = match file_name {
            Some(name) => {
                let name = format!("{} ({}).csv", stem(&name), t.name.replace(['/', '\\'], "-"));
                match self.keep(&there, "predictions.csv", name, training).await? {
                    Ok(f) => Some(f),
                    Err(code) => return self.cannot(id, code).await,
                }
            }
            None => None,
        };
        let mut tx = self.tx().await?;
        sqlx::query(
            "UPDATE training_predictions SET status = 'ready', result = $2, result_file_id = $3 WHERE id = $1",
        )
        .bind(id)
        .bind(Json(&answer))
        .bind(kept)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
        tx.commit().await.map_err(db_err)?;
        self.leave(id).await;
        Ok(())
    }

    /// Ends a use of a model without an answer.
    pub async fn cannot(&self, id: Uuid, code: &str) -> Result<(), Error> {
        let mut tx = self.tx().await?;
        sqlx::query(
            "UPDATE training_predictions SET status = 'failed', error = $2 WHERE id = $1 AND status = 'queued'",
        )
        .bind(id)
        .bind(code)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
        tx.commit().await.map_err(db_err)?;
        self.leave(id).await;
        Ok(())
    }
}

/// Waits for something to end, at most `limit`, looking every second. For the assistant's tools.
pub(crate) async fn wait<T, F>(
    cancel: &CancellationToken,
    limit: std::time::Duration,
    mut look: impl FnMut() -> F,
    ended: impl Fn(&T) -> bool,
) -> Result<T, Error>
where
    F: Future<Output = Result<T, Error>>,
{
    let until = tokio::time::Instant::now() + limit;
    loop {
        let now = look().await?;
        if ended(&now) || cancel.is_cancelled() || tokio::time::Instant::now() >= until {
            return Ok(now);
        }
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn a_table_is_known_from_its_first_rows() {
        let t = read_table(
            "\u{feff}Town;Size;Rent, per month;Seen\nLyon;42,5;800;2026-01-02\nParis;1 020;1.200,50;2026-02-03\n"
                .as_bytes(),
            false,
        )
        .unwrap();
        assert_eq!(t.separator, ";");
        let named: Vec<(&str, bool, bool)> = t
            .columns
            .iter()
            .map(|c| (c.name.as_str(), c.number, c.date))
            .collect();
        assert_eq!(
            named,
            [
                ("Town", false, false),
                ("Size", true, false),
                ("Rent, per month", true, false),
                ("Seen", false, true)
            ]
        );
        assert_eq!(t.columns[0].examples, ["Lyon", "Paris"]);
    }

    #[test]
    fn quotes_tabs_and_older_alphabets_are_read() {
        let t = read_table(b"a\tb\n\"one\ntwo\"\t2\n3\t4\n", false).unwrap();
        assert_eq!(
            (t.separator.as_str(), t.columns[0].examples[0].as_str()),
            ("\t", "one\ntwo")
        );
        // A spreadsheet of Windows: é and ’ in its own letters.
        let t = read_table(b"Soci\xe9t\xe9,Chiffre d\x92affaires\nA,1\n", false).unwrap();
        assert_eq!(t.columns[0].name, "Société");
        assert_eq!(t.columns[1].name, "Chiffre d’affaires");
        // The last line, cut in the middle, is not read.
        let t = read_table(b"a,b\n1,2\n3,4\n5", true).unwrap();
        assert_eq!(t.columns[0].examples, ["1", "3"]);
    }

    #[test]
    fn what_is_not_a_table_is_refused() {
        for text in [
            "",
            "just words\nand more words\n",
            "a,b\n",
            "{\"a\": 1,\n\"b\": 2}\n",
        ] {
            assert_eq!(read_table(text.as_bytes(), false), None, "{text:?}");
        }
    }

    #[test]
    fn a_kit_from_before_training_is_not_enough() {
        for (folder, enough) in [
            ("ml-2026.12", false),
            ("ml-2026.12.1", true),
            ("ml-2027.3", true),
            ("ml-2026.9.4", false),
            ("ml", false),
        ] {
            assert_eq!(since(folder), enough, "{folder}");
        }
        // The one of this version is.
        assert!(since(&crate::kits::find(KIT).unwrap().folder()));
    }

    #[test]
    fn rows_typed_by_hand_become_a_table() {
        let rows = [
            BTreeMap::from([
                ("size".to_owned(), "42".to_owned()),
                ("town".to_owned(), "a, \"b\"".to_owned()),
            ]),
            BTreeMap::from([("size".to_owned(), "50".to_owned())]),
        ];
        assert_eq!(
            String::from_utf8(as_table(&rows).unwrap()).unwrap(),
            "size,town\n42,\"a, \"\"b\"\"\"\n50,\n"
        );
    }

    #[test]
    fn only_what_the_program_may_say_is_believed() {
        let result = |line: &str| json!({ "stdout": format!("a warning\n\n{line}\n") });
        assert_eq!(
            said(&result("{\"refused\": \"too_few_rows\"}"))
                .as_ref()
                .and_then(refusal),
            Some("too_few_rows")
        );
        assert_eq!(
            said(&result("{\"refused\": \"<b>hello</b>\"}"))
                .as_ref()
                .and_then(refusal),
            Some("crashed")
        );
        assert_eq!(said(&result("Killed")), None);
        // Every refusal of the program is known here.
        let program: std::collections::BTreeSet<&str> = PROGRAM
            .split("Refused(\"")
            .skip(1)
            .filter_map(|s| s.split('"').next())
            .collect();
        assert_eq!(program, REFUSALS.iter().copied().collect());
    }
}
