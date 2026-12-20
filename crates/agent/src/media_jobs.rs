//! What a creating tool is doing at a service (ADR-0086): one row per tool call, so that a worker
//! that stops is followed by another one, which asks about the same task instead of paying for a
//! second one.

use bragnan_core::error::Error;
use bragnan_core::ids::new_id;
use bragnan_db::{Db, Scope, db_err, sqlx};
use bragnan_providers::{ModelUse, Task};
use serde_json::Value;
use uuid::Uuid;

/// Which call: the run and the tool call's own key.
#[derive(Clone, Copy)]
pub struct Call<'a> {
    pub db: &'a Db,
    pub scope: Scope,
    pub run_id: Uuid,
    pub key: &'a str,
}

#[derive(Debug, Clone, PartialEq, Eq, sqlx::Type)]
#[sqlx(type_name = "text", rename_all = "snake_case")]
pub enum Status {
    /// Asked, no answer yet.
    Sending,
    /// The service works on the task.
    Working,
    Done,
    Failed,
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Job {
    pub provider_id: Option<Uuid>,
    pub model: String,
    pub status: Status,
    pub task: Option<Value>,
    /// Held on the budgets; none once the cost is counted.
    pub reservation_id: Option<Uuid>,
    /// What is stored already, in order.
    pub files: Vec<Uuid>,
}

impl Job {
    pub fn task(&self) -> Option<Task> {
        serde_json::from_value(self.task.clone()?).ok()
    }
}

/// What changes; the rest stays.
#[derive(Default)]
struct Change {
    status: Option<&'static str>,
    task: Option<Value>,
    files: Vec<Uuid>,
    counted: bool,
}

impl Call<'_> {
    pub async fn find(&self) -> Result<Option<Job>, Error> {
        let mut tx = self.db.scoped(self.scope).await?;
        let job = sqlx::query_as(
            "SELECT provider_id, model, status, task, reservation_id, files
             FROM media_jobs WHERE run_id = $1 AND call_key = $2",
        )
        .bind(self.run_id)
        .bind(self.key)
        .fetch_optional(&mut *tx)
        .await
        .map_err(db_err)?;
        tx.commit().await.map_err(db_err)?;
        Ok(job)
    }

    /// Before a service is asked: the first one, or the next when it failed.
    pub async fn sending(
        &self,
        wanted: ModelUse,
        provider_id: Option<Uuid>,
        model: &str,
        reservation: Uuid,
    ) -> Result<(), Error> {
        let mut tx = self.db.scoped(self.scope).await?;
        sqlx::query(
            "INSERT INTO media_jobs (id, tenant_id, user_id, run_id, call_key, makes, provider_id, model,
                                     reservation_id)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)
             ON CONFLICT (run_id, call_key) DO UPDATE
             SET provider_id = excluded.provider_id, model = excluded.model, status = 'sending', task = NULL,
                 reservation_id = excluded.reservation_id, updated_at = now()",
        )
        .bind(new_id())
        .bind(self.scope.tenant_id)
        .bind(self.scope.user_id)
        .bind(self.run_id)
        .bind(self.key)
        .bind(wanted.as_str())
        .bind(provider_id)
        .bind(model)
        .bind(reservation)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
        tx.commit().await.map_err(db_err)
    }

    pub async fn working(&self, task: &Task) -> Result<(), Error> {
        self.change(Change {
            status: Some("working"),
            task: Some(serde_json::to_value(task).map_err(Error::internal)?),
            ..Change::default()
        })
        .await
    }

    /// Its cost is counted: nothing is held any more.
    pub async fn counted(&self) -> Result<(), Error> {
        self.change(Change {
            counted: true,
            ..Change::default()
        })
        .await
    }

    pub async fn stored(&self, file: Uuid) -> Result<(), Error> {
        self.change(Change {
            files: vec![file],
            ..Change::default()
        })
        .await
    }

    pub async fn failed(&self) -> Result<(), Error> {
        self.change(Change {
            status: Some("failed"),
            counted: true,
            ..Change::default()
        })
        .await
    }

    async fn change(&self, c: Change) -> Result<(), Error> {
        let mut tx = self.db.scoped(self.scope).await?;
        sqlx::query(
            "UPDATE media_jobs SET status = coalesce($3, status), task = coalesce($4, task), files = files || $5,
                 reservation_id = CASE WHEN $6 THEN NULL ELSE reservation_id END, updated_at = now()
             WHERE run_id = $1 AND call_key = $2",
        )
        .bind(self.run_id)
        .bind(self.key)
        .bind(c.status)
        .bind(c.task)
        .bind(c.files)
        .bind(c.counted)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
        tx.commit().await.map_err(db_err)
    }

    /// All is stored: the files are shown with the answer.
    pub async fn done(&self, step_id: Uuid, shown: Value) -> Result<(), Error> {
        let mut tx = self.db.scoped(self.scope).await?;
        sqlx::query(
            "UPDATE media_jobs SET status = 'done', updated_at = now() WHERE run_id = $1 AND call_key = $2",
        )
        .bind(self.run_id)
        .bind(self.key)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
        crate::events::append(
            &mut tx,
            self.scope.tenant_id,
            self.run_id,
            Some(step_id),
            crate::protocol::EventType::MediaCreated,
            shown,
        )
        .await?;
        tx.commit().await.map_err(db_err)
    }
}
