//! The model transcript of a run (checkpoint, ADR-0009). Appended after each model turn and each
//! batch of tool results; replayed on resume so finished turns are neither re-asked nor re-executed.
//! Never exposed through the public event log (it may contain tool outputs and user data).

use bragnan_core::error::Error;
use bragnan_db::{Db, Scope, Tx, db_err, sqlx};
use bragnan_providers::ChatMessage;
use uuid::Uuid;

/// Appends a message; the sequence is allocated under the run row lock.
pub async fn append(tx: &mut Tx, scope: Scope, run_id: Uuid, message: &ChatMessage) -> Result<(), Error> {
    let value = serde_json::to_value(message).map_err(Error::internal)?;
    sqlx::query(
        "INSERT INTO run_turns (run_id, seq, tenant_id, message)
         SELECT $1, coalesce(max(seq), 0) + 1, $2, $3 FROM run_turns WHERE run_id = $1",
    )
    .bind(run_id)
    .bind(scope.tenant_id)
    .bind(value)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(())
}

pub async fn push(db: &Db, scope: Scope, run_id: Uuid, message: &ChatMessage) -> Result<(), Error> {
    let mut tx = db.scoped(scope).await?;
    // Serialize appenders of the same run (the executor and a concurrent "steer").
    sqlx::query("SELECT 1 FROM runs WHERE id = $1 FOR UPDATE")
        .bind(run_id)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    append(&mut tx, scope, run_id, message).await?;
    tx.commit().await.map_err(db_err)
}

pub async fn load(db: &Db, scope: Scope, run_id: Uuid) -> Result<Vec<ChatMessage>, Error> {
    let mut tx = db.scoped(scope).await?;
    let rows: Vec<(serde_json::Value,)> =
        sqlx::query_as("SELECT message FROM run_turns WHERE run_id = $1 ORDER BY seq")
            .bind(run_id)
            .fetch_all(&mut *tx)
            .await
            .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    rows.into_iter()
        .map(|(v,)| serde_json::from_value(v).map_err(Error::internal))
        .collect()
}

/// Notes that stand for the first `upto` messages of a long transcript in what the model is sent
/// (ADR-0098). The messages themselves stay.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notes {
    pub upto: usize,
    pub text: String,
}

/// The latest notes of a run.
pub async fn notes(db: &Db, scope: Scope, run_id: Uuid) -> Result<Option<Notes>, Error> {
    let mut tx = db.scoped(scope).await?;
    let row: Option<(i32, String)> =
        sqlx::query_as("SELECT upto, content FROM run_notes WHERE run_id = $1 ORDER BY upto DESC LIMIT 1")
            .bind(run_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    Ok(row.map(|(upto, text)| Notes {
        upto: usize::try_from(upto).unwrap_or(0),
        text,
    }))
}

pub async fn save_notes(db: &Db, scope: Scope, run_id: Uuid, notes: &Notes) -> Result<(), Error> {
    let mut tx = db.scoped(scope).await?;
    sqlx::query(
        "INSERT INTO run_notes (run_id, upto, tenant_id, content) VALUES ($1, $2, $3, $4)
         ON CONFLICT (run_id, upto) DO NOTHING",
    )
    .bind(run_id)
    .bind(i32::try_from(notes.upto).map_err(Error::internal)?)
    .bind(scope.tenant_id)
    .bind(&notes.text)
    .execute(&mut *tx)
    .await
    .map_err(db_err)?;
    tx.commit().await.map_err(db_err)
}
