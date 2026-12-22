//! Teaching a small model one task (ADR-0114, level 2). The person says what the model must do; their
//! main model writes examples; they read, correct and add to them; then, and only when they ask, the
//! examples go to a service that trains a small model on them ([`training`]).
//!
//! Three rules hold whatever happens. Nothing leaves before the person sends it, from the screen: the
//! assistant can only prepare. No training starts without a price under the limit the person gave and under
//! the one of the instance. And none starts twice: just before asking, a mark is kept; when the answer is
//! lost, the training is looked for in the service's own list.

pub mod services;
pub mod training;
pub mod writing;

use bragnan_core::config::TeachingConfig;
use bragnan_core::error::{Error, ErrorKind};
use bragnan_core::ids::new_id;
use bragnan_db::{Db, Scope, Tx, db_err, sqlx};
use bragnan_queue::{ClaimedJob, JobError, NewJob, Queue};
use serde::{Deserialize, Serialize};
use serde_json::json;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::RUN_QUEUE;
use services::{Client, Service};

/// The worker's everyday queue.
const QUEUE: &str = "default";
/// Some more examples, written by the person's model.
pub const WRITE_KIND: &str = "teaching.write";
/// Where the training is at its service.
pub const FOLLOW_KIND: &str = "teaching.follow";

/// Examples of one training.
pub const MAX_EXAMPLES: i64 = 500;
/// Fewer teach nothing.
pub const MIN_EXAMPLES: i64 = 10;
/// Written when the person does not say how many.
pub const USUAL_EXAMPLES: i32 = 50;
pub const MAX_TASK: usize = 4000;
pub const MAX_TEXT: usize = 8000;
/// Dollars a person may allow for one training: the service charges four at least.
pub const LIMIT_USD: std::ops::RangeInclusive<u32> = 4..=10_000;

/// Why one ends without a model, or before all its examples: codes, whose texts are in the app.
pub const FAILURES: &[&str] = &[
    // Writing.
    "no_model",
    "no_tools",
    "halted",
    "budget",
    "few",
    "teacher_failed",
    // Sending and training.
    "service_gone",
    "unavailable",
    "key_refused",
    "no_credit",
    "no_addons",
    "refused",
    "odd_answer",
    "examples_refused",
    "no_price",
    "too_dear",
    "month_full",
    "training_failed",
    "not_cancelled",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, sqlx::Type, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "text", rename_all = "snake_case")]
#[schema(as = TeachingStatus)]
pub enum Status {
    /// The model writes examples.
    Writing,
    /// They wait for the person.
    Review,
    /// The service checks them and says its price.
    Sending,
    Training,
    Ready,
    Failed,
    Stopped,
}

impl Status {
    pub fn working(self) -> bool {
        matches!(self, Self::Writing | Self::Sending | Self::Training)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, sqlx::FromRow, utoipa::ToSchema)]
pub struct Teaching {
    pub id: Uuid,
    pub name: String,
    /// What the model must do: the instructions it is trained with, to give it again when it is used.
    pub task: String,
    pub status: Status,
    pub wanted: i32,
    /// Examples there are, and those that will be sent.
    pub examples: i64,
    pub kept: i64,
    /// The model that wrote them. Its terms may forbid training another one with what it writes.
    pub teacher: Option<String>,
    pub service: Option<Service>,
    pub base_model: Option<String>,
    /// Millionths of a US dollar.
    pub limit_micros: Option<i64>,
    /// What the service said it would cost.
    pub price_micros: Option<i64>,
    pub progress: Option<i16>,
    /// The name of the result at the service.
    pub model: Option<String>,
    /// Why it failed, or stopped early (a code).
    pub error: Option<String>,
    /// What the service said, in its own words.
    pub error_detail: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339::option")]
    pub sent_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub finished_at: Option<OffsetDateTime>,
}

const TEACHING: &str =
    "SELECT id, name, task, status, wanted, teacher, service, base_model, limit_micros, price_micros,
        progress, model, error, error_detail, created_at, sent_at, finished_at,
        (SELECT count(*) FROM teaching_examples e WHERE e.teaching_id = teachings.id) AS examples,
        (SELECT count(*) FROM teaching_examples e WHERE e.teaching_id = teachings.id AND e.kept) AS kept
     FROM teachings";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, sqlx::Type, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "text", rename_all = "snake_case")]
