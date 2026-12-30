//! The examples, written by the person's main model a few at a time. Each time is a request like another:
//! it is in Activity, it counts against the budgets, and the stop switch of the assistants stops it.

use std::sync::Arc;

use bragnan_core::config::Mode;
use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{Db, Scope, Tx, db_err, sqlx};
use bragnan_queue::{ClaimedJob, Handler, HandlerFuture, JobContext};
use bragnan_vault::Envelope;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use super::{NewExample, News, Source, Status, Teaching, WRITE_KIND};
use crate::executor::{self, ReadEnd, Reading};
use crate::memory::Embedders;
use crate::reliability::Reliability;
use crate::runs;

/// Asked of the model at once: a short answer is a better one, and a worker that stops loses little.
const AT_ONCE: i64 = 10;
/// Model turns for them: saving, a correction, the closing line.
const TURNS: usize = 4;
/// Questions already asked, shown to the model so that it finds others.
const SHOWN: i64 = 120;

const TEACH: &str = "You write examples that will teach a small model one single task. What the person wants of \
that model is under “The task”. Each example is what the small model will receive (`question`) and the ideal \
answer (`answer`), exactly as it should be given: its tone, its length and its format are what the small model \
will copy.\n\
- Vary them: common cases and rare ones, short and long, well written and careless, easy and difficult, and a few \
where the right answer is to say that something is missing or cannot be done.\n\
- Make them true to life, with invented people, companies and numbers. Never use what you know of the user.\n\
- Be right: an error in an example is an error taught. Leave out a case you are not sure of.\n\
- Write them in the language the task is written in, unless it asks for another one.\n\
- Do not write again a question that exists already.\n\
Call save_examples once with all of them, then answer with one short line.";

/// Writes the examples: the job's work, also called directly by tests.
#[derive(Clone)]
pub struct Teacher {
    pub envelope: Envelope,
    pub mode: Mode,
    pub embedders: Embedders,
    pub reliability: Reliability,
}

impl Teacher {
    /// Writes some examples, and asks for others until there are enough.
    pub async fn write(
        &self,
        db: &Db,
        scope: Scope,
        id: Uuid,
        cancel: &CancellationToken,
    ) -> Result<(), Error> {
        let mut tx = db.scoped(scope).await?;
        let Some(t) = super::find(&mut tx, id)
            .await?
            .filter(|t| t.status == Status::Writing)
        else {
            return Ok(());
        };
        let missing = i64::from(t.wanted) - t.examples;
        if missing < 1 {
            return written(tx, scope, &t, None).await;
        }
        let conversation: Option<Uuid> =
            sqlx::query_scalar("SELECT conversation_id FROM teachings WHERE id = $1")
                .bind(id)
                .fetch_one(&mut *tx)
                .await
                .map_err(db_err)?;
        let Some(conversation) = conversation else {
            return written(tx, scope, &t, Some("teacher_failed")).await;
        };
        let there: Vec<String> = sqlx::query_scalar(
            "SELECT left(question, 160) FROM teaching_examples WHERE teaching_id = $1
             ORDER BY created_at DESC, id DESC LIMIT $2",
        )
        .bind(id)
        .bind(SHOWN)
        .fetch_all(&mut *tx)
        .await
        .map_err(db_err)?;
        tx.commit().await.map_err(db_err)?;

        let count = missing.min(AT_ONCE);
        let run = runs::start_reading(db, scope, conversation, None, "teaching").await?;
        let tools = crate::tools::teaching::writing(id, count);
        let end = executor::read(
            db,
            &self.envelope,
            self.mode,
            &self.embedders,
            scope,
            &run,
            Reading {
                system: TEACH.to_owned(),
                context: known(&there),
                input: format!("Write {count} examples.\n\nThe task:\n{}", t.task),
                tools: &tools,
                max_turns: TURNS,
                light: false,
            },
            self.reliability,
            cancel,
        )
        .await
        .map_err(|e| Error::new(ErrorKind::Internal, format!("{e:?}")))?;
        if cancel.is_cancelled() {
            return Err(Error::new(ErrorKind::Unavailable, "the worker stopped"));
        }

        let mut tx = db.scoped(scope).await?;
        // Stopped or deleted in between.
        match super::held(&mut tx, id).await {
            Ok(Status::Writing) => {}
            Ok(_) => return Ok(()),
            Err(e) if e.kind == ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(e),
        }
        sqlx::query(
            "UPDATE teachings SET teacher = coalesce(
                (SELECT left(u.model, 300) FROM usage_records u WHERE u.run_id = $2
                  ORDER BY u.created_at DESC LIMIT 1), teacher) WHERE id = $1",
        )
        .bind(id)
        .bind(run.id)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
        let now = super::get(&mut tx, id).await?;
        let why = match end {
            _ if now.examples >= i64::from(now.wanted) => None,
            ReadEnd::Budget => Some("budget"),
            // The person stopped the request from Activity.
            ReadEnd::Cancelled => None,
            ReadEnd::Failed { code, .. } => Some(match code.as_str() {
                "no_model_provider" => "no_model",
                "model_without_tools" => "no_tools",
                "agent_halted" => "halted",
                _ => "teacher_failed",
            }),
            ReadEnd::Read(_) if now.examples > t.examples => {
                super::write_next(&mut tx, scope, id).await?;
                return tx.commit().await.map_err(db_err);
            }
            // It finds nothing new any more.
            ReadEnd::Read(_) => Some("few"),
        };
        written(tx, scope, &now, why).await
    }

    /// The worker tried enough times.
    pub async fn give_up(&self, db: &Db, scope: Scope, id: Uuid) -> Result<(), Error> {
        let mut tx = db.scoped(scope).await?;
        match super::find(&mut tx, id).await? {
            Some(t) => written(tx, scope, &t, Some("teacher_failed")).await,
            None => Ok(()),
        }
    }
}

