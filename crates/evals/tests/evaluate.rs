#![allow(clippy::unwrap_used, clippy::expect_used)]
//! A small evaluation end to end against PostgreSQL, with the hashed test embedder.

use bragnan_core::config::Mode;
use bragnan_evals::corpus::Spec;
use bragnan_evals::{Options, evaluate};
use bragnan_memory::embed::HashEmbedder;

fn admin_url() -> String {
    std::env::var("TEST_DATABASE_URL")
        .or_else(|_| std::env::var("DATABASE_URL"))
        .expect("TEST_DATABASE_URL or DATABASE_URL (run `make up`)")
}

fn small() -> Spec {
    Spec {
        seed: 11,
        users: 3,
        facts_per_user: 6,
        noise_per_user: 6,
        ..Spec::default()
    }
}

#[tokio::test]
async fn evaluation_measures_retrieval_and_holds_guarantees() {
    let embedder = HashEmbedder::new(Mode::Test).unwrap();
    let report = evaluate(
        &admin_url(),
        Some(&embedder),
        true,
        Options {
            spec: small(),
            calibrate: false,
        },
    )
    .await
    .unwrap();
    assert!(
        report.guarantees_hold(),
        "{:#?} {:#?}",
        report.isolation,
        report.forgetting
    );
    assert!(report.isolation.checked_results > 0);
    assert_eq!(report.forgetting.forgotten, 3 * 2);
    let names: Vec<&str> = report.retrieval.iter().map(|r| r.strategy.as_str()).collect();
    assert_eq!(
        names,
        [
            "recent (baseline)",
            "lexical",
            "vector",
            "hybrid",
            "hybrid without MMR",
            "hybrid without priors",
            "graph-assisted hybrid"
        ]
    );
    for r in &report.retrieval {
        for v in [
            r.overall.recall_at_1,
            r.overall.recall_at_5,
            r.overall.mrr,
            r.overall.ndcg_at_10,
        ] {
            assert!((0.0..=1.0).contains(&v), "{r:?}");
        }
        assert_eq!(r.overall.questions, 3 * (6 * 2 + 3 * 2));
    }
    let hybrid = report.retrieval.iter().find(|r| r.strategy == "hybrid").unwrap();
    let recent = &report.retrieval[0];
    // Ranking must beat "the latest memories", and documents are only found by search.
    assert!(
        hybrid.overall.recall_at_5 > recent.overall.recall_at_5,
        "{hybrid:?} vs {recent:?}"
    );
    assert_eq!(recent.document_passages.recall_at_5, 0.0);
    assert!(report.router.messages == 3 * 12);
    let md = report.markdown();
    assert!(md.contains("test double"));
    assert!(md.contains("| hybrid |"));
    println!("{md}");
}

#[tokio::test]
async fn calibration_never_does_worse_than_the_defaults() {
    let report = evaluate(
        &admin_url(),
        None,
        false,
        Options {
            spec: Spec { users: 2, ..small() },
            calibrate: true,
        },
    )
    .await
    .unwrap();
    println!("{}", report.markdown());
    let c = report.calibration.expect("calibration");
    assert_eq!(c.key, "lexical");
    assert!(c.best_f1 >= c.default_f1);
    assert!(c.candidates_tried > 1);
    assert!(report.retrieval.iter().all(|r| r.strategy != "vector"));
}
