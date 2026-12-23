#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Integration tests for the durable queue. Requires PostgreSQL (`make up`).

use std::{
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use bragnan_db::{sqlx, testing::fresh_db};
use bragnan_queue::{
    Backoff, ClaimedJob, FailOutcome, Handler, HandlerFuture, JobContext, JobError, Lane, NewJob, Queue,
    Worker, WorkerConfig,
};
use serde_json::json;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

fn q(name: &str) -> Vec<String> {
    vec![name.to_string()]
}

async fn status(queue: &Queue, id: Uuid) -> (String, i32) {
    sqlx::query_as("SELECT status::text, attempts FROM jobs WHERE id = $1")
        .bind(id)
        .fetch_one(queue.db().system())
        .await
        .expect("status")
}

#[tokio::test]
async fn idempotency_key_deduplicates() {
    let queue = Queue::new(fresh_db().await);
    let a = queue
        .enqueue(NewJob::new("default", "k", json!({})).idempotency_key("abc"))
        .await
        .expect("enqueue");
    let b = queue
        .enqueue(NewJob::new("default", "k", json!({})).idempotency_key("abc"))
        .await
        .expect("enqueue");
    assert!(a.created);
    assert!(!b.created);
    assert_eq!(a.id, b.id);
}

#[tokio::test]
async fn concurrent_claims_never_overlap() {
    let queue = Queue::new(fresh_db().await);
    for i in 0..50 {
        queue
            .enqueue(NewJob::new("c", "k", json!({ "i": i })))
            .await
            .expect("enqueue");
    }
    let mut handles = Vec::new();
    for w in 0..5 {
        let queue = queue.clone();
        handles.push(tokio::spawn(async move {
            let mut got = Vec::new();
            loop {
                let jobs = queue
                    .claim(&format!("w{w}"), &q("c"), 3, 60_000)
                    .await
                    .expect("claim");
                if jobs.is_empty() {
                    break;
                }
                got.extend(jobs.into_iter().map(|j| j.id));
            }
            got
        }));
    }
    let mut all = Vec::new();
    for h in handles {
        all.extend(h.await.expect("join"));
    }
    let total = all.len();
    all.sort();
    all.dedup();
    assert_eq!(total, 50, "every job claimed");
    assert_eq!(all.len(), 50, "no job claimed twice");
}

#[tokio::test]
async fn retries_then_dead_letters() {
    let queue = Queue::new(fresh_db().await).with_backoff(Backoff {
        base_ms: 0,
        cap_ms: 0,
    });
    let job = queue
        .enqueue(NewJob::new("r", "k", json!({})).max_attempts(2))
        .await
        .expect("enqueue");
    let c = queue.claim("w", &q("r"), 1, 60_000).await.expect("claim");
    assert_eq!(c.len(), 1);
    assert_eq!(
        queue.fail(job.id, "w", "boom", true).await.expect("fail"),
        FailOutcome::Retrying { delay_ms: 0 }
    );
    let c = queue.claim("w", &q("r"), 1, 60_000).await.expect("claim");
    assert_eq!(c[0].attempts, 2);
    assert_eq!(
        queue.fail(job.id, "w", "boom", true).await.expect("fail"),
        FailOutcome::Dead
    );
    assert_eq!(status(&queue, job.id).await.0, "dead");
    // Operator retry from the dead-letter state.
    assert!(queue.retry_dead(job.id).await.expect("retry"));
    assert_eq!(status(&queue, job.id).await.0, "queued");
}

#[tokio::test]
async fn permanent_failure_goes_straight_to_dead_letter() {
    let queue = Queue::new(fresh_db().await);
    let job = queue
        .enqueue(NewJob::new("p", "k", json!({})))
        .await
        .expect("enqueue");
    queue.claim("w", &q("p"), 1, 60_000).await.expect("claim");
    assert_eq!(
        queue.fail(job.id, "w", "bad input", false).await.expect("fail"),
        FailOutcome::Dead
    );
}

#[tokio::test]
async fn expired_lease_is_recovered_and_old_worker_cannot_complete() {
    let queue = Queue::new(fresh_db().await);
    let job = queue
        .enqueue(NewJob::new("l", "k", json!({})))
        .await
        .expect("enqueue");
    queue.claim("crashed", &q("l"), 1, 1).await.expect("claim");
    tokio::time::sleep(Duration::from_millis(20)).await;
    assert_eq!(queue.reap_expired().await.expect("reap"), 1);
    assert_eq!(status(&queue, job.id).await.0, "queued");
    // It waits a minute: it may be what killed the worker.
    sqlx::query("UPDATE jobs SET run_at = now() WHERE id = $1")
        .bind(job.id)
        .execute(queue.db().system())
        .await
        .expect("a minute later");
    let c = queue.claim("healthy", &q("l"), 1, 60_000).await.expect("claim");
    assert_eq!(c.len(), 1);
    assert!(
        !queue.complete(job.id, "crashed").await.expect("complete"),
        "stale worker rejected"
    );
    assert!(queue.complete(job.id, "healthy").await.expect("complete"));
    assert_eq!(status(&queue, job.id).await.0, "succeeded");
}

#[tokio::test]
async fn delayed_and_prioritized_jobs() {
    let queue = Queue::new(fresh_db().await);
    let later = time::OffsetDateTime::now_utc() + time::Duration::hours(1);
    queue
        .enqueue(NewJob::new("d", "later", json!({})).run_at(later))
        .await
        .expect("enqueue");
    let low = queue
        .enqueue(NewJob::new("d", "low", json!({})))
        .await
        .expect("enqueue");
    let high = queue
        .enqueue(NewJob::new("d", "high", json!({})).priority(10))
        .await
        .expect("enqueue");
    let c = queue.claim("w", &q("d"), 10, 60_000).await.expect("claim");
    let ids: Vec<Uuid> = c.iter().map(|j| j.id).collect();
    assert_eq!(ids, vec![high.id, low.id], "priority first, future job hidden");
}

struct Counting {
    runs: Arc<AtomicUsize>,
    fail_first: bool,
}

impl Handler for Counting {
    fn kind(&self) -> &'static str {
        "count"
    }
    fn handle(&self, job: ClaimedJob, _ctx: JobContext) -> HandlerFuture {
        let runs = self.runs.clone();
        let fail_first = self.fail_first;
        Box::pin(async move {
            runs.fetch_add(1, Ordering::SeqCst);
            if fail_first && job.attempts == 1 {
                return Err(JobError::Retryable("first attempt fails".into()));
            }
            Ok(())
        })
    }
}

