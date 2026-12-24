//! What the live views of an answer last read (ADR-0138), for where nobody can read them again: a chat, an
//! email, a notification.

use bragnan_core::error::Error;
use bragnan_db::{db_err, sqlx};
use bragnan_views::live;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use uuid::Uuid;

/// Which view or button of a request: the key of `answer_live`.
pub fn part(what: &[&Value]) -> Vec<u8> {
    let mut hash = Sha256::new();
    for one in what {
        hash.update(one.to_string().as_bytes());
        hash.update([0]);
    }
    hash.finalize().to_vec()
}

/// An answer with what its live views last read (system path: the caller knows whose answer it is).
pub async fn with_last_reading(pool: &sqlx::PgPool, run: Uuid, answer: &str) -> Result<String, Error> {
    if live::all(answer).is_empty() {
        return Ok(answer.to_owned());
    }
    let rows: Vec<(Vec<u8>, Value)> =
        sqlx::query_as("SELECT part, data FROM answer_live WHERE run_id = $1 AND data IS NOT NULL")
            .bind(run)
            .fetch_all(pool)
            .await
            .map_err(db_err)?;
    Ok(live::with_data(answer, |l| {
        let part = part(&[&json!(l.name), &l.body]);
        rows.iter().find(|(p, _)| *p == part).map(|(_, d)| d.clone())
    }))
}
