//! Durable job queue on PostgreSQL (ADR-0002).
//!
//! Guarantees:
//! * at-least-once execution: a job whose lease expires (worker crash) is re-queued by the reaper;
//!   handlers must therefore be idempotent, and non-idempotent external effects are guarded at the
//!   agent step level (ADR-0005, `uncertain` state) — never blindly replayed;
//! * bounded retries with exponential backoff and full jitter, then dead-letter (`dead`);
//! * idempotency keys unique per (tenant, queue);
//! * enqueue inside a caller transaction = transactional outbox.

mod backoff;
mod expected;
mod worker;

pub use backoff::Backoff;
pub use expected::{expected_secs, kinds, waiting_secs};
pub use worker::{Handler, HandlerFuture, JobContext, JobError, Lane, Worker, WorkerConfig};

use bragnan_core::Error;
use bragnan_db::{Db, Tx, db_err};
use serde_json::Value;
use time::OffsetDateTime;
use uuid::Uuid;

/// How many workers may die while they run a job before it is given up: it may be what kills them.
const MAX_LOST: i32 = 3;

/// Work that nobody waits for: it stays in the queue while the server suffers (ADR-0127), and goes on
/// where it was. What people asked for, their reminders and their automations always run.
pub const OPTIONAL_KINDS: &[&str] = &[
    "agent_import.digest",
    "apps.new_versions",
    "apps.publications_check",
    "apps.python_runtime",
    "automations.care",
    "automations.care_one",
    "bank.sync",
    "contacts.sync",
    "data.copy",
    "files.dates",
    "files.links",
    "files.migrate",
    "goals.check",
    "goals.tick",
    "habits.draft",
    "installs.count",
    "learning.reflect",
    "learning.review",
    "learning.review_one",
    "memory.embed",
    "memory.folders",
    "memory.night",
    "memory.night_one",
    "memory.sweep",
    "memory.tidy_one",
    "models.refresh",
    "sandbox.build_image",
    "security.check",
    "tables.import",
    "tasks.alone",
    "training.step",
    "updates.check",
    "vault.rewrap",
    "vault.sources_sync",
    "workshop.removals",
];

#[derive(Debug, Clone)]
pub struct NewJob {
    pub tenant_id: Option<Uuid>,
    pub queue: String,
    pub kind: String,
    pub payload: Value,
    pub priority: i16,
    pub max_attempts: i32,
    pub run_at: Option<OffsetDateTime>,
    pub idempotency_key: Option<String>,
}

impl NewJob {
    pub fn new(queue: impl Into<String>, kind: impl Into<String>, payload: Value) -> Self {
        Self {
            tenant_id: None,
            queue: queue.into(),
            kind: kind.into(),
            payload,
            priority: 0,
            max_attempts: 5,
            run_at: None,
            idempotency_key: None,
        }
    }
    pub fn tenant(mut self, id: Uuid) -> Self {
        self.tenant_id = Some(id);
        self
    }
    pub fn priority(mut self, p: i16) -> Self {
        self.priority = p;
        self
    }
    pub fn max_attempts(mut self, n: i32) -> Self {
        self.max_attempts = n;
        self
    }
    pub fn run_at(mut self, at: OffsetDateTime) -> Self {
        self.run_at = Some(at);
        self
    }
    pub fn idempotency_key(mut self, key: impl Into<String>) -> Self {
        self.idempotency_key = Some(key.into());
        self
    }
}