#[schema(as = TeachingExampleSource)]
pub enum Source {
    Model,
    Person,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, sqlx::FromRow, utoipa::ToSchema)]
#[schema(as = TeachingExample)]
pub struct Example {
    pub id: Uuid,
    pub question: String,
    pub answer: String,
    /// False: it stays here and is not sent.
    pub kept: bool,
    pub source: Source,
}

/// What is asked of a new one.
#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
#[schema(as = NewTeaching)]
pub struct New {
    pub name: String,
    /// What the model must do, as one would tell a person.
    pub task: String,
    /// Examples to write; 50 when absent.
    #[serde(default)]
    pub examples: Option<i32>,
}

#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
#[schema(as = NewTeachingExample)]
pub struct NewExample {
    pub question: String,
    pub answer: String,
}

#[derive(Debug, Clone, Default, Deserialize, utoipa::ToSchema)]
#[schema(as = TeachingExampleChange)]
pub struct ExampleChange {
    #[serde(default)]
    pub question: Option<String>,
    #[serde(default)]
    pub answer: Option<String>,
    #[serde(default)]
    pub kept: Option<bool>,
}

/// Where the examples go, asked by the person from the screen.
#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
#[schema(as = SendTeaching)]
pub struct SendTo {
    pub service: Service,
    /// The small model to start from.
    pub base_model: String,
    /// The most this training may cost, in US dollars. Required where it is billed.
    #[serde(default)]
    pub limit_usd: Option<u32>,
}

fn conflict(message: &'static str) -> Error {
    Error::new(ErrorKind::Conflict, message)
}

fn being_stopped() -> Error {
    conflict("It is being stopped at the service: try again in a moment.")
}

fn a_text(field: &'static str, raw: &str, max: usize) -> Result<String, Error> {
    let text = raw.trim();
    if text.is_empty() {
        return Err(Error::field(field, "required"));
    }
    if text.contains('\0') {
        return Err(Error::field(field, "invalid"));
    }
    if text.chars().count() > max {
        return Err(Error::field(field, "too_long"));
    }
    Ok(text.to_owned())
}

fn a_name(raw: &str) -> Result<String, Error> {
    let name = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    if name.is_empty() || name.chars().count() > 120 || name.chars().any(char::is_control) {
        return Err(Error::field("name", "invalid"));
    }
    Ok(name)
}

pub async fn list(tx: &mut Tx) -> Result<Vec<Teaching>, Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{TEACHING} ORDER BY created_at DESC, id LIMIT 200"
    )))
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

pub async fn get(tx: &mut Tx, id: Uuid) -> Result<Teaching, Error> {
    find(tx, id).await?.ok_or_else(Error::not_found)
}

async fn find(tx: &mut Tx, id: Uuid) -> Result<Option<Teaching>, Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!("{TEACHING} WHERE id = $1")))
        .bind(id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db_err)
}

pub async fn examples(tx: &mut Tx, id: Uuid) -> Result<Vec<Example>, Error> {
    sqlx::query_as(
        "SELECT id, question, answer, kept, source FROM teaching_examples
         WHERE teaching_id = $1 ORDER BY created_at, id",
    )
    .bind(id)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_err)
}

/// Holds the row until the end of the transaction, so that its state does not change meanwhile.
async fn held(tx: &mut Tx, id: Uuid) -> Result<Status, Error> {
    sqlx::query_scalar("SELECT status FROM teachings WHERE id = $1 FOR UPDATE")
        .bind(id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db_err)?
        .ok_or_else(Error::not_found)
}

/// Its examples may change: they are neither being written nor at the service.
async fn open(tx: &mut Tx, id: Uuid) -> Result<(), Error> {
    if held(tx, id).await?.working() {
        return Err(conflict(
            "Wait for the end, or stop it, before changing its examples.",
        ));
    }
    Ok(())
}

fn job(scope: Scope, queue: &str, kind: &str, id: Uuid) -> NewJob {
    NewJob::new(queue, kind, json!({ "user_id": scope.user_id, "id": id }))
        .tenant(scope.tenant_id)
        .max_attempts(5)
}

