#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The topic router may not get worse: the paths that give the same answer on every machine (words
//! only, and the hashed test embedder) are held above floors measured when they were set. A change
//! that routes worse fails the build; one that routes better raises the floors in the same commit.

use bragnan_core::config::Mode;
use bragnan_evals::corpus::Spec;
use bragnan_evals::report::RouterResult;
use bragnan_evals::{Options, evaluate};
use bragnan_memory::embed::{Embedder, HashEmbedder};

fn admin_url() -> String {
    std::env::var("TEST_DATABASE_URL")
        .or_else(|_| std::env::var("DATABASE_URL"))
        .expect("TEST_DATABASE_URL or DATABASE_URL (run `make up`)")
}

/// One user per language.
fn spec() -> Spec {
    Spec {
        seed: 7,
        users: 5,
        facts_per_user: 4,
        noise_per_user: 4,
        ..Spec::default()
    }
}

async fn routed(embedder: Option<&dyn Embedder>) -> (RouterResult, RouterResult) {
    let report = evaluate(
        &admin_url(),
        embedder,
        true,
        Options {
            spec: spec(),
            calibrate: false,
        },
    )
    .await
    .unwrap();
    (report.router, report.router_close)
}

/// At or above `floor` on F1 and accuracy. The paths are deterministic: the floors sit just under
/// what they measured.
fn holds(name: &str, r: &RouterResult, f1: f64, accuracy: f64) {
    eprintln!(
        "{name}: {} messages, {} topics, {} created, F1 {:.3}, accuracy {:.3}",
        r.messages, r.true_topics_per_user, r.contexts_created, r.pairwise_f1, r.majority_accuracy
    );
    assert!(r.pairwise_f1 >= f1, "{name}: F1 {:.3} below {f1}", r.pairwise_f1);
    assert!(
        r.majority_accuracy >= accuracy,
        "{name}: accuracy {:.3} below {accuracy}",
        r.majority_accuracy
    );
}

/// Words only keep a running conversation in its topic (`stay` is 0: overlapping words cannot tell
/// topics apart), so the scores stay low; what is held is that nothing gets worse.
#[tokio::test]
async fn routing_by_words_does_not_get_worse() {
    let (distinct, close) = routed(None).await;
    assert_eq!((distinct.messages, distinct.true_topics_per_user), (60, 3));
    assert_eq!((close.messages, close.true_topics_per_user), (120, 6));
    holds("words, distinct topics", &distinct, 0.42, 0.32);
    holds("words, close topics", &close, 0.22, 0.16);
}

#[tokio::test]
async fn routing_with_the_test_embedder_does_not_get_worse() {
    let e = HashEmbedder::new(Mode::Test).unwrap();
    let (distinct, close) = routed(Some(&e)).await;
    holds("test embedder, distinct topics", &distinct, 0.39, 0.39);
    holds("test embedder, close topics", &close, 0.22, 0.18);
}
