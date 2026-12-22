//! Worker runtime: claims jobs, runs handlers with bounded concurrency, renews leases, reaps
//! expired leases and shuts down gracefully.

use std::{
    collections::HashMap,
    future::Future,
    pin::Pin,
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};

use bragnan_db::{Db, sqlx::postgres::PgListener};
use tokio::{sync::Semaphore, task::JoinSet, time::Instant};
use tokio_util::sync::CancellationToken;
use tracing::{Instrument, debug, error, info, info_span, warn};
use uuid::Uuid;

use crate::{ClaimedJob, FailOutcome, Queue};

#[derive(Debug, thiserror::Error)]
pub enum JobError {
    /// Transient failure: the job is retried with backoff until `max_attempts`.
    #[error("retryable: {0}")]
    Retryable(String),
    /// Definitive failure: the job goes straight to the dead-letter state.
    #[error("permanent: {0}")]
    Permanent(String),
}

pub type HandlerFuture = Pin<Box<dyn Future<Output = Result<(), JobError>> + Send>>;

/// A job handler. Handlers must be idempotent (at-least-once delivery).
pub trait Handler: Send + Sync + 'static {
    fn kind(&self) -> &'static str;
    fn handle(&self, job: ClaimedJob, ctx: JobContext) -> HandlerFuture;
}

/// Context passed to handlers. `cancel` fires on shutdown or when the lease is lost.
#[derive(Clone)]
pub struct JobContext {
    pub cancel: CancellationToken,
    pub queue: Queue,
}

impl JobContext {
    pub fn db(&self) -> &Db {
        self.queue.db()
    }
}

#[derive(Debug, Clone)]
pub struct WorkerConfig {
    pub worker_id: String,
    pub queues: Vec<String>,
    pub concurrency: usize,
    pub lease_ms: i64,
    pub heartbeat: Duration,
    pub poll_interval: Duration,
    pub reap_interval: Duration,
    pub shutdown_grace: Duration,
    /// How long jobs told to stop have to put away what they were doing.
    pub stop_grace: Duration,
    /// What this worker can do and runs on, sent with every sign of life.
    pub machine: serde_json::Value,
}

impl WorkerConfig {
    pub fn new(worker_id: impl Into<String>, queues: Vec<String>) -> Self {
        Self {
            worker_id: worker_id.into(),
            queues,
            concurrency: 4,
            lease_ms: 60_000,
            heartbeat: Duration::from_secs(20),
            poll_interval: Duration::from_secs(5),
            reap_interval: Duration::from_secs(15),
            shutdown_grace: Duration::from_secs(30),
            stop_grace: Duration::from_secs(5),
            machine: serde_json::json!({}),
        }
    }
}

/// Places for running jobs, kept for some queues: long work in one lane never holds up another.
#[derive(Debug, Clone)]
pub struct Lane {
    pub queues: Vec<String>,
    pub slots: Arc<Semaphore>,
    /// How many of them one person's jobs may take at once (`None`: all of them).
    pub per_person: Option<i64>,
}

impl Lane {
    pub fn new(queues: Vec<String>, places: usize) -> Self {
        Self {
            queues,
            slots: Arc::new(Semaphore::new(places)),
            per_person: None,
        }
    }

    pub fn per_person(mut self, places: i64) -> Self {
        self.per_person = Some(places);
        self
    }
}

pub struct Worker {
    queue: Queue,
    cfg: WorkerConfig,
    lanes: Vec<Lane>,
    handlers: HashMap<&'static str, Arc<dyn Handler>>,
}

impl Worker {
    pub fn new(queue: Queue, cfg: WorkerConfig) -> Self {
        Self {
            queue,
            lanes: vec![Lane::new(cfg.queues.clone(), cfg.concurrency)],
            cfg,
            handlers: HashMap::new(),
        }
    }

