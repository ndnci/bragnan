//! The incident of ADR-0127, replayed against an engine that exists only in the test: gVisor is
//! installed and refuses every container, and each refusal leaves a process on the server. The
//! number of containers asked for must stay small whatever people and jobs ask, for however long, and
//! the sandbox must end off, with the engine's own words.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::time::Duration;

use bragnan_core::error::ErrorKind;
use bragnan_sandbox::client::{Health, SandboxClient};
use bragnan_sandbox::docker::{Docker, DockerError};
use bragnan_sandbox::gate::{Pace, Trouble};
use bragnan_sandbox::session::SessionRequest;
use bragnan_sandbox::testing::{FakeEngine, NEVER_ANSWERS, REFUSAL, controller_of};
use bragnan_sandbox::workshop::OpenRequest;
use bragnan_sandbox::{Language, RunRequest};

const PACE: Pace = Pace {
    again: [Duration::from_millis(300), Duration::from_millis(600)],
    look: Duration::from_millis(100),
};
/// No second try while the test runs.
const SLOW: Pace = Pace {
    again: [Duration::from_secs(3600); 2],
    look: Duration::from_millis(100),
};

fn program() -> RunRequest {
    RunRequest {
        language: Language::Bash,
        code: "true".into(),
        files: Vec::new(),
        timeout_secs: Some(5),
        network: false,
        allow: None,
        out: None,
    }
}

fn session(command: &str) -> SessionRequest {
    serde_json::from_value(serde_json::json!({ "command": [command] })).unwrap()
}

fn workshop() -> OpenRequest {
    serde_json::from_value(serde_json::json!({})).unwrap()
}

/// Everything that asks the sandbox for a container, many times over, all at once.
async fn everybody_asks(c: &SandboxClient) {
    let asks = (0..15).map(|_| {
        let c = c.clone();
        tokio::spawn(async move {
            let id = uuid::Uuid::now_v7();
            let e = c.run(&program()).await.unwrap_err();
            assert_eq!(e.kind, ErrorKind::Unavailable);
            assert!(e.message.contains("do not try again"), "{}", e.message);
            assert!(c.open_session(&session("mcp-server")).await.is_err());
            assert!(c.open_workshop(id, &workshop()).await.is_err());
            assert!(c.workshop_usage(id).await.is_err());
            assert!(c.kits().await.is_err());
        })
    });
    for a in asks.collect::<Vec<_>>() {
        a.await.unwrap();
    }
}

