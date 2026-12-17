//! Asking the worker for the vector of a question (ADR-0062).
//!
//! Local models are loaded once per instance, in the worker, because each copy takes hundreds of
//! megabytes. The API needs them for one thing: the vector of what someone searches. It sends the
//! question as a PostgreSQL notification and waits for the answer on a channel of its own: a few
//! milliseconds more than the model itself, and nothing is written to a table. When no worker
//! answers in time, search goes on with words only.

use std::time::Duration;

use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{
    Db, Scope, db_err,
    sqlx::{self, postgres::PgListener},
};
use bragnan_memory::embed::{EmbedKind, Embedder};
use bragnan_providers::BoxFuture;
use serde::{Deserialize, Serialize};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::memory::Embedders;

const QUESTIONS: &str = "bragnan_query_vectors";
/// How long a search waits for meaning before it goes on with words.
const PATIENCE: Duration = Duration::from_secs(4);
/// A notification holds 8000 bytes; models read less than this.
const MAX_TEXT_BYTES: usize = 3500;
/// Questions answered at the same time.
const AT_ONCE: usize = 4;

#[derive(Serialize, Deserialize)]
struct Question {
    /// Also the channel of the answer.
    id: Uuid,
    model: String,
    text: String,
}

fn answers(id: Uuid) -> String {
    format!("bragnan_vector_{}", id.simple())
}

fn clip(text: &str) -> &str {
    let mut end = text.len().min(MAX_TEXT_BYTES);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

fn encode(v: &[f32]) -> String {
    BASE64.encode(v.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>())
}

fn decode(s: &str) -> Option<Vec<f32>> {
    let bytes = BASE64.decode(s).ok()?;
    (!bytes.is_empty() && bytes.len() % 4 == 0).then(|| {
        bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| f32::from_le_bytes(*b))
            .collect()
    })
}

fn unavailable(message: &str) -> Error {
    Error::new(ErrorKind::Unavailable, message)
}

/// The worker's local model, seen from the API.
pub struct AskWorker {
    db: Db,
    model: String,
}

impl AskWorker {
    pub fn new(db: Db, model: String) -> Self {
        Self { db, model }
    }

    async fn ask(&self, text: &str) -> Result<Vec<f32>, Error> {
        if crate::embedding_models::worker_machine(&self.db).await.is_none() {
            return Err(unavailable("The worker is not running."));
        }
        let id = Uuid::new_v4();
        // Control characters take up to six bytes in JSON; they mean nothing to a model.
        let text: String = clip(text)
            .chars()
            .map(|c| if c.is_control() { ' ' } else { c })
            .collect();
        let question = serde_json::to_string(&Question {
            id,
            model: self.model.clone(),
            text,
        })
        .map_err(Error::internal)?;
        let mut listener = PgListener::connect_with(self.db.system()).await.map_err(db_err)?;
        listener.listen(&answers(id)).await.map_err(db_err)?;
        sqlx::query("SELECT pg_notify($1, $2)")
            .bind(QUESTIONS)
            .bind(&question)
            .execute(self.db.system())
            .await
            .map_err(db_err)?;
        let answer = listener.recv().await.map_err(db_err)?;
        decode(answer.payload()).ok_or_else(|| unavailable("The worker could not read this question."))
    }
}

impl Embedder for AskWorker {
    fn model(&self) -> &str {
        &self.model
    }
    fn dim(&self) -> usize {
        // Only the worker knows; every vector says its own size.
        0
    }
    fn local(&self) -> bool {
        true
    }
    fn embed<'a>(
        &'a self,
        texts: Vec<String>,
        kind: EmbedKind,
    ) -> BoxFuture<'a, Result<Vec<Vec<f32>>, Error>> {
        Box::pin(async move {
            if kind == EmbedKind::Passage {
                return Err(unavailable("Texts are indexed by the worker."));
            }
            let mut out = Vec::with_capacity(texts.len());
            for text in &texts {
                let v = tokio::time::timeout(PATIENCE, self.ask(text))
                    .await
                    .map_err(|_| unavailable("The worker did not answer in time."))??;
                out.push(v);
            }
            Ok(out)
        })
    }
}

/// Answers the API's questions until `shutdown` (the worker runs it beside its jobs).
pub async fn serve(db: Db, embedders: Embedders, shutdown: CancellationToken) {
    while !shutdown.is_cancelled() {
        tokio::select! {
            () = shutdown.cancelled() => return,
            r = listen(&db, &embedders) => if let Err(e) = r {
                tracing::warn!(error = %e, "questions to the memory search model are not heard; trying again");
            }
        }
        tokio::select! {
            () = shutdown.cancelled() => return,
            () = tokio::time::sleep(Duration::from_secs(2)) => {}
        }
    }
}

async fn listen(db: &Db, embedders: &Embedders) -> Result<(), sqlx::Error> {
    let mut listener = PgListener::connect_with(db.system()).await?;
    listener.listen(QUESTIONS).await?;
    let slots = std::sync::Arc::new(tokio::sync::Semaphore::new(AT_ONCE));
    loop {
        let n = listener.recv().await?;
        let Ok(q) = serde_json::from_str::<Question>(n.payload()) else {
            continue;
        };
        let Ok(slot) = slots.clone().acquire_owned().await else {
            return Ok(());
        };
        let (db, embedders) = (db.clone(), embedders.clone());
        tokio::spawn(async move {
            // An empty answer is a refusal: the API need not wait.
            let answer = match vector(&db, &embedders, &q).await {
                Ok(v) => encode(&v),
                Err(e) => {
                    tracing::warn!(error = %e.message, "a question got no vector");
                    String::new()
                }
            };
            let sent = sqlx::query("SELECT pg_notify($1, $2)")
                .bind(answers(q.id))
                .bind(answer)
                .execute(db.system())
                .await;
            if let Err(e) = sent {
                tracing::warn!(error = %e, "the vector of a question could not be sent");
            }
            drop(slot);
        });
    }
}

async fn vector(db: &Db, embedders: &Embedders, q: &Question) -> Result<Vec<f32>, Error> {
    // The settings of local models are the instance's: any account reads the same.
    let (tenant_id, user_id): (Uuid, Uuid) = sqlx::query_as(
        "SELECT tenant_id, id FROM users WHERE disabled_at IS NULL ORDER BY created_at LIMIT 1",
    )
    .fetch_one(db.system())
    .await
    .map_err(db_err)?;
    let embedder = embedders
        .configured(db, Scope { tenant_id, user_id })
        .await
        .filter(|e| e.model() == q.model)
        .ok_or_else(|| unavailable("This model is not the one in use."))?;
    embedder
        .embed(vec![q.text.clone()], EmbedKind::Query)
        .await?
        .pop()
        .ok_or_else(|| unavailable("The model returned nothing."))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vectors_and_questions_fit_in_a_notification() {
        let v: Vec<f32> = (0..1024).map(|i| i as f32 / 7.0 - 50.0).collect();
        let s = encode(&v);
        assert!(s.len() < 8000);
        assert_eq!(decode(&s), Some(v));
        assert_eq!(decode(""), None);
        assert_eq!(decode("AAA="), None);

        let q = serde_json::to_string(&Question {
            id: Uuid::nil(),
            model: "m".repeat(200),
            text: clip(&"\"".repeat(9000)).into(),
        })
        .unwrap_or_default();
        assert!(q.len() < 8000, "{}", q.len());
        assert_eq!(clip("é").len(), 2);
        assert_eq!(clip(&"é".repeat(4000)).len() % 2, 0);
    }
}