async fn write_next(tx: &mut Tx, scope: Scope, id: Uuid) -> Result<(), Error> {
    // After what people wait for.
    let more = job(scope, RUN_QUEUE, WRITE_KIND, id).priority(-5);
    Queue::enqueue_in(tx, more).await.map(drop)
}

async fn follow_in(tx: &mut Tx, scope: Scope, id: Uuid, seconds: i64) -> Result<(), Error> {
    let at = OffsetDateTime::now_utc() + Duration::seconds(seconds);
    Queue::enqueue_in(tx, job(scope, QUEUE, FOLLOW_KIND, id).run_at(at))
        .await
        .map(drop)
}

/// One at a time: the unique index refuses the second one.
fn one_at_a_time(e: sqlx::Error) -> Error {
    if e.as_database_error()
        .is_some_and(|d| d.constraint() == Some("teachings_one_at_a_time"))
    {
        return conflict("Another one is being written or trained: wait for it, or stop it.");
    }
    db_err(e)
}

/// Starts writing examples.
pub async fn start(db: &Db, scope: Scope, new: &New) -> Result<Teaching, Error> {
    let name = a_name(&new.name)?;
    let task = a_text("task", &new.task, MAX_TASK)?;
    let wanted = new.examples.unwrap_or(USUAL_EXAMPLES);
    if !(MIN_EXAMPLES..=MAX_EXAMPLES).contains(&i64::from(wanted)) {
        return Err(Error::field("examples", "out_of_range"));
    }
    let mut tx = db.scoped(scope).await?;
    let conversation = new_id();
    let made = sqlx::query(
        "INSERT INTO conversations (id, tenant_id, workspace_id, user_id, agent_id, title, archived_at)
         SELECT $1, $2, a.workspace_id, $3, a.id, $4, now() FROM agents a WHERE a.owner_user_id = $3",
    )
    .bind(conversation)
    .bind(scope.tenant_id)
    .bind(scope.user_id)
    .bind(&name)
    .execute(&mut *tx)
    .await
    .map_err(db_err)?;
    if made.rows_affected() == 0 {
        return Err(Error::not_found());
    }
    let id = new_id();
    sqlx::query(
        "INSERT INTO teachings (id, tenant_id, user_id, name, task, wanted, conversation_id)
         VALUES ($1, $2, $3, $4, $5, $6, $7)",
    )
    .bind(id)
    .bind(scope.tenant_id)
    .bind(scope.user_id)
    .bind(name)
    .bind(task)
    .bind(wanted)
    .bind(conversation)
    .execute(&mut *tx)
    .await
    .map_err(one_at_a_time)?;
    write_next(&mut tx, scope, id).await?;
    let t = get(&mut tx, id).await?;
    tx.commit().await.map_err(db_err)?;
    Ok(t)
}

/// Asks for more examples.
pub async fn write_more(tx: &mut Tx, scope: Scope, id: Uuid, more: i32) -> Result<Teaching, Error> {
    open(tx, id).await?;
    let t = get(tx, id).await?;
    if t.status == Status::Ready {
        return Err(conflict("This one is trained already."));
    }
    let wanted = t.examples + i64::from(more);
    if more < 1 || wanted > MAX_EXAMPLES {
        return Err(Error::field("examples", "out_of_range"));
    }
    // What was stopped here may still have to be stopped at the service.
    let done = sqlx::query(
        "UPDATE teachings SET status = 'writing', wanted = $2, error = NULL, error_detail = NULL,
                finished_at = NULL WHERE id = $1 AND NOT to_cancel",
    )
    .bind(id)
    .bind(i32::try_from(wanted).map_err(Error::internal)?)
    .execute(&mut **tx)
    .await
    .map_err(one_at_a_time)?;
    if done.rows_affected() == 0 {
        return Err(being_stopped());
    }
    write_next(tx, scope, id).await?;
    get(tx, id).await
}

pub async fn rename(tx: &mut Tx, id: Uuid, name: &str) -> Result<Teaching, Error> {
    let name = a_name(name)?;
    sqlx::query("UPDATE teachings SET name = $2 WHERE id = $1")
        .bind(id)
        .bind(name)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    get(tx, id).await
}

