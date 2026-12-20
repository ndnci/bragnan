#![allow(clippy::unwrap_used, clippy::expect_used, clippy::print_stdout)]
//! The client against a real LocalAI, by hand and only in the dev VM (ADR-0037): it downloads the
//! smallest model that answers (about 150 MB) and its engine. Never in `make test` nor in the CI.
//!
//! In the VM, start the `models` service of deploy/compose/compose.yml, reach it from here through
//! a tunnel, then:
//!
//!   LOCALAI_TEST_URL=http://127.0.0.1:18200 LOCALAI_TEST_TOKEN=… \
//!     cargo test -p bragnan-local-models --test live -- --ignored --nocapture

use std::time::Duration;

use bragnan_core::redact::Secret;
use bragnan_local_models::client::{LocalAi, LocalAiError, Progress, hub_address};
use bragnan_local_models::settings::{ModelSettings, ServiceSettings};
use uuid::Uuid;

const MODEL: &str = "lfm2.5-230m";

async fn follow(ai: &LocalAi, job: Uuid) -> Progress {
    let mut last = String::new();
    for _ in 0..600 {
        match ai.progress(job).await.unwrap() {
            p @ Progress::Working { .. } => {
                let now = format!("{p:?}");
                if now != last {
                    println!("{now}");
                    last = now;
                }
            }
            done => return done,
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    panic!("still working after ten minutes");
}

#[tokio::test]
#[ignore = "needs a real LocalAI, in the dev VM"]
async fn a_small_model_is_installed_set_and_removed() {
    let url = std::env::var("LOCALAI_TEST_URL").expect("LOCALAI_TEST_URL");
    let token = std::env::var("LOCALAI_TEST_TOKEN").expect("LOCALAI_TEST_TOKEN");
    let ai = LocalAi::new(&url, Secret::new(token)).unwrap();
    let other = LocalAi::new(&url, Secret::new("another-token-of-32-characters-00".into())).unwrap();
    assert_eq!(other.machine(None).await.unwrap_err(), LocalAiError::Token);

    let machine = ai.machine(None).await.unwrap();
    println!("{machine:?}");
    assert!(machine.memory_mb > 1000 && machine.cores > 0 && machine.disk_free_mb.unwrap() > 1000);

    // An import by its address starts, then stops when it is asked to.
    let job = ai
        .import(&hub_address("LiquidAI/LFM2.5-230M-GGUF").unwrap())
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_secs(3)).await;
    println!("import: {:?}", ai.progress(job).await);
    println!("cancel: {:?}", ai.cancel(job).await);
    tokio::time::sleep(Duration::from_secs(3)).await;
    println!("after the cancel: {:?}", ai.progress(job).await);

    let job = ai.install(MODEL).await.unwrap();
    assert_eq!(follow(&ai, job).await, Progress::Done);
    let installed = ai.installed().await.unwrap();
    println!("{installed:?}");
    let model = installed.iter().find(|m| m.name == MODEL).unwrap();
    // The build the catalog announces, not another one of the same model.
    let announced = bragnan_local_models::model(MODEL).unwrap().size;
    assert!(
        model.size.abs_diff(announced) < announced / 10,
        "{} for {announced}",
        model.size
    );
    let abilities = ai.abilities().await.unwrap();
    println!("{abilities:?}");
    let can = abilities.iter().find(|a| a.id == MODEL).unwrap();
    assert!(can.can.iter().any(|c| c == "chat"), "{can:?}");

    // The entry comes with a context of 128,000 tokens; LocalAI then fits one to this machine.
    assert_eq!(ai.model_settings(MODEL).await.unwrap().context, Some(128_000));
    ai.fit_context(MODEL).await.unwrap();
    assert_eq!(ai.model_settings(MODEL).await.unwrap(), ModelSettings::default());
    println!("fitted: {:?}", ai.abilities().await.unwrap());

    // Settings are kept, go back to what LocalAI works out, and leave the abilities as they are.
    let set = ModelSettings {
        context: Some(2048),
        gpu_layers: Some(0),
        threads: Some(2),
        parallel: Some(2),
    };
    ai.set_model_settings(MODEL, &set).await.unwrap();
    assert_eq!(ai.model_settings(MODEL).await.unwrap(), set);
    let after = ai.abilities().await.unwrap();
    let now = after.iter().find(|a| a.id == MODEL).unwrap();
    assert_eq!(now.can, can.can);
    assert_eq!(now.context, Some(2048));
    ai.set_model_settings(MODEL, &ModelSettings::default())
        .await
        .unwrap();
    assert_eq!(
        ai.model_settings(MODEL).await.unwrap().context,
        ModelSettings::default().context
    );

    let service = ServiceSettings {
        loaded: 2,
        idle_minutes: 20,
        memory_percent: 80,
    };
    ai.set_service_settings(&service).await.unwrap();
    assert_eq!(ai.service_settings().await.unwrap(), service);
    ai.set_service_settings(&ServiceSettings::default())
        .await
        .unwrap();

    if std::env::var("LOCALAI_TEST_KEEP").is_err() {
        let job = ai.remove(MODEL).await.unwrap();
        assert_eq!(follow(&ai, job).await, Progress::Done);
        assert!(ai.installed().await.unwrap().iter().all(|m| m.name != MODEL));
    }
}