/// Result of an enqueue: `created == false` means an equal idempotency key already existed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Enqueued {
    pub id: Uuid,
    pub created: bool,
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct ClaimedJob {
    pub id: Uuid,
    pub tenant_id: Option<Uuid>,
    pub queue: String,
    pub kind: String,
    pub payload: Value,
    pub attempts: i32,
    pub max_attempts: i32,
    /// It ran before and did not finish: it failed, or its worker stopped (which counts no attempt).
    pub resumed: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailOutcome {
    Retrying {
        delay_ms: u64,
    },
    Dead,
    /// The job was no longer leased by this worker (lease lost); nothing changed.
    LeaseLost,
}

#[derive(Clone)]
pub struct Queue {
    db: Db,
    backoff: Backoff,
}

const INSERT_SQL: &str =
    "INSERT INTO jobs (id, tenant_id, queue, kind, payload, priority, max_attempts, run_at, idempotency_key)
     VALUES ($1, $2, $3, $4, $5, $6, $7, coalesce($8, now()), $9)
     ON CONFLICT (coalesce(tenant_id, '00000000-0000-0000-0000-000000000000'::uuid), queue, idempotency_key)
       WHERE idempotency_key IS NOT NULL DO NOTHING";

impl Queue {
    pub fn new(db: Db) -> Self {
        Self {
            db,
            backoff: Backoff::default(),
        }
    }

    pub fn with_backoff(mut self, backoff: Backoff) -> Self {
        self.backoff = backoff;
        self
    }

    pub fn db(&self) -> &Db {
        &self.db
    }

    /// System-path enqueue (scheduler, workers, bootstrap).
    pub async fn enqueue(&self, job: NewJob) -> Result<Enqueued, Error> {
        validate(&job)?;
        let id = bragnan_core::ids::new_id();
        let res = bind_insert(sqlx::query(INSERT_SQL), id, &job)
            .execute(self.db.system())
            .await
            .map_err(db_err)?;
        if res.rows_affected() == 1 {
            return Ok(Enqueued { id, created: true });
        }
        let existing: Uuid = sqlx::query_scalar(
            "SELECT id FROM jobs WHERE coalesce(tenant_id, '00000000-0000-0000-0000-000000000000'::uuid)
               = coalesce($1, '00000000-0000-0000-0000-000000000000'::uuid) AND queue = $2 AND idempotency_key = $3",
        )
        .bind(job.tenant_id)
        .bind(&job.queue)
        .bind(&job.idempotency_key)
        .fetch_one(self.db.system())
        .await
        .map_err(db_err)?;
        Ok(Enqueued {
            id: existing,
            created: false,
        })
    }

    /// Enqueue inside a caller transaction (RLS-scoped or system). The job becomes visible and
    /// workers are notified only if the transaction commits. Returns whether a row was created.
    pub async fn enqueue_in(tx: &mut Tx, job: NewJob) -> Result<bool, Error> {
        validate(&job)?;
        let id = bragnan_core::ids::new_id();
        // Through the SECURITY DEFINER function so RLS-scoped callers can enqueue for their tenant only.
        let created: bool = sqlx::query_scalar("SELECT enqueue_job($1, $2, $3, $4, $5, $6, $7, $8, $9)")
            .bind(id)
            .bind(job.tenant_id)
            .bind(&job.queue)
            .bind(&job.kind)
            .bind(&job.payload)
            .bind(job.priority)
            .bind(job.max_attempts)
            .bind(job.run_at)
            .bind(&job.idempotency_key)
            .fetch_one(&mut **tx)
            .await
            .map_err(db_err)?;
        Ok(created)
    }

    /// Claims up to `limit` ready jobs from `queues` with a lease of `lease_ms`.
    pub async fn claim(
        &self,
        worker_id: &str,
        queues: &[String],
        limit: i64,
        lease_ms: i64,
    ) -> Result<Vec<ClaimedJob>, Error> {
        self.claim_shared(worker_id, queues, limit, lease_ms, None).await
    }

    /// Like [`Queue::claim`], leaving the jobs of someone who already has `per_person` running in
    /// their queue (`user_id` of the payload) for later: one person never takes every place. Claim
    /// one at a time then, since jobs claimed together do not see each other.
    pub async fn claim_shared(
        &self,
        worker_id: &str,
        queues: &[String],
        limit: i64,
        lease_ms: i64,
        per_person: Option<i64>,
    ) -> Result<Vec<ClaimedJob>, Error> {
        sqlx::query_as::<_, ClaimedJob>(
            // UPDATE ... RETURNING does not preserve the subquery order, so re-sort in the outer query.
            "WITH claimed AS (
                 UPDATE jobs SET status = 'running', attempts = attempts + 1, locked_by = $1, started_at = now(),
                        lease_expires_at = now() + ($4 * interval '1 millisecond'), updated_at = now()
                 WHERE id IN (
                     SELECT id FROM jobs
                     WHERE status = 'queued' AND run_at <= now() AND queue = ANY($2)
                       -- The server is about to stop: what is under way ends, nothing else starts.
                       AND NOT EXISTS (SELECT 1 FROM maintenance WHERE until > now())
                       -- The server suffers: what nobody waits for waits (ADR-0127).
                       AND (kind <> ALL($6) OR NOT EXISTS (
                           SELECT 1 FROM host_strain WHERE seen_at > now() - interval '3 minutes'))
                       AND ($5::bigint IS NULL OR $5 > (
                           SELECT count(*) FROM jobs r
                           WHERE r.status = 'running' AND r.queue = jobs.queue
                             AND r.payload->>'user_id' = jobs.payload->>'user_id'))
                     ORDER BY priority DESC, run_at, id
                     LIMIT $3
                     FOR UPDATE SKIP LOCKED)
                 RETURNING id, tenant_id, queue, kind, payload, attempts, max_attempts, priority, run_at,
                           last_error IS NOT NULL AS resumed)
             SELECT id, tenant_id, queue, kind, payload, attempts, max_attempts, resumed
             FROM claimed ORDER BY priority DESC, run_at, id",
        )
        .bind(worker_id)
        .bind(queues)
        .bind(limit)
        .bind(lease_ms)
        .bind(per_person)
        .bind(OPTIONAL_KINDS)
        .fetch_all(self.db.system())
        .await
        .map_err(db_err)
    }

    /// Extends the lease; returns false if this worker no longer owns the job.
    pub async fn heartbeat(&self, id: Uuid, worker_id: &str, lease_ms: i64) -> Result<bool, Error> {
        let res = sqlx::query(
            "UPDATE jobs SET lease_expires_at = now() + ($3 * interval '1 millisecond'), updated_at = now()
             WHERE id = $1 AND locked_by = $2 AND status = 'running'",
        )
        .bind(id)
        .bind(worker_id)
        .bind(lease_ms)
        .execute(self.db.system())
        .await
        .map_err(db_err)?;
        Ok(res.rows_affected() == 1)
    }

    pub async fn complete(&self, id: Uuid, worker_id: &str) -> Result<bool, Error> {
        let res = sqlx::query(
            "UPDATE jobs SET status = 'succeeded', finished_at = now(), updated_at = now(),
                    locked_by = NULL, lease_expires_at = NULL, last_error = NULL
             WHERE id = $1 AND locked_by = $2 AND status = 'running'",
        )
        .bind(id)
        .bind(worker_id)
        .execute(self.db.system())
        .await
        .map_err(db_err)?;
        Ok(res.rows_affected() == 1)
    }

    /// Records a failure. Retryable failures are re-queued with backoff until `max_attempts`.
    pub async fn fail(
        &self,
        id: Uuid,
        worker_id: &str,
        error: &str,
        retryable: bool,
    ) -> Result<FailOutcome, Error> {
        let row: Option<(i32, i32)> = sqlx::query_as(
            "SELECT attempts, max_attempts FROM jobs WHERE id = $1 AND locked_by = $2 AND status = 'running' FOR UPDATE",
        )
        .bind(id)
        .bind(worker_id)
        .fetch_optional(self.db.system())
        .await
        .map_err(db_err)?;
        let Some((attempts, max_attempts)) = row else {
            return Ok(FailOutcome::LeaseLost);
        };
        let error = truncate(error, 2000);
        if retryable && attempts < max_attempts {
            let delay_ms = self.backoff.delay_ms(attempts as u32);
            sqlx::query(
                "UPDATE jobs SET status = 'queued', locked_by = NULL, lease_expires_at = NULL, last_error = $3,
                        run_at = now() + ($4 * interval '1 millisecond'), updated_at = now()
                 WHERE id = $1 AND locked_by = $2",
            )
            .bind(id)
            .bind(worker_id)
            .bind(&error)
            .bind(delay_ms as i64)
            .execute(self.db.system())
            .await
            .map_err(db_err)?;
            Ok(FailOutcome::Retrying { delay_ms })
        } else {
            sqlx::query(
                "UPDATE jobs SET status = 'dead', locked_by = NULL, lease_expires_at = NULL, last_error = $3,
                        finished_at = now(), updated_at = now()
                 WHERE id = $1 AND locked_by = $2",
            )
            .bind(id)
            .bind(worker_id)
            .bind(&error)
            .execute(self.db.system())
            .await
            .map_err(db_err)?;
            Ok(FailOutcome::Dead)
        }
    }

    /// Puts back a job this worker cannot finish because it stops: at once, and without counting the
    /// attempt, so that a job with a single one is not lost to an update.
    pub async fn release(&self, id: Uuid, worker_id: &str) -> Result<bool, Error> {
        let res = sqlx::query(
            "UPDATE jobs SET status = 'queued', attempts = greatest(attempts - 1, 0), locked_by = NULL,
                    lease_expires_at = NULL, run_at = now(), last_error = 'the worker stopped', updated_at = now()
             WHERE id = $1 AND locked_by = $2 AND status = 'running'",
        )
        .bind(id)
        .bind(worker_id)
        .execute(self.db.system())
        .await
        .map_err(db_err)?;
        Ok(res.rows_affected() == 1)
    }

    /// Records that a worker is alive (shown in the Health center), and what it runs on.
    pub async fn worker_alive(
        &self,
        worker_id: &str,
        queues: &[String],
        machine: &Value,
    ) -> Result<(), Error> {
        sqlx::query(
            "INSERT INTO worker_heartbeats (worker_id, queues, version, machine) VALUES ($1, $2, $3, $4)
             ON CONFLICT (worker_id) DO UPDATE SET queues = EXCLUDED.queues, version = EXCLUDED.version,
                                                  machine = EXCLUDED.machine, last_seen_at = now()",
        )
        .bind(worker_id)
        .bind(queues)
        .bind(env!("CARGO_PKG_VERSION"))
        .bind(machine)
        .execute(self.db.system())
        .await
        .map_err(db_err)?;
        Ok(())
    }

    /// Re-queues (or dead-letters) jobs whose lease expired, e.g. after a worker crash.
    /// Returns the number of jobs recovered.
    pub async fn reap_expired(&self) -> Result<u64, Error> {
        let res = sqlx::query(
            "UPDATE jobs SET
                status = CASE WHEN attempts >= max_attempts OR lost + 1 >= $1
                              THEN 'dead'::job_status ELSE 'queued'::job_status END,
                finished_at = CASE WHEN attempts >= max_attempts OR lost + 1 >= $1 THEN now() ELSE NULL END,
                run_at = now() + interval '1 minute' * power(4, least(lost, 6)),
                lost = lost + 1,
                last_error = 'lease expired (worker stopped or crashed)',
                locked_by = NULL, lease_expires_at = NULL, updated_at = now()
             WHERE status = 'running' AND lease_expires_at < now()",
        )
        .bind(MAX_LOST)
        .execute(self.db.system())
        .await
        .map_err(db_err)?;
        Ok(res.rows_affected())
    }

    /// Cancels a queued job. Running jobs observe cancellation through their context.
    pub async fn cancel(&self, id: Uuid) -> Result<bool, Error> {
        let res = sqlx::query(
            "UPDATE jobs SET status = 'cancelled', finished_at = now(), updated_at = now()
             WHERE id = $1 AND status = 'queued'",
        )
        .bind(id)
        .execute(self.db.system())
        .await
        .map_err(db_err)?;
        Ok(res.rows_affected() == 1)
    }

    /// Stops a job wherever it stands, for good (operator action): one that waits never starts, and the
    /// worker of one that runs hears it at once, else at its next heartbeat. Whether there was one.
    pub async fn stop(&self, id: Uuid) -> Result<bool, Error> {
        let res = sqlx::query(
            "WITH stopped AS (
                 UPDATE jobs SET status = 'cancelled', finished_at = now(), updated_at = now(),
                        locked_by = NULL, lease_expires_at = NULL
                 WHERE id = $1 AND status IN ('queued', 'running') RETURNING id)
             SELECT pg_notify('bragnan_jobs_stopped', id::text) FROM stopped",
        )
        .bind(id)
        .fetch_optional(self.db.system())
        .await
        .map_err(db_err)?;
        Ok(res.is_some())
    }

    /// Re-queues a dead-lettered job for one more attempt (operator action).
    pub async fn retry_dead(&self, id: Uuid) -> Result<bool, Error> {
        let res = sqlx::query(
            "UPDATE jobs SET status = 'queued', max_attempts = attempts + 1, lost = 0, run_at = now(), finished_at = NULL,
                    updated_at = now()
             WHERE id = $1 AND status = 'dead'",
        )
        .bind(id)
        .execute(self.db.system())
        .await
        .map_err(db_err)?;
        Ok(res.rows_affected() == 1)
    }

    pub async fn stats(&self) -> Result<Vec<(String, String, i64)>, Error> {
        sqlx::query_as("SELECT queue, status::text, count(*) FROM jobs GROUP BY 1, 2 ORDER BY 1, 2")
            .fetch_all(self.db.system())
            .await
            .map_err(db_err)
    }
}