async fn until(c: &SandboxClient, what: impl Fn(&Health) -> bool) -> Health {
    for _ in 0..200 {
        let h = c.health().await.unwrap();
        if what(&h) {
            return h;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("the sandbox did not get there: {:?}", c.health().await);
}

#[tokio::test]
async fn an_engine_that_starts_nothing_is_asked_a_few_times_then_no_more() {
    let engine = FakeEngine::new(true).await;
    let c = controller_of(&engine, PACE).await;

    let e = c.run(&program()).await.unwrap_err();
    assert_eq!(e.kind, ErrorKind::Unavailable);
    // Asked for at every moment of the tries that follow, and after the last.
    let h = loop {
        everybody_asks(&c).await;
        let h = c.health().await.unwrap();
        if h.off.as_ref().is_some_and(|o| o.next_try.is_none()) {
            break h;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    };
    // The program somebody asked for, then an empty one three times.
    let (created, started, left) = engine.counts();
    assert_eq!((started, left), (4, 4));
    // Besides them, each look at what was left behind, which gVisor does not start.
    assert_eq!(created, 7);
    assert_eq!(engine.kept(), 0);

    // It is off, and says why in the engine's words, and what is left on the server.
    assert_eq!(h.starts, Some(false));
    let off = h.off.unwrap();
    assert_eq!(off.trouble, Trouble::Refused);
    assert_eq!(off.why, REFUSAL);
    assert_eq!(off.left_running, Some(4));

    // Hours later, still nothing.
    for _ in 0..5 {
        everybody_asks(&c).await;
        tokio::time::sleep(PACE.look).await;
    }
    assert_eq!(engine.counts(), (7, 4, 4));
}

#[tokio::test]
async fn requests_that_arrive_together_cost_no_more_than_the_places_there_are() {
    let engine = FakeEngine::new(true).await;
    let c = controller_of(&engine, SLOW).await;
    everybody_asks(&c).await;
    everybody_asks(&c).await;
    let (_, started, _) = engine.counts();
    // Two programs, and the workshops and keepers already on their way when the first was refused.
    assert!(started <= 20, "{started}");
    let before = engine.counts();
    everybody_asks(&c).await;
    assert_eq!(engine.counts(), before);
}

#[tokio::test]
async fn it_comes_back_when_something_changes() {
    let engine = FakeEngine::new(true).await;
    let c = controller_of(&engine, SLOW).await;
    assert!(c.run(&program()).await.is_err());
    until(&c, |h| h.off.is_some()).await;

    // An administrator asks, and nothing changed: the answer says so, for one container.
    let before = engine.counts().1;
    let r = c.recheck().await.unwrap();
    assert!(!r.starts);
    assert_eq!(r.off.unwrap().why, REFUSAL);
    assert_eq!(engine.counts().1, before + 1);

    // gVisor is repaired: nothing is tried by itself until the engine is another one.
    engine.refuse(false);
    tokio::time::sleep(PACE.look * 4).await;
    assert_eq!(engine.counts().1, before + 1);
    engine.upgrade();
    let h = until(&c, |h| h.starts == Some(true)).await;
    assert!(h.off.is_none());

    // The same, with an administrator who asks.
    engine.refuse(true);
    assert!(c.run(&program()).await.is_err());
    until(&c, |h| h.off.is_some()).await;
    engine.refuse(false);
    assert!(c.recheck().await.unwrap().starts);
}

#[tokio::test]
async fn a_command_that_does_not_exist_turns_nothing_off() {
    let engine = FakeEngine::new(false).await;
    engine.refuse_command("no-such-server");
    let c = controller_of(&engine, SLOW).await;
    assert!(c.open_session(&session("no-such-server")).await.is_err());
    let h = until(&c, |h| h.starts.is_some()).await;
    assert_eq!((h.starts, h.off), (Some(true), None));
    assert!(c.open_session(&session("another")).await.is_ok());
}

/// Whoever waits for a program and leaves (a request stopped, a training stopped) can close it at
/// once: what is left of the wait does not hold it.
#[tokio::test]
async fn a_program_nobody_waits_for_any_more_closes_at_once() {
    let engine = FakeEngine::new(false).await;
    let c = controller_of(&engine, SLOW).await;
    let s = c.open_session(&session(NEVER_ANSWERS)).await.unwrap();
    let ask = serde_json::json!({ "jsonrpc": "2.0", "id": 1, "method": "run" });
    let left = tokio::time::timeout(
        Duration::from_millis(300),
        s.exchange(&ask, Some(1), Duration::from_secs(60)),
    );
    assert!(left.await.is_err(), "the program answered");
    assert_eq!(engine.kept(), 1);
    tokio::time::timeout(Duration::from_secs(5), s.close())
        .await
        .expect("the program closes");
    assert_eq!(engine.kept(), 0);
}

/// An overloaded engine creates the container and answers too late: nobody has its ID, and it is
/// removed all the same.
#[tokio::test]
async fn a_container_created_too_late_is_removed() {
    let engine = FakeEngine::new(false).await;
    engine.answer_after(Duration::from_millis(400));
    let docker = Docker::new(&engine.socket).answering_within(Duration::from_millis(100));
    let e = docker
        .create("late", &serde_json::json!({ "Image": "bragnan/fake:1" }))
        .await
        .unwrap_err();
    assert!(matches!(e, DockerError::Timeout), "{e}");
    assert_eq!(engine.kept(), 1);
    for _ in 0..100 {
        if engine.kept() == 0 {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("the container is still there");
}
