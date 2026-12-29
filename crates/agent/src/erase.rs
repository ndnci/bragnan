//! Requests a person deletes for good (ADR-0119): from the menu of a message, from the terminal, or by asking
//! the assistant.

use std::sync::{Arc, LazyLock};
use std::time::Duration;

use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{Db, Scope, db_err, sqlx};
use bragnan_providers::BoxFuture;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::tools::{Effect, Risk, Tool, ToolCtx, ToolDef, ToolError, ToolOutput};

pub const DELETE_REQUESTS: &str = "delete_requests";
/// What one call of the assistant deletes at most: the person reads the whole list before.
const MAX_AT_ONCE: usize = 30;

/// Deletes requests of the signed-in person: what they asked, its answer, its steps, those of its helpers and
/// the notifications that quote it. Requests before and after it stay, even in the same conversation. What it made (files,
/// tasks) and what was remembered from it stay, and so does what it cost: budgets count it. All of them go, or none.
pub async fn erase(db: &Db, scope: Scope, ids: &[Uuid]) -> Result<u64, Error> {
    let mut wanted = ids.to_vec();
    wanted.sort_unstable();
    wanted.dedup();
    // Whose they are is what the policies of the database say, before anything is deleted as the system.
    let mut tx = db.scoped(scope).await?;
    let own: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM runs WHERE id = ANY ($1) AND user_id = app_user() AND parent_run_id IS NULL",
    )
    .bind(&wanted)
    .fetch_all(&mut *tx)
    .await
    .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    if own.is_empty() || own.len() != wanted.len() {
        return Err(Error::not_found());
    }

    let mut tx = db.system().begin().await.map_err(db_err)?;
    let found: Vec<(Uuid, Uuid, Option<Uuid>, bool)> = sqlx::query_as(
        "SELECT id, conversation_id, context_id, status IN ('succeeded', 'failed', 'cancelled') FROM runs
         WHERE id = ANY ($1) AND tenant_id = $2 AND user_id = $3 ORDER BY id FOR UPDATE",
    )
    .bind(&own)
    .bind(scope.tenant_id)
    .bind(scope.user_id)
    .fetch_all(&mut *tx)
    .await
    .map_err(db_err)?;
    if found.iter().any(|(_, _, _, over)| !over) {
        return Err(Error::new(
            ErrorKind::Conflict,
            "This request is not over: stop it before deleting it.",
        ));
    }
    let runs: Vec<Uuid> = found.iter().map(|f| f.0).collect();
    let conversations: Vec<Uuid> = found.iter().map(|f| f.1).collect();
    let mut contexts: Vec<Uuid> = found.iter().filter_map(|f| f.2).collect();
    contexts.sort_unstable();
    contexts.dedup();
    let messages: Vec<Uuid> = sqlx::query_scalar(
        "SELECT m.id FROM messages m
         WHERE m.user_id = $2 AND m.conversation_id = ANY ($3)
           AND (m.run_id IN (SELECT id FROM runs WHERE id = ANY ($1) OR parent_run_id = ANY ($1))
                OR m.id IN (SELECT input_message_id FROM runs WHERE id = ANY ($1)))
           -- What another request also answers stays with it.
           AND NOT EXISTS (SELECT 1 FROM runs r WHERE r.input_message_id = m.id AND r.id <> ALL ($1))",
    )
    .bind(&runs)
    .bind(scope.user_id)
    .bind(&conversations)
    .fetch_all(&mut *tx)
    .await
    .map_err(db_err)?;
    crate::private::delete_runs(&mut tx, &runs).await?;
    sqlx::query("DELETE FROM messages WHERE id = ANY ($1)")
        .bind(&messages)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    // Its title is what was asked first: with nothing left in it, it goes too.
    sqlx::query(
        "DELETE FROM conversations v WHERE v.id = ANY ($1)
           AND NOT EXISTS (SELECT 1 FROM messages m WHERE m.conversation_id = v.id)
           AND NOT EXISTS (SELECT 1 FROM runs r WHERE r.conversation_id = v.id)",
    )
    .bind(&conversations)
    .execute(&mut *tx)
    .await
    .map_err(db_err)?;
    // Its summary was written with them.
    sqlx::query("UPDATE contexts SET summary_stale = true WHERE id = ANY ($1)")
        .bind(&contexts)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;

    // The words that bring a request to a topic came from its messages too.
    let mut tx = db.scoped(scope).await?;
    for context in contexts {
        bragnan_memory::contexts::rebuild_keywords(&mut tx, context).await?;
        // The title of a topic is what was asked first in it: one with nothing left goes too.
        let empty: bool = sqlx::query_scalar(
            "SELECT NOT c.pinned AND c.kind = 'topic' AND NOT EXISTS (
                 SELECT 1 FROM contexts o WHERE (o.id = c.id OR o.merged_into = c.id)
                   AND (EXISTS (SELECT 1 FROM messages m WHERE m.context_id = o.id)
                        OR EXISTS (SELECT 1 FROM runs r WHERE r.context_id = o.id)
                        OR EXISTS (SELECT 1 FROM memory_items i WHERE i.context_id = o.id)
                        OR EXISTS (SELECT 1 FROM sources s WHERE s.context_id = o.id)))
             FROM contexts c WHERE c.id = $1 AND c.user_id = app_user()",
        )
        .bind(context)
        .fetch_optional(&mut *tx)
        .await
        .map_err(db_err)?
        .unwrap_or(false);
        if empty {
            bragnan_memory::forget::forget_context(&mut tx, context, false).await?;
        }
    }
    tx.commit().await.map_err(db_err)?;
    Ok(runs.len() as u64)
}

