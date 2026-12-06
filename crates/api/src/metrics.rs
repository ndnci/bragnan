//! Prometheus metrics (H-002), opt-in with `BRAGNAN_METRICS_ENABLED`.
//!
//! They are served on their own listener (`BRAGNAN_METRICS_ADDR`, loopback by default), never on
//! the public one. Labels have a fixed, small set of values: no paths, users, tenants or
//! addresses, so nothing personal leaves through them.

use std::fmt::Write as _;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::Instant;

use axum::{
    Router,
    extract::{Request, State},
    http::{Method, header},
    middleware::Next,
    response::{IntoResponse, Response},
    routing::get,
};
use bragnan_db::sqlx;

use crate::state::AppState;

const METHODS: [&str; 6] = ["GET", "POST", "PUT", "PATCH", "DELETE", "OTHER"];
const CLASSES: [&str; 5] = ["1xx", "2xx", "3xx", "4xx", "5xx"];
/// Upper bounds of the request duration buckets, in seconds.
const BUCKETS: [f64; 12] = [
    0.005, 0.01, 0.025, 0.05, 0.1, 0.25, 0.5, 1.0, 2.5, 5.0, 10.0, 30.0,
];

/// HTTP counters, shared by every request of the process.
pub struct HttpMetrics {
    started: Instant,
    requests: [[AtomicU64; 5]; 6],
    /// Cumulative counts per bucket, plus one for `+Inf`.
    buckets: [AtomicU64; 13],
    /// Sum of durations, in microseconds.
    sum_micros: AtomicU64,
}

impl Default for HttpMetrics {
    fn default() -> Self {
        Self {
            started: Instant::now(),
            requests: Default::default(),
            buckets: Default::default(),
            sum_micros: AtomicU64::new(0),
        }
    }
}

impl HttpMetrics {
    pub fn observe(&self, method: &Method, status: u16, seconds: f64) {
        let m = METHODS
            .iter()
            .position(|m| *m == method.as_str())
            .unwrap_or(METHODS.len() - 1);
        let c = usize::from(status / 100).clamp(1, 5) - 1;
        self.requests[m][c].fetch_add(1, Relaxed);
        for (i, upper) in BUCKETS.iter().enumerate() {
            if seconds <= *upper {
                self.buckets[i].fetch_add(1, Relaxed);
            }
        }
        self.buckets[BUCKETS.len()].fetch_add(1, Relaxed);
        self.sum_micros.fetch_add((seconds * 1e6) as u64, Relaxed);
    }

    fn render(&self, out: &mut String) {
        out.push_str(
            "# HELP bragnan_http_requests_total HTTP requests answered, by method and status class.\n",
        );
        out.push_str("# TYPE bragnan_http_requests_total counter\n");
        for (m, method) in METHODS.iter().enumerate() {
            for (c, class) in CLASSES.iter().enumerate() {
                let n = self.requests[m][c].load(Relaxed);
                if n > 0 {
                    let _ = writeln!(
                        out,
                        "bragnan_http_requests_total{{method=\"{method}\",status=\"{class}\"}} {n}"
                    );
                }
            }
        }
        out.push_str("# HELP bragnan_http_request_duration_seconds Time to answer HTTP requests.\n");
        out.push_str("# TYPE bragnan_http_request_duration_seconds histogram\n");
        for (i, upper) in BUCKETS.iter().enumerate() {
            let _ = writeln!(
                out,
                "bragnan_http_request_duration_seconds_bucket{{le=\"{upper}\"}} {}",
                self.buckets[i].load(Relaxed)
            );
        }
        let count = self.buckets[BUCKETS.len()].load(Relaxed);
        let _ = writeln!(
            out,
            "bragnan_http_request_duration_seconds_bucket{{le=\"+Inf\"}} {count}"
        );
        let _ = writeln!(
            out,
            "bragnan_http_request_duration_seconds_sum {}",
            self.sum_micros.load(Relaxed) as f64 / 1e6
        );
        let _ = writeln!(out, "bragnan_http_request_duration_seconds_count {count}");
        gauge(
            out,
            "bragnan_process_uptime_seconds",
            "Seconds since this API process started.",
            self.started.elapsed().as_secs_f64(),
        );
    }
}

