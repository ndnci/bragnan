//! Run steps: each creation and change is mirrored in the event log.

use bragnan_core::error::Error;
use bragnan_core::ids::new_id;
use bragnan_db::{Db, Scope, db_err, sqlx};
use serde_json::json;
use uuid::Uuid;

use crate::events;
use crate::protocol::{EventType, StepKind, StepStatus};

pub struct NewStep<'a> {
    pub run_id: Uuid,
    pub parent: Option<Uuid>,
    pub kind: StepKind,
    pub title: &'a str,
    pub model: Option<&'a str>,
    pub tool: Option<&'a str>,
}

/// Creates a running step.
pub async fn start(db: &Db, scope: Scope, s: NewStep<'_>) -> Result<Uuid, Error> {
    let id = new_id();
    let mut tx = db.scoped(scope).await?;
    sqlx::query(
        "INSERT INTO run_steps (id, tenant_id, run_id, parent_step_id, kind, status, title, model, tool, started_at)
         VALUES ($1, $2, $3, $4, $5, 'running', $6, $7, $8, now())",
    )
    .bind(id)
    .bind(scope.tenant_id)
    .bind(s.run_id)
    .bind(s.parent)
    .bind(s.kind.as_str())
    .bind(s.title)
    .bind(s.model)
    .bind(s.tool)
    .execute(&mut *tx)
    .await
    .map_err(db_err)?;
    events::append(
        &mut tx,
        scope.tenant_id,
        s.run_id,
        Some(id),
        EventType::StepCreated,
        json!({ "step_id": id, "parent_step_id": s.parent, "kind": s.kind.as_str(), "status": "running",
                "title": s.title, "model": s.model, "tool": s.tool }),
    )
    .await?;
    tx.commit().await.map_err(db_err)?;
    Ok(id)
}

#[derive(Debug, Default, Clone, Copy)]
pub struct StepUsage {
    pub tokens_in: i64,
    pub tokens_out: i64,
    pub cost_micros: i64,
}

/// Moves a step to a terminal status with a public, factual summary.
pub async fn finish(
    db: &Db,
    scope: Scope,
    run_id: Uuid,
    step_id: Uuid,
    status: StepStatus,
    summary: Option<&str>,
    usage: StepUsage,
) -> Result<(), Error> {
    let summary = summary.map(|s| s.chars().take(4000).collect::<String>());
    let mut tx = db.scoped(scope).await?;
    sqlx::query(
        "UPDATE run_steps SET status = $2::step_status, public_summary = $3, tokens_in = $4, tokens_out = $5,
             cost_micros = $6, finished_at = now() WHERE id = $1",
    )
    .bind(step_id)
    .bind(status.as_str())
    .bind(&summary)
    .bind(usage.tokens_in)
    .bind(usage.tokens_out)
    .bind(usage.cost_micros)
    .execute(&mut *tx)
    .await
    .map_err(db_err)?;
    events::append(
        &mut tx,
        scope.tenant_id,
        run_id,
        Some(step_id),
        EventType::StepUpdated,
        json!({ "step_id": step_id, "status": status.as_str(), "summary": summary,
                "usage": { "tokens_in": usage.tokens_in, "tokens_out": usage.tokens_out, "cost_micros": usage.cost_micros } }),
    )
    .await?;
    tx.commit().await.map_err(db_err)?;
    Ok(())
}

/// After a crash, steps left "running" are closed: steps that may have had an external side effect
/// (tools) become `uncertain` (never retried blindly), the others `failed`. Returns how many.
pub async fn close_interrupted(db: &Db, scope: Scope, run_id: Uuid) -> Result<u64, Error> {
    let mut tx = db.scoped(scope).await?;
    let rows: Vec<(Uuid, String)> = sqlx::query_as(
        "UPDATE run_steps SET status = CASE WHEN kind = 'tool' THEN 'uncertain'::step_status ELSE 'failed'::step_status END,
             public_summary = coalesce(public_summary, 'Interrupted (the worker stopped).'), finished_at = now()
         WHERE run_id = $1 AND status = 'running' RETURNING id, status::text",
    )
    .bind(run_id)
    .fetch_all(&mut *tx)
    .await
    .map_err(db_err)?;
    for (id, status) in &rows {
        events::append(
            &mut tx,
            scope.tenant_id,
            run_id,
            Some(*id),
            EventType::StepUpdated,
            json!({ "step_id": id, "status": status, "summary": "Interrupted (the worker stopped)." }),
        )
        .await?;
    }
    tx.commit().await.map_err(db_err)?;
    Ok(rows.len() as u64)
}