pub fn all() -> Vec<Arc<dyn Tool>> {
    vec![Arc::new(DeleteRequests)]
}

struct DeleteRequests;

static DEF: LazyLock<ToolDef> = LazyLock::new(|| ToolDef {
    name: DELETE_REQUESTS,
    title: "Delete requests",
    description: "Deletes past requests of the user for good, each with its answer and its steps, when they ask \
                  for it: one request, or the copies of one sent several times (keep the one that was answered). \
                  Take the identifiers from find_requests: the ID in /requests/ID. What the requests made and \
                  what is remembered from them stays. The request you are answering cannot be deleted.",
    parameters: json!({
        "type": "object",
        "properties": {
            "request_ids": {
                "type": "array",
                "items": { "type": "string", "format": "uuid" },
                "minItems": 1,
                "maxItems": MAX_AT_ONCE
            }
        },
        "required": ["request_ids"],
        "additionalProperties": false
    }),
    effect: Effect::Write,
    risk: Risk::Sensitive,
    timeout: Duration::from_secs(20),
    internal: false,
    core: false,
});

fn ids(args: &Value) -> Vec<Uuid> {
    args["request_ids"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_str()?.parse().ok())
        .collect()
}

impl Tool for DeleteRequests {
    fn def(&self) -> &ToolDef {
        &DEF
    }

    /// Each request with its day and its first words: an identifier says nothing to anyone.
    fn approval_about<'a>(&'a self, ctx: &'a ToolCtx, args: &'a Value) -> BoxFuture<'a, Option<String>> {
        Box::pin(async move {
            let mut tx = ctx.db.scoped(ctx.scope).await.ok()?;
            let asked: Vec<String> = sqlx::query_scalar(
                "SELECT to_char(r.created_at AT TIME ZONE u.timezone, 'YYYY-MM-DD HH24:MI') || ' · '
                        || left(regexp_replace(m.content, '\\s+', ' ', 'g'), 160)
                 FROM runs r JOIN messages m ON m.id = r.input_message_id JOIN users u ON u.id = r.user_id
                 WHERE r.id = ANY ($1) AND r.user_id = app_user() ORDER BY r.created_at",
            )
            .bind(ids(args))
            .fetch_all(&mut *tx)
            .await
            .ok()?;
            tx.commit().await.ok()?;
            (!asked.is_empty()).then(|| asked.join("\n"))
        })
    }

    fn call(&self, ctx: ToolCtx, args: Value) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let ids = ids(&args);
            if ids.contains(&ctx.run_id) {
                return Err(ToolError::Invalid(
                    "This is the request you are answering: leave it out. The user can delete it from the menu of \
                     their message once it is answered."
                        .into(),
                ));
            }
            let gone = erase(&ctx.db, ctx.scope, &ids).await.map_err(|e| match e.kind {
                ErrorKind::NotFound => ToolError::Invalid(
                    "One of these is not a request of the user, or is already deleted: nothing was deleted. Look \
                     for them again with find_requests."
                        .into(),
                ),
                ErrorKind::Conflict => ToolError::Invalid(
                    "One of these requests is not over: nothing was deleted. Leave it out, or ask the user to \
                     stop it."
                        .into(),
                ),
                _ => e.into(),
            })?;
            Ok(ToolOutput {
                content: format!("Deleted {gone} request(s) for good."),
                summary: said!("Deleted {gone} request(s).", gone = gone),
                subject: None,
            })
        })
    }
}
