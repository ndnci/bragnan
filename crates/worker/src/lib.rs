//! Worker library: job handlers and the periodic maintenance scheduler.

pub mod maintenance;

use std::time::Duration;

use bragnan_queue::{NewJob, Queue};
use time::OffsetDateTime;
use tokio_util::sync::CancellationToken;

pub const MAINTENANCE_QUEUE: &str = "maintenance";
pub const DEFAULT_QUEUE: &str = "default";

/// Enqueues periodic maintenance jobs. Idempotency keys (one per period) make this safe with
/// several worker replicas and across restarts: each period runs exactly one job.
pub async fn run_maintenance_schedule(queue: Queue, shutdown: CancellationToken) {
    let mut tick = tokio::time::interval(Duration::from_secs(60));
    loop {
        tokio::select! {
            _ = shutdown.cancelled() => return,
            _ = tick.tick() => {}
        }
        let now = OffsetDateTime::now_utc();
        let hour_key = format!(
            "{}-{:02}-{:02}T{:02}",
            now.year(),
            u8::from(now.month()),
            now.day(),
            now.hour()
        );
        let job = NewJob::new(MAINTENANCE_QUEUE, maintenance::PURGE_KIND, serde_json::json!({}))
            .idempotency_key(format!("purge:{hour_key}"))
            .max_attempts(3);
        if let Err(e) = queue.enqueue(job).await {
            tracing::warn!(error = %e, "could not schedule maintenance");
        }
    }
}
