//! The sandbox on other machines (ADR-0209): what goes between them, which one a program goes to, and what happens
//! when one is full, off or somebody else.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::time::Duration;

use bragnan_core::error::ErrorKind;
use bragnan_core::redact::Secret;
use bragnan_core::sandbox_machines::Machine;
use bragnan_net::way_out::Written;
use bragnan_sandbox::client::SandboxClient;
use bragnan_sandbox::images::ImageState;
use bragnan_sandbox::machine::Identity;
use bragnan_sandbox::session::SessionRequest;
use bragnan_sandbox::testing::{Elsewhere, StandIn, elsewhere, stand_in};
use bragnan_sandbox::{Language, RunRequest};
use serde_json::json;

fn program(out: Option<Written>) -> RunRequest {
    RunRequest {
        language: Language::Python,
        code: "print(1)".into(),
        files: vec![],
        timeout_secs: None,
        network: out.is_some(),
        allow: None,
        out,
    }
}

fn a_browser() -> SessionRequest {
    serde_json::from_value(json!({ "command": [], "browser": true })).unwrap()
}

/// This server's sandbox with two other machines.
async fn three() -> (StandIn, Elsewhere, Elsewhere, SandboxClient) {
    let here = stand_in(ImageState::Ready).await;
    let (one, two) = (
        elsewhere("One", ImageState::Ready).await,
        elsewhere("Two", ImageState::Ready).await,
    );
    let others = [&one, &two].map(|m| SandboxClient::on(&m.machine).unwrap());
    let client = here.client.clone().with_others(others.into());
    (here, one, two, client)
}

async fn ran_on(client: &SandboxClient) -> String {
    client.run(&program(None)).await.unwrap().stdout
}

#[tokio::test]
async fn only_the_certificate_and_the_token_of_the_code_are_taken() {
    let m = elsewhere("One", ImageState::Ready).await.machine;
    let client = SandboxClient::on(&m).unwrap();
    assert_eq!(client.health().await.unwrap().isolation, "gvisor");

    // Another machine at the same address, whoever vouches for it.
    let dir = std::env::temp_dir().join(format!("bragnan-machine-{}", uuid::Uuid::new_v4()));
    let other = Identity::make(&dir, "127.0.0.1").unwrap();
    std::fs::remove_dir_all(dir).unwrap();
    let impostor = Machine::new("One", &m.url, m.token.clone(), other.certificate).unwrap();
    let e = SandboxClient::on(&impostor).unwrap().health().await.unwrap_err();
    assert_eq!(e.kind, ErrorKind::Unavailable);

    // Another token: even its health is not said.
    let stranger = Machine::new("One", &m.url, Secret::new("x".repeat(43)), m.certificate.clone()).unwrap();
    let e = SandboxClient::on(&stranger).unwrap().health().await.unwrap_err();
    assert_eq!(e.kind, ErrorKind::Unauthenticated);

    // In clear, nothing answers.
    let clear = m.url.replace("https://", "http://");
    let client = SandboxClient::new(&clear, m.token).unwrap();
    assert!(client.health().await.is_err());
}

#[tokio::test]
async fn programs_go_to_the_other_machines_first_and_come_back_here_when_none_takes_them() {
    let (_here, one, two, client) = three().await;
    assert_eq!(ran_on(&client).await, "One");
    assert!(two.asked().is_empty());
    // Full: the following one.
    one.refuse(429);
    assert_eq!(ran_on(&client).await, "Two");
    // Off, or without its engine: not asked again at once.
    two.refuse(503);
    assert_eq!(ran_on(&client).await, "here");
    one.asked();
    two.asked();
    assert_eq!(ran_on(&client).await, "here");
    assert_eq!(one.asked(), ["run"]);
    assert!(two.asked().is_empty());
    // Somebody looks at it, and it is well: it is used again.
    one.refuse(200);
    assert_eq!(ran_on(&client).await, "One");
    one.stop();
    two.refuse(200);
    client.others()[1].health().await.unwrap();
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(ran_on(&client).await, "Two");
}

#[tokio::test]
async fn a_program_that_may_have_started_is_never_run_a_second_time() {
    let (_here, one, two, client) = three().await;
    one.refuse(502);
    client.run(&program(None)).await.unwrap_err();
    assert_eq!(one.asked(), ["run"]);
    assert!(two.asked().is_empty());
}

#[tokio::test]
async fn a_browser_is_found_again_on_its_machine_by_its_id_alone() {
    let (_here, one, two, client) = three().await;
    one.refuse(429);
    let opened = client.open_session(&a_browser()).await.unwrap();
    let id = opened.id().to_owned();
    assert!(id.starts_with(&two.machine.mark()) && id.len() == 40, "{id}");
    // Another process, which only has the ID.
    let others = [&one, &two].map(|m| SandboxClient::on(&m.machine).unwrap());
    let elsewhere = SandboxClient::new("http://127.0.0.1:9", Secret::new("t".repeat(40)))
        .unwrap()
        .with_others(others.into());
    let again = elsewhere.session(&id).unwrap();
    assert_eq!(again.id(), id);
    let reply = again
        .exchange(&json!({}), Some(1), Duration::from_secs(1))
        .await
        .unwrap();
    assert_eq!(reply.reply.unwrap()["from"], "Two");
    // Its machine is removed: the session is gone, and is asked of nobody else.
    let one_left = SandboxClient::on(&one.machine).unwrap();
    assert!(one_left.session(&id).is_none());
}

#[tokio::test]
async fn a_machine_without_the_browser_opens_no_page() {
    let here = stand_in(ImageState::Ready).await;
    let one = elsewhere("One", ImageState::Downloading).await;
    let client = here
        .client
        .clone()
        .with_others(vec![SandboxClient::on(&one.machine).unwrap()]);
    // The stand-in here opens none: only who was asked matters.
    assert!(client.open_session(&a_browser()).await.is_err());
    assert!(one.asked().is_empty());
    assert_eq!(ran_on(&client).await, "One");
}

#[tokio::test]
async fn a_tunnel_of_the_instance_is_only_used_from_its_server() {
    let tunnel = || -> Written {
        serde_json::from_value(json!({ "socks5": true, "host": "tunnel", "port": 1080, "internal": true }))
            .unwrap()
    };
    let (_here, one, two, client) = three().await;
    assert_eq!(client.run(&program(Some(tunnel()))).await.unwrap().stdout, "here");
    assert!(one.asked().is_empty() && two.asked().is_empty());
    // Without a sandbox of its own, the instance says it rather than going another way.
    let only = SandboxClient::on(&one.machine).unwrap();
    let e = only.run(&program(Some(tunnel()))).await.unwrap_err();
    assert_eq!(e.kind, ErrorKind::Validation);
    assert!(one.asked().is_empty());
}
