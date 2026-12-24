//! The limits of the sandbox, brought by the client to a controller (ADR-0133). No container engine is needed.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use bragnan_core::redact::Secret;
use bragnan_core::sandbox_limits::Values;
use bragnan_sandbox::client::SandboxClient;
use bragnan_sandbox::docker::Docker;
use bragnan_sandbox::fit::Machine;
use bragnan_sandbox::limits::{Decided, Report, Source, State};
use bragnan_sandbox::server::{Controller, router};
use bragnan_sandbox::testing::{TOKEN, without_an_engine};
use zeroize::Zeroizing;

const USUAL: Machine = Machine {
    memory_mb: 7864,
    cpus: 4.0,
};

async fn serve(app: axum::Router) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    url
}

/// A controller whose environment sets `env`, and its address.
async fn controller(env: &'static [(&str, &str)]) -> (Arc<Controller>, String) {
    let decided = Decided::read(USUAL, |name| {
        env.iter().find(|(k, _)| *k == name).map(|(_, v)| (*v).to_owned())
    })
    .unwrap();
    let c = Controller::new(
        Docker::new("/nowhere/docker.sock"),
        without_an_engine(),
        Zeroizing::new(TOKEN.into()),
        1,
        1,
    )
    .limited(decided);
    let c = Arc::new(c);
    let url = serve(router(c.clone())).await;
    (c, url)
}

fn client(url: &str, limits: &[(&str, f64)]) -> SandboxClient {
    let limits: Values = limits.iter().map(|(k, v)| ((*k).to_owned(), *v)).collect();
    SandboxClient::new(url, Secret::new(TOKEN.into()))
        .unwrap()
        .with_limits(limits)
}

fn of(report: &Report, key: &str) -> State {
    report.limits.iter().find(|l| l.key == key).unwrap().clone()
}

#[tokio::test]
async fn what_is_set_in_the_app_applies_at_once_and_goes_when_it_is_left_empty() {
    let (c, url) = controller(&[("BRAGNAN_SANDBOX_PIDS", "300")]).await;
    let set = client(
        &url,
        &[("runs", 5.0), ("run_memory_mb", 1024.0), ("run_pids", 64.0)],
    );
    assert_eq!(set.limits().await.unwrap().unwrap().limits.len(), 14);
    let report = set.bring_limits().await.unwrap().unwrap();
    assert_eq!((report.memory_mb, report.cpus), (7864, 4.0));
    assert_eq!(
        (of(&report, "runs").value, of(&report, "runs").source),
        (5.0, Source::App)
    );
    // Whoever runs the server set this one: the app cannot change it.
    assert_eq!(
        (of(&report, "run_pids").value, of(&report, "run_pids").source),
        (300.0, Source::Environment)
    );
    assert_eq!(c.settings().memory_bytes, 1024 << 20);
    assert_eq!(c.settings().pids, 300);
    assert_eq!(c.slots.count(), 5);
    // Doing it again changes nothing.
    assert_eq!(set.bring_limits().await.unwrap().unwrap(), report);

    let report = client(&url, &[]).bring_limits().await.unwrap().unwrap();
    assert_eq!(
        (of(&report, "runs").value, of(&report, "runs").source),
        (2.0, Source::Auto)
    );
    assert_eq!(c.settings().memory_bytes, 512 << 20);
    assert_eq!(c.slots.count(), 2);
}

#[tokio::test]
async fn one_limit_out_of_range_changes_none() {
    let (c, url) = controller(&[]).await;
    let wrong = client(&url, &[("runs", 1000.0), ("run_memory_mb", 1024.0)]);
    assert!(wrong.bring_limits().await.is_err());
    assert_eq!(c.slots.count(), 2);
    assert_eq!(c.settings().memory_bytes, 512 << 20);
}

#[tokio::test]
async fn only_bragnan_reads_and_sets_them() {
    let (c, url) = controller(&[]).await;
    let other = SandboxClient::new(&url, Secret::new("another-token-that-is-long-enough-here".into()))
        .unwrap()
        .with_limits([("runs".to_owned(), 9.0)].into());
    assert!(other.limits().await.is_err());
    assert!(other.bring_limits().await.is_err());
    assert_eq!(c.slots.count(), 2);
}

#[tokio::test]
async fn a_controller_of_an_earlier_version_has_none() {
    let url = serve(axum::Router::new()).await;
    assert!(client(&url, &[]).limits().await.unwrap().is_none());
    assert!(
        client(&url, &[("runs", 3.0)])
            .bring_limits()
            .await
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn a_full_sandbox_says_how_many_places_there_are_and_could_be() {
    use bragnan_core::blocks::{Blocked, Kind};
    let (c, url) = controller(&[]).await;
    let one = client(&url, &[("runs", 1.0)]);
    one.bring_limits().await.unwrap();
    let _taken = c.slots.semaphore().clone().acquire_owned().await.unwrap();
    let program: bragnan_sandbox::RunRequest =
        serde_json::from_value(serde_json::json!({ "language": "python", "code": "1" })).unwrap();
    let (told, mut heard) = tokio::sync::mpsc::unbounded_channel();
    let e = bragnan_sandbox::waiting::listened(told, one.run(&program))
        .await
        .unwrap_err();
    let full = Blocked::new(Kind::SandboxPrograms).at(1, 1).could_take(2);
    assert_eq!(e.blocked.as_deref(), Some(&full));
    // Told while it waited, not only at the end.
    assert_eq!(heard.recv().await, Some(Some(full)));
}