fn gauge(out: &mut String, name: &str, help: &str, value: f64) {
    let _ = writeln!(out, "# HELP {name} {help}\n# TYPE {name} gauge\n{name} {value}");
}

/// Counts every request (installed only when metrics are on).
pub async fn track(State(state): State<AppState>, req: Request, next: Next) -> Response {
    let method = req.method().clone();
    let start = Instant::now();
    let res = next.run(req).await;
    state
        .metrics
        .observe(&method, res.status().as_u16(), start.elapsed().as_secs_f64());
    res
}

/// The metrics listener's router: `GET /metrics` only.
pub fn router(state: AppState) -> Router {
    Router::new().route("/metrics", get(serve)).with_state(state)
}

async fn serve(State(state): State<AppState>) -> impl IntoResponse {
    (
        [(header::CONTENT_TYPE, "text/plain; version=0.0.4; charset=utf-8")],
        render(&state).await,
    )
}

pub async fn render(state: &AppState) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "# HELP bragnan_build_info Version of this process.\n# TYPE bragnan_build_info gauge\nbragnan_build_info{{version=\"{}\"}} 1",
        env!("CARGO_PKG_VERSION")
    );
    state.metrics.render(&mut out);

    let pool = state.db.system();
    gauge(
        &mut out,
        "bragnan_db_pool_connections",
        "Open database connections of this process.",
        f64::from(pool.size()),
    );
    gauge(
        &mut out,
        "bragnan_db_pool_idle_connections",
        "Idle database connections of this process.",
        pool.num_idle() as f64,
    );

    // Instance-wide figures from the database; left out when it does not answer.
    if let Ok(rows) = sqlx::query_as::<_, (String, i64)>(
        "SELECT status::text, count(*) FROM jobs GROUP BY status ORDER BY status",
    )
    .fetch_all(pool)
    .await
    {
        out.push_str("# HELP bragnan_jobs Background jobs, by status.\n# TYPE bragnan_jobs gauge\n");
        for (status, n) in rows {
            let _ = writeln!(out, "bragnan_jobs{{status=\"{status}\"}} {n}");
        }
    }
    if let Ok(n) = sqlx::query_scalar::<_, i64>(
        "SELECT count(*) FROM worker_heartbeats WHERE last_seen_at > now() - interval '2 minutes'",
    )
    .fetch_one(pool)
    .await
    {
        gauge(
            &mut out,
            "bragnan_workers_alive",
            "Workers that reported in the last two minutes.",
            n as f64,
        );
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_by_method_and_status_class_and_fills_buckets() {
        let m = HttpMetrics::default();
        m.observe(&Method::GET, 200, 0.004);
        m.observe(&Method::GET, 404, 0.2);
        m.observe(&Method::from_bytes(b"PROPFIND").unwrap_or(Method::GET), 503, 40.0);
        let mut out = String::new();
        m.render(&mut out);
        assert!(out.contains("bragnan_http_requests_total{method=\"GET\",status=\"2xx\"} 1"));
        assert!(out.contains("bragnan_http_requests_total{method=\"GET\",status=\"4xx\"} 1"));
        assert!(out.contains("bragnan_http_requests_total{method=\"OTHER\",status=\"5xx\"} 1"));
        assert!(out.contains("bragnan_http_request_duration_seconds_bucket{le=\"0.005\"} 1"));
        assert!(out.contains("bragnan_http_request_duration_seconds_bucket{le=\"0.25\"} 2"));
        assert!(out.contains("bragnan_http_request_duration_seconds_bucket{le=\"30\"} 2"));
        assert!(out.contains("bragnan_http_request_duration_seconds_bucket{le=\"+Inf\"} 3"));
        assert!(out.contains("bragnan_http_request_duration_seconds_count 3"));
    }
}