#[tokio::test]
async fn worker_runs_jobs_retries_and_shuts_down() {
    let queue = Queue::new(fresh_db().await).with_backoff(Backoff {
        base_ms: 0,
        cap_ms: 0,
    });
    let runs = Arc::new(AtomicUsize::new(0));
    let mut ids = Vec::new();
    for _ in 0..10 {
        ids.push(
            queue
                .enqueue(NewJob::new("w", "count", json!({})))
                .await
                .expect("enqueue")
                .id,
        );
    }
    let unknown = queue
        .enqueue(NewJob::new("w", "unknown", json!({})))
        .await
        .expect("enqueue");

    let mut cfg = WorkerConfig::new("worker-test", q("w"));
    cfg.poll_interval = Duration::from_millis(50);
    let worker = Worker::new(queue.clone(), cfg).register(Counting {
        runs: runs.clone(),
        fail_first: true,
    });
    let shutdown = CancellationToken::new();
    let handle = tokio::spawn(worker.run(shutdown.clone()));

    let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
    loop {
        let done: i64 = sqlx::query_scalar("SELECT count(*) FROM jobs WHERE status IN ('succeeded','dead')")
            .fetch_one(queue.db().system())
            .await
            .expect("count");
        if done == 11 {
            break;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "worker did not finish in time"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    shutdown.cancel();
    handle.await.expect("worker join");

    assert_eq!(
        runs.load(Ordering::SeqCst),
        20,
        "each job ran twice (first attempt failed)"
    );
    for id in ids {
        assert_eq!(status(&queue, id).await, ("succeeded".into(), 2));
    }
    assert_eq!(status(&queue, unknown.id).await.0, "dead");
}

/// A job that runs until it is told to finish.
struct Waiting {
    started: Arc<AtomicUsize>,
    finish: CancellationToken,
}

impl Handler for Waiting {
    fn kind(&self) -> &'static str {
        "wait"
    }
    fn handle(&self, _: ClaimedJob, ctx: JobContext) -> HandlerFuture {
        let (started, finish) = (self.started.clone(), self.finish.clone());
        Box::pin(async move {
            started.fetch_add(1, Ordering::SeqCst);
            tokio::select! {
                _ = finish.cancelled() => Ok(()),
                _ = ctx.cancel.cancelled() => Err(JobError::Retryable("cancelled".into())),
            }
        })
    }
}

async fn until(what: &str, done: impl AsyncFn() -> bool) {
    for _ in 0..200 {
        if done().await {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("{what} did not happen in time");
}

#[tokio::test]
async fn a_replaced_worker_finishes_its_job_while_the_next_one_takes_the_others() {
    let queue = Queue::new(fresh_db().await);
    let lanes = vec![Lane::new(q("w"), 2)];
    let shutdown = CancellationToken::new();
    let start = |finish: &CancellationToken, replaced: &CancellationToken| {
        let mut cfg = WorkerConfig::new("worker-test", q("w"));
        cfg.poll_interval = Duration::from_millis(50);
        // Being replaced never hurries a job, whatever the time allowed when the process stops.
        cfg.shutdown_grace = Duration::ZERO;
        let started = Arc::new(AtomicUsize::new(0));
        let worker = Worker::new(queue.clone(), cfg)
            .with_lanes(lanes.clone())
            .register(Waiting {
                started: started.clone(),
                finish: finish.clone(),
            });
        let run = tokio::spawn(worker.run_until_replaced(shutdown.clone(), replaced.clone()));
        (started, run)
    };
    let job = async || {
        let job = NewJob::new("w", "wait", json!({}));
        queue.enqueue(job).await.expect("enqueue").id
    };

    let (old_may_finish, replaced) = (CancellationToken::new(), CancellationToken::new());
    let (old_started, old) = start(&old_may_finish, &replaced);
    let first = job().await;
    until("the first job", async || old_started.load(Ordering::SeqCst) == 1).await;
    replaced.cancel();
    let (new_may_finish, never) = (CancellationToken::new(), CancellationToken::new());
    let (new_started, new) = start(&new_may_finish, &never);
    let second = job().await;
    let third = job().await;
    until("the second job", async || new_started.load(Ordering::SeqCst) == 1).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    // Two places for both: the third job waits for the first to end.
    assert_eq!(old_started.load(Ordering::SeqCst), 1);
    assert_eq!(new_started.load(Ordering::SeqCst), 1);
    assert_eq!(status(&queue, first).await.0, "running");
    old_may_finish.cancel();
    old.await.expect("old worker");
    assert_eq!(status(&queue, first).await, ("succeeded".into(), 1));
    until("the third job", async || new_started.load(Ordering::SeqCst) == 2).await;
    new_may_finish.cancel();
    until("the end", async || {
        status(&queue, second).await.0 == "succeeded" && status(&queue, third).await.0 == "succeeded"
    })
    .await;
    shutdown.cancel();
    new.await.expect("new worker");
}

/// Long work of one person, or of another lane, leaves the places the others need.
#[tokio::test]
async fn one_person_never_takes_every_place() {
    let queue = Queue::new(fresh_db().await);
    let finish = CancellationToken::new();
    let started = Arc::new(AtomicUsize::new(0));
    let mut cfg = WorkerConfig::new("worker-test", q("w"));
    cfg.poll_interval = Duration::from_millis(50);
    let worker = Worker::new(queue.clone(), cfg)
        .with_lanes(vec![Lane::new(q("w"), 3).per_person(2), Lane::new(q("other"), 1)])
        .register(Waiting {
            started: started.clone(),
            finish: finish.clone(),
        });
    let job = async |queue_name: &str, person: Uuid| {
        let job = NewJob::new(queue_name, "wait", json!({ "user_id": person }));
        queue.enqueue(job).await.expect("enqueue").id
    };
    let (busy, other) = (Uuid::now_v7(), Uuid::now_v7());
    let mut theirs = Vec::new();
    for _ in 0..4 {
        theirs.push(job("w", busy).await);
    }
    let shutdown = CancellationToken::new();
    let run = tokio::spawn(worker.run(shutdown.clone()));
    until("their share", async || started.load(Ordering::SeqCst) == 2).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(
        started.load(Ordering::SeqCst),
        2,
        "two places at most for one person"
    );

    let late = job("w", other).await;
    let aside = job("other", busy).await;
    until("the others", async || started.load(Ordering::SeqCst) == 4).await;
    assert_eq!(status(&queue, late).await.0, "running");
    assert_eq!(
        status(&queue, aside).await.0,
        "running",
        "another lane has its own places"
    );

    finish.cancel();
    until("the end", async || {
        let mut done = true;
        for id in &theirs {
            done &= status(&queue, *id).await.0 == "succeeded";
        }
        done
    })
    .await;
    shutdown.cancel();
    run.await.expect("worker");
}

/// Works until it is told to stop, or for good when it does not listen.
struct Slow {
    listens: bool,
    started: Arc<AtomicUsize>,
}

impl Handler for Slow {
    fn kind(&self) -> &'static str {
        if self.listens { "listens" } else { "deaf" }
    }
    fn handle(&self, _job: ClaimedJob, ctx: JobContext) -> HandlerFuture {
        let (listens, started) = (self.listens, self.started.clone());
        Box::pin(async move {
            started.fetch_add(1, Ordering::SeqCst);
            if listens {
                ctx.cancel.cancelled().await;
                return Err(JobError::Retryable("stopped".into()));
            }
            std::future::pending::<()>().await;
            Ok(())
        })
    }
}

#[tokio::test]
async fn a_worker_that_stops_gives_its_jobs_back_whole() {
    let queue = Queue::new(fresh_db().await);
    let mut jobs = Vec::new();
    for kind in ["listens", "deaf"] {
        // A single attempt: an update must not be the one it spends.
        let job = NewJob::new("slow", kind, json!({})).max_attempts(1);
        jobs.push(queue.enqueue(job).await.expect("enqueue").id);
    }
    let started = Arc::new(AtomicUsize::new(0));
    let slow = |listens| Slow {
        listens,
        started: started.clone(),
    };
    let cfg = WorkerConfig {
        shutdown_grace: Duration::from_millis(50),
        stop_grace: Duration::from_millis(200),
        ..WorkerConfig::new("w", q("slow"))
    };
    let stop = CancellationToken::new();
    let worker = Worker::new(queue.clone(), cfg)
        .register(slow(true))
        .register(slow(false));
    let running = tokio::spawn(worker.run(stop.clone()));
    until("both jobs run", async || started.load(Ordering::SeqCst) == 2).await;
    stop.cancel();
    tokio::time::timeout(Duration::from_secs(5), running)
        .await
        .expect("the worker stops even when a job does not listen")
        .expect("worker");
    for id in jobs {
        assert_eq!(status(&queue, id).await, ("queued".into(), 0));
    }
}

#[tokio::test]
async fn nothing_starts_while_the_server_is_about_to_stop() {
    let queue = Queue::new(fresh_db().await);
    queue
        .enqueue(NewJob::new("m", "k", json!({})))
        .await
        .expect("enqueue");
    let say = async |until: &str| {
        let sql = format!(
            "INSERT INTO maintenance (kind, until) VALUES ('update', now() + interval '{until}')
             ON CONFLICT (singleton) DO UPDATE SET until = EXCLUDED.until"
        );
        sqlx::query(sqlx::AssertSqlSafe(sql))
            .execute(queue.db().system())
            .await
            .expect("maintenance");
    };
    say("10 minutes").await;
    assert!(
        queue
            .claim("w", &q("m"), 1, 1000)
            .await
            .expect("claim")
            .is_empty()
    );
    // It never came back to say that it was over: work starts again by itself.
    say("-1 second").await;
    assert_eq!(queue.claim("w", &q("m"), 1, 1000).await.expect("claim").len(), 1);
}

/// A handler that never listens to its context.
struct Deaf(Arc<AtomicUsize>);

impl Handler for Deaf {
    fn kind(&self) -> &'static str {
        "deaf"
    }
    fn handle(&self, _: ClaimedJob, _: JobContext) -> HandlerFuture {
        let started = self.0.clone();
        Box::pin(async move {
            started.fetch_add(1, Ordering::SeqCst);
            tokio::time::sleep(Duration::from_secs(3600)).await;
            Ok(())
        })
    }
}

#[tokio::test]
async fn a_job_stopped_by_hand_ends_at_once_even_when_it_does_not_listen() {
    let queue = Queue::new(fresh_db().await);
    let started = Arc::new(AtomicUsize::new(0));
    let mut cfg = WorkerConfig::new("w", q("default"));
    cfg.concurrency = 1;
    cfg.poll_interval = Duration::from_millis(50);
    cfg.stop_grace = Duration::from_millis(100);
    // Far longer than the test: only being told can end it in time.
    cfg.heartbeat = Duration::from_secs(600);
    let shutdown = CancellationToken::new();
    let worker = tokio::spawn(
        Worker::new(queue.clone(), cfg)
            .register(Deaf(started.clone()))
            .run(shutdown.clone()),
    );
    let first = queue
        .enqueue(NewJob::new("default", "deaf", json!({})))
        .await
        .expect("enqueue");
    let later = queue
        .enqueue(NewJob::new("default", "deaf", json!({})))
        .await
        .expect("enqueue");
    let reaches = async |n: usize| {
        tokio::time::timeout(Duration::from_secs(10), async {
            while started.load(Ordering::SeqCst) < n {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .expect("started in time");
    };
    reaches(1).await;
    let since: Option<time::OffsetDateTime> =
        sqlx::query_scalar("SELECT max(started_at) FROM jobs WHERE status = 'running'")
            .fetch_one(queue.db().system())
            .await
            .expect("started_at");
    assert!(since.is_some());

    assert!(queue.stop(first.id).await.expect("stop"));
    assert_eq!(status(&queue, first.id).await.0, "cancelled");
    // The only place is free again: the next one starts, and the stopped one never comes back.
    tokio::time::timeout(Duration::from_secs(10), reaches(2))
        .await
        .expect("the place was freed");
    assert_eq!(status(&queue, first.id).await, ("cancelled".into(), 1));

    // One that waits never starts; one that ended cannot be stopped.
    let waiting = queue
        .enqueue(NewJob::new("default", "deaf", json!({})))
        .await
        .expect("enqueue");
    assert!(queue.stop(waiting.id).await.expect("stop"));
    assert!(!queue.stop(waiting.id).await.expect("stop"));
    assert!(queue.stop(later.id).await.expect("stop"));
    shutdown.cancel();
    worker.await.expect("worker");
    assert_eq!(started.load(Ordering::SeqCst), 2);
}

/// The worker that holds the job dies: its lease ends.
async fn worker_dies(queue: &Queue, id: Uuid) {
    sqlx::query("UPDATE jobs SET lease_expires_at = now() - interval '1 second' WHERE id = $1")
        .bind(id)
        .execute(queue.db().system())
        .await
        .expect("expire");
    assert_eq!(queue.reap_expired().await.expect("reap"), 1);
}

#[tokio::test]
async fn a_job_that_kills_its_worker_is_given_up_after_the_third() {
    let queue = Queue::new(fresh_db().await);
    // However many attempts it has.
    let mut job = NewJob::new("q", "heavy", json!({}));
    job.max_attempts = 50;
    let id = queue.enqueue(job).await.expect("enqueue").id;
    let mut waits = Vec::new();
    for n in 1..=3 {
        let claimed = queue.claim("w", &q("q"), 1, 60_000).await.expect("claim");
        assert_eq!(claimed.len(), 1, "{n}");
        worker_dies(&queue, id).await;
        let wait: f64 =
            sqlx::query_scalar("SELECT extract(epoch FROM run_at - now())::float8 FROM jobs WHERE id = $1")
                .bind(id)
                .fetch_one(queue.db().system())
                .await
                .expect("wait");
        waits.push(wait.round());
        // The next worker does not get it at once: it would die at once.
        assert!(
            queue
                .claim("w", &q("q"), 1, 60_000)
                .await
                .expect("claim")
                .is_empty()
        );
        sqlx::query("UPDATE jobs SET run_at = now() WHERE id = $1")
            .bind(id)
            .execute(queue.db().system())
            .await
            .expect("later");
    }
    assert!(waits[0] >= 55.0 && waits[1] >= 235.0, "{waits:?}");
    assert_eq!(status(&queue, id).await.0, "dead");
    // Somebody who asks for it again gives it a new chance.
    assert!(queue.retry_dead(id).await.expect("retry"));
    assert_eq!(
        queue.claim("w", &q("q"), 1, 60_000).await.expect("claim").len(),
        1
    );
}

#[tokio::test]
async fn optional_work_waits_while_the_server_suffers() {
    let queue = Queue::new(fresh_db().await);
    let optional = bragnan_queue::OPTIONAL_KINDS[0];
    for kind in [optional, "agent.run"] {
        queue
            .enqueue(NewJob::new("q", kind, json!({})))
            .await
            .expect("enqueue");
    }
    let strain = "INSERT INTO host_strain (cause, load, cores, memory_free) VALUES ('load', 320, 4, 40)";
    sqlx::query(strain)
        .execute(queue.db().system())
        .await
        .expect("strain");
    let claimed = queue.claim("w", &q("q"), 10, 60_000).await.expect("claim");
    assert_eq!(
        claimed.iter().map(|j| j.kind.as_str()).collect::<Vec<_>>(),
        ["agent.run"]
    );
    // A worker that no longer says anything holds nothing back.
    sqlx::query("UPDATE host_strain SET seen_at = now() - interval '4 minutes'")
        .execute(queue.db().system())
        .await
        .expect("old");
    let claimed = queue.claim("w", &q("q"), 10, 60_000).await.expect("claim");
    assert_eq!(
        claimed.iter().map(|j| j.kind.as_str()).collect::<Vec<_>>(),
        [optional]
    );
}
