//! The training at its service: sending the examples, its price, its start, and how it goes. Each step is a
//! job that says when to look again, so a worker that restarts goes on.

use bragnan_core::config::TeachingConfig;
use bragnan_core::error::Error;
use bragnan_core::ids::new_id;
use bragnan_db::{Db, Scope, Tx, db_err, sqlx};
use bragnan_queue::{ClaimedJob, Handler, HandlerFuture, JobContext};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use super::services::{Checked, Client, Fault, Look, Pair, Service};
use super::{FOLLOW_KIND, News, Status, Teaching};

/// A service that does not answer for this long is given up: before a training started, and after.
const AWAY_BEFORE: Duration = Duration::minutes(30);
const AWAY_AFTER: Duration = Duration::hours(24);
/// A training asked for longer ago than this, and that is not in the service's list, never started.
const LOST_AFTER: Duration = Duration::minutes(5);
/// The longest a training may take.
const LONGEST: Duration = Duration::days(7);

/// What the service knows it by.
#[derive(Debug, sqlx::FromRow)]
struct Remote {
    service: Option<Service>,
    base_model: Option<String>,
    limit_micros: Option<i64>,
    remote_file: Option<String>,
    asked_at: Option<OffsetDateTime>,
    remote_job: Option<String>,
    cost_id: Option<Uuid>,
    to_cancel: bool,
    away_since: Option<OffsetDateTime>,
}

/// Follows trainings at their service: the job's work, also called directly by tests.
#[derive(Clone)]
pub struct Follower {
    pub config: TeachingConfig,
}

enum After {
    /// Look again in so many seconds.
    Seconds(i64),
    /// It is over.
    Nothing,
}

enum Trouble {
    Here(Error),
    There(Fault),
}

impl From<Error> for Trouble {
    fn from(e: Error) -> Self {
        Self::Here(e)
    }
}

impl From<Fault> for Trouble {
    fn from(f: Fault) -> Self {
        Self::There(f)
    }
}

fn refused(code: &'static str, said: Option<String>) -> Trouble {
    Trouble::There(Fault::Refused(code, said))
}

/// The name of the result: letters, digits and dashes, unlike any other.
fn result_name(name: &str, id: Uuid) -> String {
    let mut out = String::new();
    for c in name.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
        if out.len() >= 40 {
            break;
        }
    }
    let out = out.trim_end_matches('-');
    // The end of the id: its start is the time.
    let id = id.simple().to_string();
    format!("{}-{}", if out.is_empty() { "bragnan" } else { out }, &id[24..])
}

impl Follower {
    /// Does what comes after, and says when to look again.
    pub async fn follow(&self, db: &Db, scope: Scope, id: Uuid) -> Result<(), Error> {
        let mut tx = db.scoped(scope).await?;
        let Some(t) = super::find(&mut tx, id).await? else {
            return Ok(());
        };
        let r: Remote = sqlx::query_as(
            "SELECT service, base_model, limit_micros, remote_file, asked_at, remote_job, cost_id, to_cancel,
                    away_since FROM teachings WHERE id = $1",
        )
        .bind(id)
        .fetch_one(&mut *tx)
        .await
        .map_err(db_err)?;
        tx.commit().await.map_err(db_err)?;
        if !r.to_cancel && !matches!(t.status, Status::Sending | Status::Training) {
            return Ok(());
        }
        let desk = Desk {
            db,
            scope,
            t: &t,
            r: &r,
        };
        let Some(client) = r.service.and_then(|s| Client::of(&self.config, s)) else {
            return desk.over("service_gone", None).await;
        };
        let done = if r.to_cancel {
            desk.cancel(&client).await
        } else {
            let together = self.config.together.as_ref();
            let cap = together.map_or(0, |t| i64::from(t.monthly_usd) * 1_000_000);
            desk.advance(&client, cap).await
        };
        match done {
            Ok(After::Nothing) => Ok(()),
            Ok(After::Seconds(n)) => desk.again(n, false).await,
            Err(Trouble::Here(e)) => Err(e),
            Err(Trouble::There(Fault::Refused(code, said))) => desk.over(code, said).await,
            Err(Trouble::There(Fault::Away(why))) => {
                tracing::info!(teaching = %id, %why, "the training service did not answer");
                let since = r.away_since.unwrap_or_else(OffsetDateTime::now_utc);
                let patience = if r.asked_at.is_some() {
                    AWAY_AFTER
                } else {
                    AWAY_BEFORE
                };
                if OffsetDateTime::now_utc() - since > patience {
                    return desk.over("unavailable", None).await;
                }
                desk.again(60, true).await
            }
        }
    }
}