async fn room(tx: &mut Tx, id: Uuid) -> Result<i64, Error> {
    let there: i64 = sqlx::query_scalar("SELECT count(*) FROM teaching_examples WHERE teaching_id = $1")
        .bind(id)
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)?;
    Ok(MAX_EXAMPLES - there)
}

/// `None`: the same question is there already.
async fn insert(
    tx: &mut Tx,
    scope: Scope,
    id: Uuid,
    e: &NewExample,
    source: Source,
) -> Result<Option<Example>, Error> {
    let question = a_text("question", &e.question, MAX_TEXT)?;
    let answer = a_text("answer", &e.answer, MAX_TEXT)?;
    sqlx::query_as(
        "INSERT INTO teaching_examples (id, tenant_id, user_id, teaching_id, question, answer, source)
         VALUES ($1, $2, $3, $4, $5, $6, $7) ON CONFLICT DO NOTHING
         RETURNING id, question, answer, kept, source",
    )
    .bind(new_id())
    .bind(scope.tenant_id)
    .bind(scope.user_id)
    .bind(id)
    .bind(question)
    .bind(answer)
    .bind(source)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)
}

/// An example the person writes.
pub async fn add(tx: &mut Tx, scope: Scope, id: Uuid, e: &NewExample) -> Result<Example, Error> {
    open(tx, id).await?;
    if room(tx, id).await? < 1 {
        return Err(Error::field("examples", "out_of_range"));
    }
    insert(tx, scope, id, e, Source::Person)
        .await?
        .ok_or_else(|| Error::field("question", "taken"))
}

/// Corrects an example, or leaves it out.
pub async fn change(tx: &mut Tx, id: Uuid, example: Uuid, c: &ExampleChange) -> Result<Example, Error> {
    open(tx, id).await?;
    let text = |field, v: &Option<String>| v.as_deref().map(|v| a_text(field, v, MAX_TEXT)).transpose();
    let (question, answer) = (text("question", &c.question)?, text("answer", &c.answer)?);
    sqlx::query_as(
        "UPDATE teaching_examples SET question = coalesce($3, question), answer = coalesce($4, answer),
                kept = coalesce($5, kept)
         WHERE id = $2 AND teaching_id = $1 RETURNING id, question, answer, kept, source",
    )
    .bind(id)
    .bind(example)
    .bind(question)
    .bind(answer)
    .bind(c.kept)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|e| {
        if e.as_database_error()
            .is_some_and(|d| d.constraint() == Some("teaching_examples_question"))
        {
            Error::field("question", "taken")
        } else {
            db_err(e)
        }
    })?
    .ok_or_else(Error::not_found)
}

/// Stops the writing, whose examples stay, or the training.
pub async fn stop(tx: &mut Tx, scope: Scope, id: Uuid) -> Result<Teaching, Error> {
    match held(tx, id).await? {
        Status::Writing => {
            sqlx::query("UPDATE teachings SET status = 'review' WHERE id = $1")
                .bind(id)
                .execute(&mut **tx)
                .await
                .map_err(db_err)?;
        }
        Status::Sending | Status::Training => {
            sqlx::query(
                "UPDATE teachings SET status = 'stopped', finished_at = now(), away_since = NULL,
                        to_cancel = asked_at IS NOT NULL WHERE id = $1",
            )
            .bind(id)
            .execute(&mut **tx)
            .await
            .map_err(db_err)?;
            follow_in(tx, scope, id, 0).await?;
        }
        _ => {}
    }
    get(tx, id).await
}

/// Deletes it with its examples. What the service made stays there.
pub async fn delete(tx: &mut Tx, id: Uuid) -> Result<(), Error> {
    if held(tx, id).await?.working() {
        return Err(conflict("Stop it before deleting it."));
    }
    let gone = sqlx::query("DELETE FROM teachings WHERE id = $1 AND NOT to_cancel")
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    if gone.rows_affected() == 0 {
        return Err(being_stopped());
    }
    Ok(())
}