fn known(questions: &[String]) -> String {
    if questions.is_empty() {
        return "No example exists yet.".to_owned();
    }
    let lines: Vec<String> = questions
        .iter()
        .map(|q| format!("- {}", q.split_whitespace().collect::<Vec<_>>().join(" ")))
        .collect();
    format!("Questions that exist already:\n{}", lines.join("\n"))
}

/// The writing ends, with what there is.
async fn written(mut tx: Tx, scope: Scope, t: &Teaching, why: Option<&str>) -> Result<(), Error> {
    let (status, news) = if t.examples == 0 {
        (Status::Failed, News::Failed)
    } else {
        (Status::Review, News::Review)
    };
    let done = sqlx::query(
        "UPDATE teachings SET status = $2, error = $3, finished_at = CASE WHEN $4 THEN now() END
         WHERE id = $1 AND status = 'writing'",
    )
    .bind(t.id)
    .bind(status)
    .bind(why.or((status == Status::Failed).then_some("few")))
    .bind(status == Status::Failed)
    .execute(&mut *tx)
    .await
    .map_err(db_err)?;
    if done.rows_affected() == 1 {
        super::tell(&mut tx, scope, t, news).await?;
    }
    tx.commit().await.map_err(db_err)
}

/// Keeps what the model wrote, while the person still wants it. Returns how many were new, or what to
/// tell the model.
pub(crate) async fn save(
    db: &Db,
    scope: Scope,
    id: Uuid,
    pairs: &[NewExample],
) -> Result<Result<usize, &'static str>, Error> {
    let mut tx = db.scoped(scope).await?;
    match super::held(&mut tx, id).await {
        Ok(Status::Writing) => {}
        Ok(_) => return Ok(Err("The person stopped it: save nothing more and end.")),
        Err(e) if e.kind == ErrorKind::NotFound => {
            return Ok(Err("The person deleted it: save nothing more and end."));
        }
        Err(e) => return Err(e),
    }
    let room = usize::try_from(super::room(&mut tx, id).await?).unwrap_or(0);
    let mut new = 0;
    for p in pairs.iter().take(room) {
        if super::insert(&mut tx, scope, id, p, Source::Model)
            .await?
            .is_some()
        {
            new += 1;
        }
    }
    tx.commit().await.map_err(db_err)?;
    Ok(Ok(new))
}

pub struct Write(pub Teacher);

impl Handler for Write {
    fn kind(&self) -> &'static str {
        WRITE_KIND
    }

    fn handle(&self, job: ClaimedJob, ctx: JobContext) -> HandlerFuture {
        let teacher = Arc::new(self.0.clone());
        Box::pin(async move {
            let (scope, id) = super::asked(&job)?;
            let Err(e) = teacher.write(ctx.db(), scope, id, &ctx.cancel).await else {
                return Ok(());
            };
            // The last attempt says so to the person instead of leaving it unfinished.
            if job.attempts >= job.max_attempts && !ctx.cancel.is_cancelled() {
                teacher.give_up(ctx.db(), scope, id).await.map_err(super::retry)?;
            }
            Err(super::retry(e))
        })
    }
}
