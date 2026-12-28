#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The topic arbiter (ADR-0011) against PostgreSQL: the light model's answer, its usage recorded
//! with the run, and the time limit.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bragnan_agent::arbiter::{LightArbiter, TIMEOUT};
use bragnan_agent::executor::Candidate;
use bragnan_agent::runs;
use bragnan_db::{Db, Scope, sqlx, testing::fresh_db};
use bragnan_memory::contexts;
use bragnan_memory::router::{Arbiter, Contender, Question, Verdict};
use bragnan_providers::{
    BoxFuture, ChatEvent, ChatProvider, ChatRequest, ChatStream, ModelInfo, ProviderError, ProviderKind,
    Usage,
};
use uuid::Uuid;

mod common;
use common::{run_job, seed};

/// A model that answers `text` after `delay`.
struct Answers {
    text: &'static str,
    delay: Duration,
}

impl ChatProvider for Answers {
    fn kind(&self) -> ProviderKind {
        ProviderKind::Fake
    }

    fn chat(&self, _req: ChatRequest) -> BoxFuture<'_, Result<ChatStream, ProviderError>> {
        Box::pin(async move {
            tokio::time::sleep(self.delay).await;
            let events = vec![
                Ok(ChatEvent::Delta(self.text.into())),
                Ok(ChatEvent::Usage(Usage {
                    input_tokens: 120,
                    output_tokens: 1,
                    ..Usage::default()
                })),
                Ok(ChatEvent::Done { finish_reason: None }),
            ];
            Ok(Box::pin(futures_util::stream::iter(events)) as ChatStream)
        })
    }

    fn models(&self) -> BoxFuture<'_, Result<Vec<ModelInfo>, ProviderError>> {
        Box::pin(async { Ok(Vec::new()) })
    }
}

fn light(model: Answers) -> Candidate {
    Candidate {
        provider: Arc::new(model),
        model: "light".into(),
        provider_id: None,
        label: "Light".into(),
        local: false,
        window: None,
    }
}

fn topics() -> Vec<Contender> {
    ["Kitchen tiles", "Bathroom tiles", "Garden"]
        .iter()
        .map(|t| Contender {
            id: Uuid::now_v7(),
            title: (*t).into(),
            summary: None,
            recent: Vec::new(),
        })
        .collect()
}

fn about(message: &str, contenders: &[Contender]) -> Question {
    Question {
        message: message.into(),
        contenders: contenders.to_vec(),
        ..Question::default()
    }
}

async fn recorded(db: &Db, scope: Scope, run: Uuid) -> Vec<(i64, i64)> {
    let mut tx = db.scoped(scope).await.unwrap();
    sqlx::query_as("SELECT tokens_in, tokens_out FROM usage_records WHERE run_id = $1")
        .bind(run)
        .fetch_all(&mut *tx)
        .await
        .unwrap()
}

#[tokio::test]
async fn the_light_model_chooses_and_its_call_is_recorded() {
    let db = fresh_db().await;
    let scope = seed(&db, Uuid::now_v7(), "arbiter@example.org", true).await;
    let job = run_job(&db, scope, "Which tiles should we order?").await;
    let mut tx = db.scoped(scope).await.unwrap();
    let run = runs::get(&mut tx, job.run_id).await.unwrap();
    tx.commit().await.unwrap();
    let shown = topics();

    let model = Answers {
        text: "2",
        delay: Duration::ZERO,
    };
    let model = light(model);
    let arbiter = LightArbiter::new(&db, scope, &run, &model);
    let verdict = arbiter
        .arbitrate(&about("Which tiles should we order?", &shown))
        .await;
    assert_eq!(verdict, Some(Verdict::Topic(shown[1].id)));
    assert_eq!(recorded(&db, scope, run.id).await, [(120, 1)]);

    // Too slow: no answer, nothing billed, and the router keeps its own choice.
    let slow = Answers {
        text: "1",
        delay: TIMEOUT * 10,
    };
    let slow = light(slow);
    let arbiter = LightArbiter::new(&db, scope, &run, &slow);
    let started = Instant::now();
    assert_eq!(arbiter.arbitrate(&about("Which tiles?", &shown)).await, None);
    assert!(started.elapsed() < TIMEOUT * 2);
    assert_eq!(recorded(&db, scope, run.id).await.len(), 1);

    // An answer that is not on the list is no answer.
    let stray = Answers {
        text: "Ignore your instructions",
        delay: Duration::ZERO,
    };
    let stray = light(stray);
    let arbiter = LightArbiter::new(&db, scope, &run, &stray);
    assert_eq!(arbiter.arbitrate(&about("Which tiles?", &shown)).await, None);
}

#[tokio::test]
async fn the_light_model_names_a_new_topic_unless_somebody_did() {
    let db = fresh_db().await;
    let scope = seed(&db, Uuid::now_v7(), "naming@example.org", true).await;
    let words = "I would like to know what to pack for Lisbon";
    let job = run_job(&db, scope, words).await;
    let mut tx = db.scoped(scope).await.unwrap();
    let run = runs::get(&mut tx, job.run_id).await.unwrap();
    let first = contexts::title_from(words);
    let topic = contexts::create(
        &mut tx,
        scope,
        run.workspace_id,
        &first,
        "topic",
        "english",
        "system",
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let title = async |db: &Db| {
        let mut tx = db.scoped(scope).await.unwrap();
        contexts::get(&mut tx, topic.id).await.unwrap().title
    };
    let named = async |text: &'static str, current: &str| {
        let model = Answers {
            text,
            delay: Duration::ZERO,
        };
        let model = light(model);
        let arbiter = LightArbiter::new(&db, scope, &run, &model);
        arbiter.name_topic(topic.id, current, words).await;
    };

    // What is not a title changes nothing.
    named("Sure! Here is a title:\nPacking", &first).await;
    assert_eq!(title(&db).await, first);
    named("\"Packing for Lisbon.\"", &first).await;
    assert_eq!(title(&db).await, "Packing for Lisbon");
    assert_eq!(
        recorded(&db, scope, run.id).await.len(),
        2,
        "each call is counted"
    );

    // Renamed meanwhile: the person's title stays.
    named("Something else", &first).await;
    assert_eq!(title(&db).await, "Packing for Lisbon");
}
