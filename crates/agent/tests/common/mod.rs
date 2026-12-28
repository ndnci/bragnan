#![allow(dead_code, clippy::unwrap_used, clippy::expect_used)]
//! Fixtures shared by the agent integration tests.

use std::sync::Arc;

use bragnan_agent::runs::{self, RunJob, StartRun};
use bragnan_db::{Db, Scope, sqlx};
use bragnan_vault::{Envelope, Keyring};
use uuid::Uuid;

/// A user with a personal workspace and an agent.
pub async fn seed(db: &Db, tenant: Uuid, email: &str, admin: bool) -> Scope {
    let (user, ws, agent) = (Uuid::now_v7(), Uuid::now_v7(), Uuid::now_v7());
    let pool = db.system();
    sqlx::query("INSERT INTO tenants (id, name) VALUES ($1, 't') ON CONFLICT DO NOTHING")
        .bind(tenant)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO users (id, tenant_id, email, display_name, role_id)
         VALUES ($1, $2, $3, 'Ada', provided_role($2, CASE WHEN $4 THEN 'owner' ELSE 'member' END))",
    )
    .bind(user)
    .bind(tenant)
    .bind(email)
    .bind(admin)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO workspaces (id, tenant_id, kind, name, created_by) VALUES ($1, $2, 'personal', 'P', $3)",
    )
    .bind(ws)
    .bind(tenant)
    .bind(user)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO memberships (tenant_id, workspace_id, user_id, role) VALUES ($1, $2, $3, 'owner')",
    )
    .bind(tenant)
    .bind(ws)
    .bind(user)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO agents (id, tenant_id, workspace_id, owner_user_id) VALUES ($1, $2, $3, $4)")
        .bind(agent)
        .bind(tenant)
        .bind(ws)
        .bind(user)
        .execute(pool)
        .await
        .unwrap();
    Scope {
        tenant_id: tenant,
        user_id: user,
    }
}

pub fn env() -> Envelope {
    Envelope::new(Arc::new(Keyring::from_key(1, [3u8; 32])))
}

/// A worker took the jobs of the requests, as when they really run.
pub async fn claimed(db: &Db) {
    sqlx::query(
        "UPDATE jobs SET status = 'running', locked_by = 'test', lease_expires_at = now() + interval '5 minutes'
         WHERE kind = 'agent.run' AND status = 'queued'",
    )
    .execute(db.system())
    .await
    .unwrap();
}

pub async fn run_job(db: &Db, scope: Scope, text: &str) -> RunJob {
    start_job(db, scope, text, None).await
}

/// The same, in a conversation that exists.
#[allow(dead_code)]
pub async fn run_job_in(db: &Db, scope: Scope, text: &str, conversation: Uuid) -> RunJob {
    start_job(db, scope, text, Some(conversation)).await
}

async fn start_job(db: &Db, scope: Scope, text: &str, conversation_id: Option<Uuid>) -> RunJob {
    let (run, _) = runs::start(
        db,
        scope,
        StartRun {
            text: text.into(),
            conversation_id,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    RunJob {
        run_id: run.id,
        tenant_id: scope.tenant_id,
        user_id: scope.user_id,
    }
}

/// Whether a model is asked for the title of a new topic, aside from the conversation. The fake models of
/// tests about something else refuse it, so that only the turns count (titles: `model_choice.rs`).
#[allow(dead_code)]
pub fn asks_a_title(request: &str) -> bool {
    request.contains("You name the subject of a person")
}

/// Whether a model is asked which topic a message is about, aside from the conversation too (ADR-0116;
/// what that costs: `arbiter.rs`).
#[allow(dead_code)]
pub fn asks_a_topic(request: &str) -> bool {
    request.contains("You file a person's new message under one of their conversation topics")
}
