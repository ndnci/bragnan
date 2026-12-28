//! What fills the disk and where it is going (ADR-0150): what the worker read last, one reading a day
//! over a month, and when the disk would be full if it went on like that.

use axum::{Json, extract::State};
use bragnan_db::{db_err, sqlx};
use bragnan_queue::NewJob;
use serde::Serialize;
use time::{Date, OffsetDateTime};
use utoipa::ToSchema;

use crate::{
    auth::Authed,
    error::{ApiResult, Problem},
    state::AppState,
};

/// The worker's job that reads it (`bragnan_worker::disk_jobs`).
const JOB: &str = "server.disk";
/// Where it waits its turn (`bragnan_worker::MAINTENANCE_QUEUE`).
const QUEUE: &str = "maintenance";
const DAYS: i32 = 30;
/// Fewer days say nothing of where it is going.
const ENOUGH: usize = 7;
/// Further away, it is not worth a worry.
const FAR: f64 = 365.0;

#[derive(Debug, Serialize, ToSchema)]
#[schema(as = ServerDiskPart)]
pub struct Part {
    /// `files`, `trash`, `database`, `backups`, `models`, `images`, and `rest`: all that is of no kind.
    pub kind: String,
    pub bytes: i64,
}

#[derive(Debug, Serialize, ToSchema)]
#[schema(as = ServerDiskDay)]
pub struct Day {
    #[schema(value_type = String, format = Date)]
    #[serde(serialize_with = "as_date")]
    pub day: Date,
    pub used_bytes: i64,
    pub total_bytes: i64,
}

#[derive(Debug, Serialize, ToSchema)]
#[schema(as = ServerDisk)]
pub struct Disk {
    /// When it was last read; absent before the first time.
    #[serde(with = "time::serde::rfc3339::option")]
    pub read_at: Option<OffsetDateTime>,
    /// What takes room, the largest first and the rest last.
    pub parts: Vec<Part>,
    /// The last thirty days, the oldest first; a day nobody read is absent.
    pub days: Vec<Day>,
    /// In how many days it is full, going on like this; absent when it does not fill, or not within a year.
    pub full_in_days: Option<i32>,
    /// It is being read now.
    pub reading: bool,
}

/// `YYYY-MM-DD`: by itself, a `Date` is written as its year and the number of the day in it.
fn as_date<S: serde::Serializer>(day: &Date, to: S) -> Result<S::Ok, S::Error> {
    to.collect_str(day)
}

type Row = (
    Date,
    OffsetDateTime,
    i64,
    i64,
    sqlx::types::Json<serde_json::Map<String, serde_json::Value>>,
);

#[utoipa::path(get, operation_id = "getServerDisk", path = "/api/v1/admin/server/disk", tag = "health",
    responses((status = 200, body = Disk), (status = 403, body = Problem)))]
pub async fn get_disk(State(state): State<AppState>, _: Authed) -> ApiResult<Json<Disk>> {
    Ok(Json(load(&state).await?))
}

/// Reads it again now; the answer says that it is being read.
#[utoipa::path(post, operation_id = "readServerDisk", path = "/api/v1/admin/server/disk", tag = "health",
    responses((status = 200, body = Disk), (status = 403, body = Problem)))]
pub async fn read_disk(State(state): State<AppState>, _: Authed) -> ApiResult<Json<Disk>> {
    // One a minute, however often the button is pressed.
    let minute = OffsetDateTime::now_utc().unix_timestamp() / 60;
    let job = NewJob::new(QUEUE, JOB, serde_json::json!({}))
        .idempotency_key(format!("server.disk:asked:{minute}"))
        .priority(5)
        .max_attempts(1);
    state.queue.enqueue(job).await?;
    Ok(Json(load(&state).await?))
}