struct Desk<'a> {
    db: &'a Db,
    scope: Scope,
    t: &'a Teaching,
    r: &'a Remote,
}

enum Lost {
    Found,
    /// It was asked too recently to be sure.
    Unknown,
    Never,
}

impl Desk<'_> {
    async fn tx(&self) -> Result<Tx, Error> {
        self.db.scoped(self.scope).await
    }

    fn base(&self) -> &str {
        self.r.base_model.as_deref().unwrap_or_default()
    }

    async fn again(&self, seconds: i64, away: bool) -> Result<(), Error> {
        let mut tx = self.tx().await?;
        sqlx::query(
            "UPDATE teachings SET away_since = CASE WHEN $2 THEN coalesce(away_since, now()) END WHERE id = $1",
        )
        .bind(self.t.id)
        .bind(away)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
        super::follow_in(&mut tx, self.scope, self.t.id, seconds).await?;
        tx.commit().await.map_err(db_err)
    }

    /// Ends without a model.
    async fn over(&self, code: &str, said: Option<String>) -> Result<(), Error> {
        // Stopped here: only that it may not have stopped there is left to say.
        let stopped = self.r.to_cancel;
        let mut tx = self.tx().await?;
        let done = sqlx::query(
            "UPDATE teachings SET status = CASE WHEN $4 THEN status ELSE 'failed' END, to_cancel = false,
                    error = $2, error_detail = $3, away_since = NULL, finished_at = now()
             WHERE id = $1 AND to_cancel = $4 AND ($4 OR status IN ('sending', 'training'))",
        )
        .bind(self.t.id)
        .bind(if stopped { "not_cancelled" } else { code })
        .bind(said)
        .bind(stopped)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
        if done.rows_affected() == 1 {
            super::tell(&mut tx, self.scope, self.t, News::Failed).await?;
        }
        tx.commit().await.map_err(db_err)
    }

    async fn advance(&self, client: &Client, cap: i64) -> Result<After, Trouble> {
        let (t, r) = (self.t, self.r);
        if OffsetDateTime::now_utc() - t.sent_at.unwrap_or(t.created_at) > LONGEST {
            return Err(refused("unavailable", None));
        }
        let name = result_name(&t.name, t.id);
        if let Some(job) = &r.remote_job {
            return match client.look(job, self.base(), Some(&name)).await? {
                Look::Going(progress) => {
                    self.progress(progress).await?;
                    Ok(After::Seconds(60))
                }
                Look::Done(model) => self.ready(&model).await,
                Look::Failed(said) => Err(refused("training_failed", said)),
                Look::Cancelled => self.stopped_there().await,
            };
        }
        let Some(file) = &r.remote_file else {
            let pairs = self.kept().await?;
            let file = client.upload(client.lines(&t.task, &pairs)).await?;
            self.set_file(&file).await?;
            return Ok(After::Seconds(5));
        };
        if r.asked_at.is_some() {
            self.lost(client, file).await?;
            return Ok(After::Seconds(30));
        }
        match client.checked(file).await? {
            Checked::Waiting => return Ok(After::Seconds(10)),
            Checked::Bad(said) => return Err(refused("examples_refused", said)),
            Checked::Good => {}
        }
        let cost = match client.price(file, self.base()).await? {
            None => None,
            Some(price) => match self.may_spend(price, cap).await? {
                Ok(cost) => Some(cost),
                Err(code) => return Err(refused(code, None)),
            },
        };
        // The mark, before asking. Whoever does not get it, or finds it stopped, asks nothing.
        if !self.mark(cost).await? {
            if let Some(cost) = cost {
                self.unspend(cost).await?;
            }
            return Ok(After::Seconds(30));
        }
        match client.start(file, self.base(), &name).await {
            Ok(job) => {
                self.started(&job).await?;
                Ok(After::Seconds(30))
            }
            Err(Fault::Refused(code, said)) if code != "odd_answer" => {
                self.not_started(cost).await?;
                Err(refused(code, said))
            }
            // Perhaps it started: it is looked for before anything else is asked.
            Err(e) => {
                tracing::warn!(teaching = %t.id, ?e, "no clear answer when starting a training");
                Ok(After::Seconds(60))
            }
        }
    }

    async fn kept(&self) -> Result<Vec<Pair>, Error> {
        let mut tx = self.tx().await?;
        let all = super::examples(&mut tx, self.t.id).await?;
        tx.commit().await.map_err(db_err)?;
        Ok(all
            .into_iter()
            .filter(|e| e.kept)
            .map(|e| Pair {
                question: e.question,
                answer: e.answer,
            })
            .collect())
    }

    async fn set_file(&self, file: &str) -> Result<(), Error> {
        let mut tx = self.tx().await?;
        sqlx::query("UPDATE teachings SET remote_file = $2 WHERE id = $1 AND status = 'sending'")
            .bind(self.t.id)
            .bind(file)
            .execute(&mut *tx)
            .await
            .map_err(db_err)?;
        tx.commit().await.map_err(db_err)
    }

    /// Counts the price, unless it is above a limit. The price is kept either way, to be shown.
    async fn may_spend(&self, price: i64, cap: i64) -> Result<Result<Uuid, &'static str>, Error> {
        let mut tx = self.tx().await?;
        sqlx::query("UPDATE teachings SET price_micros = $2 WHERE id = $1")
            .bind(self.t.id)
            .bind(price)
            .execute(&mut *tx)
            .await
            .map_err(db_err)?;
        let answer = if self.r.limit_micros.is_none_or(|limit| price > limit) {
            Err("too_dear")
        } else {
            let cost = new_id();
            let fits: bool = sqlx::query_scalar("SELECT teachings_spend($1, $2, $3)")
                .bind(cost)
                .bind(price)
                .bind(cap)
                .fetch_one(&mut *tx)
                .await
                .map_err(db_err)?;
            if fits { Ok(cost) } else { Err("month_full") }
        };
        tx.commit().await.map_err(db_err)?;
        Ok(answer)
    }

    async fn unspend(&self, cost: Uuid) -> Result<(), Error> {
        let mut tx = self.tx().await?;
        sqlx::query("SELECT teachings_unspend($1)")
            .bind(cost)
            .execute(&mut *tx)
            .await
            .map_err(db_err)?;
        tx.commit().await.map_err(db_err)
    }

    async fn mark(&self, cost: Option<Uuid>) -> Result<bool, Error> {
        let mut tx = self.tx().await?;
        let done = sqlx::query(
            "UPDATE teachings SET asked_at = now(), cost_id = $2
             WHERE id = $1 AND status = 'sending' AND asked_at IS NULL",
        )
        .bind(self.t.id)
        .bind(cost)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
        tx.commit().await.map_err(db_err)?;
        Ok(done.rows_affected() == 1)
    }

    /// The service has it. When the person stopped it in between, it is stopped there afterwards.
    async fn started(&self, job: &str) -> Result<(), Error> {
        let mut tx = self.tx().await?;
        sqlx::query(
            "UPDATE teachings SET remote_job = $2, away_since = NULL,
                    status = CASE WHEN status = 'sending' THEN 'training' ELSE status END WHERE id = $1",
        )
        .bind(self.t.id)
        .bind(job)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
        tx.commit().await.map_err(db_err)
    }

    /// The service never started it: nothing is owed, and nothing is left to stop.
    async fn not_started(&self, cost: Option<Uuid>) -> Result<(), Error> {
        if let Some(cost) = cost {
            self.unspend(cost).await?;
        }
        let mut tx = self.tx().await?;
        sqlx::query("UPDATE teachings SET asked_at = NULL, cost_id = NULL, to_cancel = false WHERE id = $1")
            .bind(self.t.id)
            .execute(&mut *tx)
            .await
            .map_err(db_err)?;
        tx.commit().await.map_err(db_err)
    }

    /// Looks in the service's list for a training whose start was not answered.
    async fn lost(&self, client: &Client, file: &str) -> Result<Lost, Trouble> {
        if let Some(job) = client.find(file).await? {
            self.started(&job).await?;
            return Ok(Lost::Found);
        }
        let asked = self.r.asked_at.unwrap_or_else(OffsetDateTime::now_utc);
        if OffsetDateTime::now_utc() - asked < LOST_AFTER {
            return Ok(Lost::Unknown);
        }
        self.not_started(self.r.cost_id).await?;
        Ok(Lost::Never)
    }

    async fn progress(&self, percent: Option<i16>) -> Result<(), Error> {
        let mut tx = self.tx().await?;
        sqlx::query("UPDATE teachings SET progress = $2 WHERE id = $1 AND status = 'training'")
            .bind(self.t.id)
            .bind(percent.map(|p| p.clamp(0, 100)))
            .execute(&mut *tx)
            .await
            .map_err(db_err)?;
        tx.commit().await.map_err(db_err)
    }

    async fn ready(&self, model: &str) -> Result<After, Trouble> {
        let mut tx = self.tx().await?;
        let done = sqlx::query(
            "UPDATE teachings SET status = 'ready', model = $2, progress = 100, away_since = NULL,
                    finished_at = now() WHERE id = $1 AND status = 'training'",
        )
        .bind(self.t.id)
        .bind(model)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
        if done.rows_affected() == 1 {
            super::tell(&mut tx, self.scope, self.t, News::Ready).await?;
        }
        tx.commit().await.map_err(db_err)?;
        Ok(After::Nothing)
    }

    /// Someone stopped it at the service.
    async fn stopped_there(&self) -> Result<After, Trouble> {
        let mut tx = self.tx().await?;
        sqlx::query(
            "UPDATE teachings SET status = 'stopped', away_since = NULL, finished_at = now()
             WHERE id = $1 AND status = 'training'",
        )
        .bind(self.t.id)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
        tx.commit().await.map_err(db_err)?;
        Ok(After::Nothing)
    }

    /// Stops at the service what the person stopped here.
    async fn cancel(&self, client: &Client) -> Result<After, Trouble> {
        let Some(job) = &self.r.remote_job else {
            let Some(file) = &self.r.remote_file else {
                self.not_started(self.r.cost_id).await?;
                return Ok(After::Nothing);
            };
            return Ok(match self.lost(client, file).await? {
                Lost::Found => After::Seconds(0),
                Lost::Unknown => After::Seconds(30),
                Lost::Never => After::Nothing,
            });
        };
        if let Err(e) = client.cancel(job).await {
            // Perhaps it ended by itself in between.
            match client.look(job, self.base(), None).await {
                Ok(Look::Done(_) | Look::Failed(_) | Look::Cancelled) => {}
                _ => return Err(e.into()),
            }
        }
        let mut tx = self.tx().await?;
        sqlx::query("UPDATE teachings SET to_cancel = false, away_since = NULL WHERE id = $1")
            .bind(self.t.id)
            .execute(&mut *tx)
            .await
            .map_err(db_err)?;
        tx.commit().await.map_err(db_err)?;
        Ok(After::Nothing)
    }
}

pub struct Follow(pub Follower);

impl Handler for Follow {
    fn kind(&self) -> &'static str {
        FOLLOW_KIND
    }

    fn handle(&self, job: ClaimedJob, ctx: JobContext) -> HandlerFuture {
        let follower = self.0.clone();
        Box::pin(async move {
            let (scope, id) = super::asked(&job)?;
            follower.follow(ctx.db(), scope, id).await.map_err(super::retry)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_name_of_a_result_is_short_and_unlike_another() {
        let id = new_id();
        let name = result_name("Replies to customers, version 2!", id);
        assert!(name.starts_with("replies-to-customers-version-2-"), "{name}");
        let other = result_name("回答", id);
        assert!(other.starts_with("bragnan-"), "{other}");
        assert!(result_name(&"a".repeat(120), id).len() <= 64);
        assert_ne!(result_name("回答", new_id()), other);
    }
}