    /// The places for running jobs, instead of one lane for every queue. They are shared with the
    /// other workers of this process given the same ones: the one it replaces may still be
    /// finishing its own jobs.
    pub fn with_lanes(mut self, lanes: Vec<Lane>) -> Self {
        self.cfg.queues = lanes.iter().flat_map(|l| l.queues.clone()).collect();
        self.cfg.concurrency = lanes.iter().map(|l| l.slots.available_permits()).sum();
        self.lanes = lanes;
        self
    }

    pub fn register(mut self, handler: impl Handler) -> Self {
        self.handlers.insert(handler.kind(), Arc::new(handler));
        self
    }

    /// Runs until `shutdown` is cancelled, then waits up to `shutdown_grace` for in-flight jobs.
    pub async fn run(self, shutdown: CancellationToken) {
        self.run_until_replaced(shutdown, CancellationToken::new()).await;
    }

    /// Like [`Worker::run`], and also stops taking jobs once `replaced` is cancelled: another worker
    /// takes the next ones. Jobs already running then have all the time they need.
    pub async fn run_until_replaced(self, shutdown: CancellationToken, replaced: CancellationToken) {
        let cfg = self.cfg.clone();
        let handlers = Arc::new(self.handlers);
        let queue = self.queue;
        let lanes = self.lanes;
        let jobs_cancel = CancellationToken::new();
        let held = Held::default();
        let mut tasks = JoinSet::new();

        let mut listener = match PgListener::connect_with(queue.db().system()).await {
            Ok(mut l) => match l.listen("bragnan_jobs").await {
                Ok(()) => Some(l),
                Err(e) => {
                    warn!(error = %e, "LISTEN failed; falling back to polling");
                    None
                }
            },
            Err(e) => {
                warn!(error = %e, "listener connection failed; falling back to polling");
                None
            }
        };

        let hearing = tokio::spawn(hear_stops(queue.db().clone(), held.clone()));
        let _hearing = AbortOnDrop(hearing);

        info!(worker = %cfg.worker_id, queues = ?cfg.queues, concurrency = cfg.concurrency, "worker started");
        let mut last_reap = Instant::now() - cfg.reap_interval;

        loop {
            if shutdown.is_cancelled() || replaced.is_cancelled() {
                break;
            }
            while tasks.try_join_next().is_some() {}

            if last_reap.elapsed() >= cfg.reap_interval {
                if let Err(e) = queue
                    .worker_alive(&cfg.worker_id, &cfg.queues, &cfg.machine)
                    .await
                {
                    warn!(error = %e, "heartbeat failed");
                }
                match queue.reap_expired().await {
                    Ok(0) => {}
                    Ok(n) => warn!(recovered = n, "re-queued jobs with expired leases"),
                    Err(e) => error!(error = %e, "lease reaper failed"),
                }
                last_reap = Instant::now();
            }

            let mut saturated = false;
            for lane in &lanes {
                loop {
                    let available = lane.slots.available_permits();
                    if available == 0 {
                        break;
                    }
                    // One at a time when a person's share counts: each claim sees the one before.
                    let wanted = if lane.per_person.is_some() { 1 } else { available };
                    let jobs = match queue
                        .claim_shared(
                            &cfg.worker_id,
                            &lane.queues,
                            wanted as i64,
                            cfg.lease_ms,
                            lane.per_person,
                        )
                        .await
                    {
                        Ok(jobs) => jobs,
                        Err(e) => {
                            error!(error = %e, "claim failed");
                            break;
                        }
                    };
                    let claimed = jobs.len();
                    for job in jobs {
                        let Ok(permit) = lane.slots.clone().acquire_owned().await else {
                            break;
                        };
                        let queue = queue.clone();
                        let handlers = handlers.clone();
                        let cfg = cfg.clone();
                        let (stopping, held) = (jobs_cancel.clone(), held.clone());
                        // For this job alone when it is stopped or its lease is lost, for all of them
                        // when the worker stops.
                        let cancel = stopping.child_token();
                        held.add(job.id, cancel.clone());
                        let span = info_span!("job", id = %job.id, kind = %job.kind, attempt = job.attempts);
                        tasks.spawn(
                            async move {
                                let id = job.id;
                                run_one(queue, handlers, cfg, job, stopping, cancel).await;
                                held.remove(id);
                                drop(permit);
                            }
                            .instrument(span),
                        );
                    }
                    if claimed < wanted {
                        break;
                    }
                    if claimed == available {
                        saturated = true;
                        break;
                    }
                }
            }

            // Every place of a lane was just taken: there may be more work, so look again as soon as
            // one frees up.
            if saturated {
                tokio::select! {
                    _ = shutdown.cancelled() => break,
                    _ = replaced.cancelled() => break,
                    _ = tasks.join_next(), if !tasks.is_empty() => {}
                    // A place may also be freed by the worker this one replaced.
                    _ = tokio::time::sleep(cfg.poll_interval) => {}
                }
                continue;
            }

            tokio::select! {
                _ = shutdown.cancelled() => break,
                _ = replaced.cancelled() => break,
                _ = tokio::time::sleep(cfg.poll_interval) => {}
                // The next job of someone who had their share running may start.
                _ = tasks.join_next(), if !tasks.is_empty() => {}
                n = async {
                    match listener.as_mut() {
                        Some(l) => l.recv().await.map(|_| ()),
                        None => std::future::pending().await,
                    }
                } => {
                    if let Err(e) = n {
                        debug!(error = %e, "listener error; polling continues");
                    }
                }
            }
        }

        info!(
            in_flight = tasks.len(),
            "worker stopping; waiting for in-flight jobs"
        );
        // Replaced: nothing hurries, until the process itself stops.
        while !shutdown.is_cancelled() {
            tokio::select! {
                _ = shutdown.cancelled() => {}
                finished = tasks.join_next() => {
                    if finished.is_none() {
                        info!("worker replaced");
                        return;
                    }
                }
            }
        }
        let graceful = tokio::time::timeout(cfg.shutdown_grace, async {
            while tasks.join_next().await.is_some() {}
        })
        .await;
        if graceful.is_err() {
            warn!("grace period elapsed; stopping the remaining jobs, which go back to the queue");
            jobs_cancel.cancel();
            let _ = tokio::time::timeout(cfg.stop_grace, async {
                while tasks.join_next().await.is_some() {}
            })
            .await;
            // Those that did not hear it end with this process.
            for id in held.all() {
                put_back(&queue, id, &cfg.worker_id).await;
            }
        }
        info!("worker stopped");
    }
}

