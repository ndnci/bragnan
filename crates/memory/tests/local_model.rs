//! A real model of the catalog, on this machine. It downloads about 135 MB and needs ONNX
//! Runtime, so it runs only when asked:
//!
//! ```sh
//! ORT_DYLIB_PATH=/path/to/libonnxruntime.so \
//!   cargo test -p bragnan-memory --features local-embeddings --test local_model -- --ignored --nocapture
//! ```
//!
//! `BRAGNAN_TEST_MODEL` picks another model of the catalog, `BRAGNAN_TEST_MODELS_DIR` keeps the
//! files between two runs.
// Sample text in other languages, on purpose. cspell:ignore Quand prochain rendez dentiste vous

#![cfg(feature = "local-embeddings")]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::time::Instant;

use bragnan_memory::embed::{EmbedKind, Embedder, LocalEmbedder, cosine};
use bragnan_memory::local_models::{Catalog, DEFAULT_MODEL, Store, engine};
use bragnan_net::Policy;

const BATCHES: usize = 6;

/// Resident memory of this process, now and at its highest (MB).
fn memory() -> (u64, u64) {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let of = |key: &str| {
        status
            .lines()
            .find_map(|l| {
                l.strip_prefix(key)?
                    .trim()
                    .strip_suffix(" kB")?
                    .parse::<u64>()
                    .ok()
            })
            .unwrap_or(0)
            / 1024
    };
    (of("VmRSS:"), of("VmHWM:"))
}

#[tokio::test]
#[ignore = "downloads a real model (about 135 MB) and needs ONNX Runtime"]
async fn a_model_of_the_catalog_finds_by_meaning() {
    engine().expect("ONNX Runtime loads (ORT_DYLIB_PATH)");
    let id = std::env::var("BRAGNAN_TEST_MODEL").unwrap_or_else(|_| DEFAULT_MODEL.into());
    let dir = std::env::var("BRAGNAN_TEST_MODELS_DIR").map_or_else(
        |_| std::env::temp_dir().join(format!("bragnan-models-{}", std::process::id())),
        Into::into,
    );
    let catalog = Catalog::builtin();
    let m = catalog.get(&id).expect("a model of the catalog").clone();
    let store = Store::new(dir.clone(), catalog);
    let t = Instant::now();
    store.install(&id, Policy::PublicOnly).await.expect("installed");
    println!("installed in {:.1} s", t.elapsed().as_secs_f32());

    let (before, _) = memory();
    let t = Instant::now();
    let model = LocalEmbedder::load(&store.path(&id), &id, &m.version).expect("loads");
    println!("loaded in {:.1} s: {:?} MB", t.elapsed().as_secs_f32(), memory());
    assert_eq!(model.dim(), m.dimensions as usize);
    assert_eq!(model.model(), format!("local:{id}@{}", m.version));

    // A question without a word in common with its answer, in two languages when the model can.
    let passages = [
        "The dentist expects Ada on Thursday at 3 pm.",
        "The boiler was repaired last winter by a local company.",
        "Grandmother's recipe needs three eggs and a spoon of honey.",
    ];
    let stored = model
        .embed(passages.map(String::from).to_vec(), EmbedKind::Passage)
        .await
        .unwrap();
    let mut questions = vec!["When do I have my next tooth check-up?"];
    if m.languages.iter().any(|l| l == "multi") {
        questions.push("Quand est mon prochain rendez-vous chez le dentiste ?");
    }
    for q in questions {
        let v = model.embed(vec![q.into()], EmbedKind::Query).await.unwrap();
        let scores: Vec<f32> = stored.iter().map(|p| cosine(&v[0], p)).collect();
        println!("{q} {scores:.3?}");
        assert!(scores[0] > scores[1] && scores[0] > scores[2], "{q}: {scores:?}");
    }

    println!("after questions: {:?} MB", memory());

    // Full batches of long passages: the most memory indexing takes.
    let long = "A long passage about the garden, the house and the people who live there. ".repeat(60);
    let t = Instant::now();
    for _ in 0..BATCHES {
        model
            .embed(vec![long.clone(); model.max_batch()], EmbedKind::Passage)
            .await
            .unwrap();
    }
    println!(
        "{} long passages in {:.1} s",
        BATCHES * model.max_batch(),
        t.elapsed().as_secs_f32()
    );

    // Everything in one call, as the tools of the assistant once were: it took the worker's 2 GB, and
    // the worker with it. One long text is enough for all the others to take as much room.
    let mut many = vec!["Lists the tasks, open ones by default, filtered by words or date.".to_owned(); 120];
    many[0] = long;
    let t = Instant::now();
    assert_eq!(model.embed(many, EmbedKind::Passage).await.unwrap().len(), 120);
    println!("120 texts in one call in {:.1} s", t.elapsed().as_secs_f32());

    let (now, peak) = memory();
    println!("memory: {before} MB before, {now} MB now, {peak} MB at most");
    // What the catalog announces, with room for the test itself and for another processor.
    assert!(
        peak < m.memory_mb * 3 / 2,
        "{peak} MB, {} MB announced",
        m.memory_mb
    );
    if std::env::var("BRAGNAN_TEST_MODELS_DIR").is_err() {
        std::fs::remove_dir_all(dir).unwrap();
    }
}