async fn load(state: &AppState) -> Result<Disk, bragnan_core::Error> {
    let pool = state.db.system();
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT day, read_at, used_bytes, total_bytes, parts FROM server_disk_readings
          WHERE day > current_date - $1 ORDER BY day",
    )
    .bind(DAYS)
    .fetch_all(pool)
    .await
    .map_err(db_err)?;
    let reading: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM jobs WHERE kind = $1 AND status IN ('queued', 'running'))",
    )
    .bind(JOB)
    .fetch_one(pool)
    .await
    .map_err(db_err)?;
    let parts = rows
        .last()
        .map(|(_, _, used, _, sqlx::types::Json(known))| parts(*used, known))
        .unwrap_or_default();
    let days: Vec<Day> = rows
        .iter()
        .map(|(day, _, used, total, _)| Day {
            day: *day,
            used_bytes: *used,
            total_bytes: *total,
        })
        .collect();
    Ok(Disk {
        read_at: rows.last().map(|r| r.1),
        parts,
        full_in_days: full_in(&days),
        days,
        reading,
    })
}

fn parts(used: i64, known: &serde_json::Map<String, serde_json::Value>) -> Vec<Part> {
    let mut parts: Vec<Part> = known
        .iter()
        .filter_map(|(kind, bytes)| {
            Some(Part {
                kind: kind.clone(),
                bytes: bytes.as_i64().filter(|b| *b > 0)?,
            })
        })
        .collect();
    parts.sort_by_key(|p| -p.bytes);
    let rest = used - parts.iter().map(|p| p.bytes).sum::<i64>();
    if rest > 0 {
        parts.push(Part {
            kind: "rest".into(),
            bytes: rest,
        });
    }
    parts
}

/// Where the line through the readings meets the size of the disk.
fn full_in(days: &[Day]) -> Option<i32> {
    let (first, last) = (days.first()?, days.last()?);
    if days.len() < ENOUGH {
        return None;
    }
    let points: Vec<(f64, f64)> = days
        .iter()
        .map(|d| ((d.day - first.day).whole_days() as f64, d.used_bytes as f64))
        .collect();
    let n = points.len() as f64;
    let (mx, my) = (
        points.iter().map(|p| p.0).sum::<f64>() / n,
        points.iter().map(|p| p.1).sum::<f64>() / n,
    );
    let spread: f64 = points.iter().map(|p| (p.0 - mx).powi(2)).sum();
    let slope = points.iter().map(|p| (p.0 - mx) * (p.1 - my)).sum::<f64>() / spread;
    let left = (last.total_bytes - last.used_bytes) as f64 / slope;
    (slope > 0.0 && left <= FAR).then_some(left as i32)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    fn days(used: &[i64]) -> Vec<Day> {
        let first = Date::from_ordinal_date(2026, 1).unwrap();
        used.iter()
            .enumerate()
            .map(|(i, used)| Day {
                day: first + time::Duration::days(i as i64),
                used_bytes: *used,
                total_bytes: 100,
            })
            .collect()
    }

    #[test]
    fn full_is_said_only_when_the_readings_say_it() {
        assert_eq!(full_in(&days(&[10, 20, 30, 40, 50, 60, 70])), Some(3));
        assert_eq!(full_in(&days(&[40, 50, 60, 70, 80, 90])), None, "too few days");
        assert_eq!(full_in(&days(&[50; 10])), None, "it does not fill");
        assert_eq!(full_in(&days(&[70, 60, 50, 40, 30, 20, 10])), None, "it empties");
        assert_eq!(full_in(&days(&[10, 10, 10, 10, 10, 10, 11])), None, "in years");
        assert_eq!(full_in(&days(&[94, 95, 96, 97, 98, 99, 100])), Some(0));
        assert_eq!(full_in(&[]), None);
    }

    #[test]
    fn what_is_of_no_kind_is_the_rest_and_comes_last() {
        let known = serde_json::json!({ "files": 10, "database": 30, "trash": 0 });
        let said: Vec<(String, i64)> = parts(100, known.as_object().unwrap())
            .into_iter()
            .map(|p| (p.kind, p.bytes))
            .collect();
        assert_eq!(
            said,
            [
                ("database".to_owned(), 30),
                ("files".to_owned(), 10),
                ("rest".to_owned(), 60)
            ]
        );
        // Counted at two moments, the parts may be more than the whole.
        assert_eq!(parts(20, known.as_object().unwrap()).len(), 2);
    }
}