/// The jobs a worker has in hand, and what stops each.
#[derive(Clone, Default)]
struct Held(Arc<Mutex<HashMap<Uuid, CancellationToken>>>);

impl Held {
    fn add(&self, id: Uuid, cancel: CancellationToken) {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(id, cancel);
    }
    fn stop(&self, id: Uuid) {
        if let Some(cancel) = self.0.lock().unwrap_or_else(PoisonError::into_inner).get(&id) {
            info!(job = %id, "stopped from the server's activity");
            cancel.cancel();
        }
    }
    fn remove(&self, id: Uuid) {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).remove(&id);
    }
    fn all(&self) -> Vec<Uuid> {
        let held = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        held.keys().copied().collect()
    }
}

struct AbortOnDrop(tokio::task::JoinHandle<()>);

impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// Stops the jobs somebody stops ([`Queue::stop`]) without waiting for their next heartbeat, which
/// finds out too when this connection is down.
async fn hear_stops(db: Db, held: Held) {
    loop {
        if let Ok(mut listener) = PgListener::connect_with(db.system()).await
            && listener.listen("bragnan_jobs_stopped").await.is_ok()
        {
            while let Ok(n) = listener.recv().await {
                if let Ok(id) = n.payload().parse() {
                    held.stop(id);
                }
            }
        }
        tokio::time::sleep(Duration::from_secs(10)).await;
    }
}

