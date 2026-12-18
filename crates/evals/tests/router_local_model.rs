//! The topic router with the model a server uses by default (Multilingual E5 small). It downloads
//! about 135 MB and needs ONNX Runtime, so it runs only when asked:
//!
//! ```sh
//! ORT_DYLIB_PATH=/path/to/libonnxruntime.so BRAGNAN_TEST_MODELS_DIR=/somewhere/kept \
//!   cargo test -p bragnan-evals --features local-embeddings --test router_local_model -- --ignored --nocapture
//! ```

#![cfg(feature = "local-embeddings")]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use bragnan_evals::corpus::Spec;
use bragnan_evals::{Options, evaluate};
use bragnan_memory::embed::LocalEmbedder;
use bragnan_memory::local_models::{Catalog, DEFAULT_MODEL, Store, engine};
use bragnan_net::Policy;

fn admin_url() -> String {
    std::env::var("TEST_DATABASE_URL")
        .or_else(|_| std::env::var("DATABASE_URL"))
        .expect("TEST_DATABASE_URL or DATABASE_URL (run `make up`)")
}

#[tokio::test]
#[ignore = "downloads a real model (about 135 MB) and needs ONNX Runtime"]
async fn the_default_model_tells_close_topics_apart() {
    engine().expect("ONNX Runtime loads (ORT_DYLIB_PATH)");
    let dir = std::env::var("BRAGNAN_TEST_MODELS_DIR").map_or_else(
        |_| std::env::temp_dir().join(format!("bragnan-models-{}", std::process::id())),
        Into::into,
    );
    let catalog = Catalog::builtin();
    let m = catalog.get(DEFAULT_MODEL).expect("in the catalog").clone();
    let store = Store::new(dir, catalog);
    store
        .install(DEFAULT_MODEL, Policy::PublicOnly)
        .await
        .expect("installed");
    let model = LocalEmbedder::load(&store.path(DEFAULT_MODEL), DEFAULT_MODEL, &m.version).expect("loads");
    let report = evaluate(
        &admin_url(),
        Some(&model),
        false,
        Options {
            spec: Spec {
                seed: 7,
                users: 5,
                facts_per_user: 4,
                noise_per_user: 4,
                ..Spec::default()
            },
            calibrate: false,
        },
    )
    .await
    .unwrap();
    // Measured at 0.528 / 0.717 and 0.299 / 0.417 (seed 7). ONNX Runtime may round differently on
    // another processor, so the floors leave a few points: what they catch is a real regression.
    for (name, r, f1, accuracy) in [
        ("distinct topics", &report.router, 0.48, 0.67),
        ("close topics", &report.router_close, 0.26, 0.37),
    ] {
        println!(
            "{name}: {} messages, {} topics, {} created, precision {:.3}, recall {:.3}, F1 {:.3}, accuracy {:.3}",
            r.messages,
            r.true_topics_per_user,
            r.contexts_created,
            r.pairwise_precision,
            r.pairwise_recall,
            r.pairwise_f1,
            r.majority_accuracy
        );
        assert!(r.pairwise_f1 >= f1, "{name}: F1 {:.3} below {f1}", r.pairwise_f1);
        assert!(
            r.majority_accuracy >= accuracy,
            "{name}: accuracy {:.3} below {accuracy}",
            r.majority_accuracy
        );
    }
}