/// Sends the examples to a service: only ever asked by the person, from the screen.
pub async fn send(
    tx: &mut Tx,
    scope: Scope,
    cfg: &TeachingConfig,
    id: Uuid,
    to: &SendTo,
) -> Result<Teaching, Error> {
    if Client::of(cfg, to.service).is_none() {
        return Err(Error::field("service", "not_set_up"));
    }
    let base = to.base_model.trim();
    if !to.service.takes(base) {
        return Err(Error::field("base_model", "invalid"));
    }
    let limit = match (to.service, to.limit_usd) {
        (Service::Localai, _) => None,
        (Service::Together, Some(n)) if LIMIT_USD.contains(&n) => Some(i64::from(n) * 1_000_000),
        (Service::Together, Some(_)) => return Err(Error::field("limit_usd", "out_of_range")),
        (Service::Together, None) => return Err(Error::field("limit_usd", "required")),
    };
    open(tx, id).await?;
    let t = get(tx, id).await?;
    if t.status == Status::Ready {
        return Err(conflict("This one is trained already."));
    }
    if t.kept < MIN_EXAMPLES {
        return Err(Error::field("examples", "too_few"));
    }
    let done = sqlx::query(
        "UPDATE teachings SET status = 'sending', service = $2, base_model = $3, limit_micros = $4,
                price_micros = NULL, remote_file = NULL, asked_at = NULL, remote_job = NULL, cost_id = NULL,
                away_since = NULL, progress = NULL, model = NULL, error = NULL, error_detail = NULL,
                sent_at = now(), finished_at = NULL
         WHERE id = $1 AND NOT to_cancel",
    )
    .bind(id)
    .bind(to.service)
    .bind(base)
    .bind(limit)
    .execute(&mut **tx)
    .await
    .map_err(one_at_a_time)?;
    if done.rows_affected() == 0 {
        return Err(being_stopped());
    }
    follow_in(tx, scope, id, 0).await?;
    get(tx, id).await
}

/// What everyone's trainings may still cost at Together these thirty days, in millionths of a dollar.
pub async fn left_this_month(tx: &mut Tx, cfg: &TeachingConfig) -> Result<Option<i64>, Error> {
    let Some(t) = &cfg.together else {
        return Ok(None);
    };
    let spent: i64 = sqlx::query_scalar("SELECT teachings_spent()")
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)?;
    Ok(Some((i64::from(t.monthly_usd) * 1_000_000 - spent).max(0)))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum News {
    /// The examples wait for the person.
    Review,
    Ready,
    Failed,
}

/// Says in the inbox that it waits for the person, or how it ended.
async fn tell(tx: &mut Tx, scope: Scope, t: &Teaching, news: News) -> Result<(), Error> {
    let locale: String = sqlx::query_scalar("SELECT locale FROM users WHERE id = app_user()")
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)?;
    let texts = bragnan_notify::text::texts(&locale);
    let (title, body) = match news {
        News::Review => (texts.teaching_review_title, texts.teaching_review_body),
        News::Ready => (texts.training_ready_title, texts.teaching_ready_body),
        News::Failed => (texts.training_failed_title, texts.teaching_failed_body),
    };
    bragnan_notify::notify(
        tx,
        bragnan_notify::New {
            user_id: scope.user_id,
            kind: "training.finished",
            title: bragnan_notify::text::fill(title, &[("name", &t.name)]),
            body: Some(body.to_owned()),
            subject: json!({ "kind": "teaching", "id": t.id }),
            priority: bragnan_notify::Priority::Normal,
            group_key: Some("training".into()),
            dedup_key: None,
        },
    )
    .await
    .map(drop)
}

#[derive(Deserialize)]
struct Asked {
    user_id: Uuid,
    id: Uuid,
}

/// Whose job it is, and which teaching it is about.
fn asked(job: &ClaimedJob) -> Result<(Scope, Uuid), JobError> {
    let a: Asked =
        serde_json::from_value(job.payload.clone()).map_err(|e| JobError::Permanent(e.to_string()))?;
    let tenant_id = job
        .tenant_id
        .ok_or_else(|| JobError::Permanent("no tenant".into()))?;
    let scope = Scope {
        tenant_id,
        user_id: a.user_id,
    };
    Ok((scope, a.id))
}

fn retry(e: Error) -> JobError {
    JobError::Retryable(e.message)
}