fn bind_insert<'q>(
    q: sqlx::query::Query<'q, sqlx::Postgres, sqlx::postgres::PgArguments>,
    id: Uuid,
    job: &'q NewJob,
) -> sqlx::query::Query<'q, sqlx::Postgres, sqlx::postgres::PgArguments> {
    q.bind(id)
        .bind(job.tenant_id)
        .bind(&job.queue)
        .bind(&job.kind)
        .bind(&job.payload)
        .bind(job.priority)
        .bind(job.max_attempts)
        .bind(job.run_at)
        .bind(&job.idempotency_key)
}

fn validate(job: &NewJob) -> Result<(), Error> {
    if job.queue.is_empty() || job.queue.len() > 64 {
        return Err(Error::field("queue", "length"));
    }
    if job.kind.is_empty() || job.kind.len() > 128 {
        return Err(Error::field("kind", "length"));
    }
    if !(1..=100).contains(&job.max_attempts) {
        return Err(Error::field("max_attempts", "range"));
    }
    if job
        .idempotency_key
        .as_ref()
        .is_some_and(|k| k.is_empty() || k.len() > 200)
    {
        return Err(Error::field("idempotency_key", "length"));
    }
    Ok(())
}

fn truncate(s: &str, max: usize) -> String {
    if s.len() <= max {
        return s.to_owned();
    }
    let mut end = max;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}…", &s[..end])
}