/// A job cut short because its worker stops is nobody's failure: another worker takes it at once.
async fn put_back(queue: &Queue, id: Uuid, worker_id: &str) {
    match queue.release(id, worker_id).await {
        Ok(true) => info!(job = %id, "back in the queue: the worker stops"),
        Ok(false) => {}
        Err(e) => error!(job = %id, error = %e, "could not put a job back in the queue"),
    }
}

async fn run_one(
    queue: Queue,
    handlers: Arc<HashMap<&'static str, Arc<dyn Handler>>>,
    cfg: WorkerConfig,
    job: ClaimedJob,
    stopping: CancellationToken,
    cancel: CancellationToken,
) {
    let id = job.id;
    let Some(handler) = handlers.get(job.kind.as_str()).cloned() else {
        let _ = queue
            .fail(
                id,
                &cfg.worker_id,
                &format!("no handler registered for kind '{}'", job.kind),
                false,
            )
            .await;
        error!("no handler for job kind");
        return;
    };

    // Lease renewal; losing the lease cancels the handler so two workers never act concurrently.
    let hb_cancel = CancellationToken::new();
    let hb = {
        let queue = queue.clone();
        let worker_id = cfg.worker_id.clone();
        let hb_cancel = hb_cancel.clone();
        let job_cancel = cancel.clone();
        let every = cfg.heartbeat;
        let lease = cfg.lease_ms;
        tokio::spawn(async move {
            loop {
                tokio::select! {
                    _ = hb_cancel.cancelled() => return,
                    _ = tokio::time::sleep(every) => {}
                }
                match queue.heartbeat(id, &worker_id, lease).await {
                    Ok(true) => {}
                    Ok(false) => {
                        warn!(job = %id, "lease lost; cancelling handler");
                        job_cancel.cancel();
                        return;
                    }
                    Err(e) => warn!(job = %id, error = %e, "heartbeat failed"),
                }
            }
        })
    };

    let ctx = JobContext {
        cancel: cancel.clone(),
        queue: queue.clone(),
    };
    // Run the handler in its own task so a panic is contained and reported as a failure.
    let mut handling = tokio::spawn(handler.handle(job, ctx));
    let outcome = tokio::select! {
        o = &mut handling => o,
        // Told to stop, it puts away what it was doing; one that does not listen is cut. When the whole
        // worker stops, its own grace period counts.
        _ = async {
            cancel.cancelled().await;
            tokio::time::sleep(cfg.stop_grace).await;
        }, if !stopping.is_cancelled() => {
            if stopping.is_cancelled() {
                handling.await
            } else {
                warn!(job = %id, "the job did not stop by itself; cut");
                handling.abort();
                handling.await
            }
        }
    };
    hb_cancel.cancel();
    let _ = hb.await;

    let result = match outcome {
        Ok(r) => r,
        Err(join_err) => Err(JobError::Retryable(format!("handler panicked: {join_err}"))),
    };
    match result {
        Ok(()) => match queue.complete(id, &cfg.worker_id).await {
            Ok(true) => debug!("job succeeded"),
            Ok(false) => warn!("job finished but lease was lost; result not recorded"),
            Err(e) => error!(error = %e, "failed to record completion"),
        },
        Err(_) if stopping.is_cancelled() => put_back(&queue, id, &cfg.worker_id).await,
        Err(e) => {
            let (msg, retryable) = match &e {
                JobError::Retryable(m) => (m.as_str(), true),
                JobError::Permanent(m) => (m.as_str(), false),
            };
            match queue.fail(id, &cfg.worker_id, msg, retryable).await {
                Ok(FailOutcome::Retrying { delay_ms }) => {
                    warn!(delay_ms, error = msg, "job failed; retrying")
                }
                Ok(FailOutcome::Dead) => error!(error = msg, "job dead-lettered"),
                Ok(FailOutcome::LeaseLost) => warn!("job failed after lease loss"),
                Err(err) => error!(error = %err, "failed to record failure"),
            }
        }
    }
}
