//! Evaluation of memory and retrieval (E-001).
//!
//! `evaluate` builds a synthetic multilingual corpus from a seed, loads it into a throwaway
//! database, and measures:
//! - retrieval per strategy (a recency baseline, lexical, vector, hybrid, and ablations without
//!   MMR, without priors and with entity-graph expansion): recall@1/@5, MRR, nDCG@10, latency,
//!   split by same-language, cross-lingual and document questions;
//! - isolation: no result ever belongs to another user;
//! - forgetting: forgotten facts are never returned again, leave no rows and are not relearned;
//! - the context router: pairwise precision/recall/F1 against the true topics, and optionally a
//!   calibration of its thresholds for the embedding model;
//! - light/main model routing on a labelled multilingual sample of requests.
//!
//! Nothing here calls a language model. Figures are only valid for the recorded environment,
//! dataset and parameters.

pub mod corpus;
pub mod metrics;
pub mod report;
pub mod run;
pub mod tempdb;
pub mod tiering;

use std::time::Instant;

use bragnan_memory::embed::Embedder;

use crate::corpus::{Corpus, Gold, Spec};
use crate::report::{Dataset, Environment, Report};
use crate::tempdb::TempDb;

#[derive(Debug, Clone, Copy)]
pub struct Options {
    pub spec: Spec,
    /// Also search for better router thresholds.
    pub calibrate: bool,
}

fn dataset(c: &Corpus) -> Dataset {
    let users = &c.users;
    Dataset {
        seed: c.seed,
        users: users.len(),
        languages: {
            let mut l: Vec<String> = users.iter().map(|u| u.lang.clone()).collect();
            l.dedup();
            l
        },
        facts: users.iter().map(|u| u.facts.len()).sum(),
        distractors: users.iter().map(|u| u.noise.len()).sum(),
        documents: users.iter().map(|u| u.documents.len()).sum(),
        questions: users.iter().map(|u| u.questions.len()).sum(),
        cross_lingual_questions: users
            .iter()
            .flat_map(|u| &u.questions)
            .filter(|q| q.cross_lingual && matches!(q.gold, Gold::Fact(_)))
            .count(),
        conversation_messages: users.iter().map(|u| u.conversation.len()).sum(),
    }
}

/// Runs the whole evaluation in a temporary database created next to `admin_url`'s, and drops it
/// afterwards (also on failure).
pub async fn evaluate(
    admin_url: &str,
    embedder: Option<&dyn Embedder>,
    test_double: bool,
    opts: Options,
) -> anyhow::Result<Report> {
    let temp = TempDb::create(admin_url).await?;
    let result = evaluate_in(&temp, embedder, test_double, opts).await;
    let dropped = temp.drop_db().await;
    let report = result?;
    dropped?;
    Ok(report)
}

async fn evaluate_in(
    temp: &TempDb,
    embedder: Option<&dyn Embedder>,
    test_double: bool,
    opts: Options,
) -> anyhow::Result<Report> {
    let started_at = time::OffsetDateTime::now_utc();
    let clock = Instant::now();
    let db = &temp.db;
    let corpus = corpus::generate(opts.spec);
    let postgres: Option<String> = sqlx::query_scalar("SELECT version()")
        .fetch_one(db.system())
        .await
        .ok()
        .map(|v: String| v.split(" on ").next().unwrap_or(&v).to_string());

    let users = run::load(db, &corpus, embedder).await?;
    let retrieval = run::retrieval(db, &corpus, &users, embedder).await?;
    let isolation = run::isolation(db, &corpus, &users, embedder).await?;
    let forgetting = run::forgetting(db, &corpus, &users, embedder).await?;
    let router = run::router_eval(db, &corpus, embedder).await?;
    // The same users with topics close to each other: the hard cases.
    let close = corpus::generate(corpus::Spec {
        topics: 6,
        ..opts.spec
    });
    let router_close = run::router_eval(db, &close, embedder).await?;
    let calibration = if opts.calibrate {
        Some(run::calibrate(db, &corpus, embedder).await?)
    } else {
        None
    };
    let tiering = tiering::evaluate();
    let resources = run::resources(db).await;
    Ok(Report {
        started_at,
        duration_s: clock.elapsed().as_secs_f64(),
        environment: Environment::detect(postgres),
        dataset: dataset(&corpus),
        embedder: embedder.map(|e| e.model().to_string()),
        embedder_is_test_double: test_double,
        retrieval,
        isolation,
        forgetting,
        router,
        router_close,
        calibration,
        tiering,
        resources,
    })
}
