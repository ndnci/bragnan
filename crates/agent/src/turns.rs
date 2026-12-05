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
