#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Asking for a feature of the sandbox that is off (ADR-0091): an administrator's approval turns it on
//! and the same request goes on with its tools, anyone else's sends the administrators a request, and
//! nothing turns on without an administrator, whatever the model asks.

mod common;

use bragnan_agent::approvals::{self, Approval, Remember};
use bragnan_agent::executor::execute;
use bragnan_agent::feature_requests::{self as requests, Feature, Here, Setup};
use bragnan_agent::runs::RunJob;
use bragnan_agent::sandbox_features::{self as features, Features};
use bragnan_agent::tools::features::REQUEST;
use bragnan_agent::tools::{Registry, Risk};
use bragnan_core::config::Mode;
use bragnan_core::error::ErrorKind;
use bragnan_db::{Db, Scope, sqlx, testing::fresh_db};
use bragnan_sandbox::client::SandboxClient;
use bragnan_sandbox::images::ImageState;
use bragnan_sandbox::testing::stand_in;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use common::{env, run_job, seed};

const ASK: &str =
    r#"Look online [[tool:request_feature {"feature":"internet","reason":"To read the timetable"}]]"#;

fn registry(client: Option<&SandboxClient>) -> Registry {
    Registry::builtin()
        .with_sandbox(client.cloned())
        .with_feature_requests()
}

/// What the cards under the answer propose.
async fn cards(db: &Db, job: &RunJob) -> Vec<String> {
    sqlx::query_scalar("SELECT kind || ' ' || target FROM proposals WHERE run_id = $1")
        .bind(job.run_id)
        .fetch_all(db.system())
        .await
        .unwrap()
}

async fn people(db: &Db) -> (Scope, Scope) {
    let tenant = Uuid::now_v7();
    (
        seed(db, tenant, "admin@example.test", true).await,
        seed(db, tenant, "ada@example.test", false).await,
    )
}

async fn run(db: &Db, tools: &Registry, job: &RunJob) {
    let models = bragnan_agent::memory::Embedders::new(
        env(),
        Mode::Test,
        std::env::temp_dir().join("bragnan-no-models"),
    );
    let cancel = CancellationToken::new();
    execute(db, &env(), Mode::Test, tools, &models, job, &cancel)
        .await
        .unwrap();
}

/// The tools the request called, with how each ended.
async fn steps(db: &Db, job: &RunJob) -> Vec<(String, String)> {
    sqlx::query_as(
        "SELECT tool, status::text FROM run_steps WHERE run_id = $1 AND kind = 'tool' ORDER BY created_at",
    )
    .bind(job.run_id)
    .fetch_all(db.system())
    .await
    .unwrap()
}

async fn pending(db: &Db, scope: Scope) -> Option<Approval> {
    let mut tx = db.scoped(scope).await.unwrap();
    approvals::list_pending(&mut tx).await.unwrap().pop()
}

async fn on(db: &Db, scope: Scope) -> Features {
    features::read(db, scope, Features::default()).await.unwrap()
}

async fn open_requests(db: &Db, scope: Scope) -> Vec<requests::Request> {
    let mut tx = db.scoped(scope).await.unwrap();
    requests::pending(&mut tx).await.unwrap()
}

async fn told(db: &Db, scope: Scope, kind: &str) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM notifications WHERE user_id = $1 AND kind = $2")
        .bind(scope.user_id)
        .bind(kind)
        .fetch_one(db.system())
        .await
        .unwrap()
}

#[tokio::test]
async fn an_administrator_approves_and_the_request_goes_on_with_the_new_tools() {
    let db = fresh_db().await;
    let (admin, ada) = people(&db).await;
    let sandbox = stand_in(ImageState::Ready).await;
    let tools = registry(Some(&sandbox.client));
    // Ada is waiting for the same feature.
    assert!(requests::ask(&db, ada, Feature::Internet, "").await.unwrap());

    let ask = format!(r#"{ASK} [[tool:run_code_online {{"language":"python","code":"print(1)"}}]]"#);
    let job = run_job(&db, admin, &ask).await;
    run(&db, &tools, &job).await;
    // Asked, and off until the answer; the answer cannot be remembered.
    let a = pending(&db, admin).await.unwrap();
    assert_eq!(
        (a.tool.as_str(), a.risk.as_str()),
        (REQUEST, Risk::Critical.as_str())
    );
    // In words: what it is for, then what approving does. No code word, no JSON.
    assert_eq!(
        a.summary,
        "Your assistant’s reason: “To read the timetable”\n\nInternet access for programs: if you \
         approve, it is turned on for everyone on this Bragnan. You can turn it off at any time in \
         Administration, Instance."
    );
    assert!(!on(&db, admin).await.internet);
    let def = tools.get(REQUEST).unwrap().def();
    assert!(
        approvals::decide(&db, admin, a.id, true, Remember::Always, Some(def))
            .await
            .is_err()
    );
    approvals::decide(&db, admin, a.id, true, Remember::Once, Some(def))
        .await
        .unwrap();

    run(&db, &tools, &job).await;
    let now = on(&db, admin).await;
    assert!(now.internet && !now.browser && !now.workshop && !now.app_builds);
    // The same request was given the new tool and called it: it now waits for its own approval.
    let tools_called: Vec<String> = steps(&db, &job).await.into_iter().map(|(t, _)| t).collect();
    assert_eq!(tools_called, [REQUEST, "run_code_online"]);
    assert_eq!(pending(&db, admin).await.unwrap().tool, "run_code_online");
    // Ada's request is answered too.
    assert!(open_requests(&db, admin).await.is_empty());
    assert_eq!(told(&db, ada, "instance.feature_settled").await, 1);
}

#[tokio::test]
async fn anyone_else_sends_the_administrators_a_request() {
    let db = fresh_db().await;
    let (admin, ada) = people(&db).await;
    let bob = seed(&db, ada.tenant_id, "bob@example.test", false).await;
    let sandbox = stand_in(ImageState::Ready).await;
    let tools = registry(Some(&sandbox.client));

    let job = run_job(&db, ada, ASK).await;
    run(&db, &tools, &job).await;
    let a = pending(&db, ada).await.unwrap();
    assert!(a.summary.contains("To read the timetable"), "{}", a.summary);
    assert!(a.summary.contains("only an administrator"), "{}", a.summary);
    approvals::decide(&db, ada, a.id, true, Remember::Once, None)
        .await
        .unwrap();
    run(&db, &tools, &job).await;
    assert_eq!(
        steps(&db, &job).await,
        [(REQUEST.to_owned(), "succeeded".to_owned())]
    );

    // Nothing is on: the administrators have a request, with its reason, and were told.
    assert!(!on(&db, ada).await.internet);
    let all = open_requests(&db, admin).await;
    assert_eq!(all.len(), 1);
    assert_eq!(
        (all[0].feature.as_str(), all[0].note.as_str(), all[0].user_id),
        ("internet", "To read the timetable", ada.user_id)
    );
    assert_eq!(told(&db, admin, "instance.feature_request").await, 1);
    // It is hers: Bob does not see it. Asking twice changes nothing.
    assert_eq!(open_requests(&db, ada).await.len(), 1);
    assert!(open_requests(&db, bob).await.is_empty());
    assert!(!requests::ask(&db, ada, Feature::Internet, "Again").await.unwrap());
    assert_eq!(told(&db, admin, "instance.feature_request").await, 1);
    let job = run_job(&db, ada, ASK).await;
    run(&db, &tools, &job).await;
    assert!(pending(&db, ada).await.is_none());

    // Only an administrator answers.
    let e = requests::decline(&db, ada, Feature::Internet).await.unwrap_err();
    assert_eq!(e.kind, ErrorKind::Forbidden);
    let e = requests::turn_on(&db, ada, Feature::Internet, Features::default(), &sandbox.client)
        .await
        .unwrap_err();
    assert_eq!(e.kind, ErrorKind::Forbidden);
    assert!(!on(&db, ada).await.internet);

    // Declined: she is told, and may ask again later.
    requests::decline(&db, admin, Feature::Internet).await.unwrap();
    assert!(open_requests(&db, admin).await.is_empty());
    assert_eq!(told(&db, ada, "instance.feature_settled").await, 1);
    assert!(requests::ask(&db, ada, Feature::Internet, "").await.unwrap());
}

#[tokio::test]
async fn nothing_is_asked_when_refused_already_on_or_impossible() {
    let db = fresh_db().await;
    let (admin, ada) = people(&db).await;
    let sandbox = stand_in(ImageState::Ready).await;
    let tools = registry(Some(&sandbox.client));

    // The person says no: nothing changes and no request leaves.
    for who in [admin, ada] {
        let job = run_job(&db, who, ASK).await;
        run(&db, &tools, &job).await;
        let a = pending(&db, who).await.unwrap();
        approvals::decide(&db, who, a.id, false, Remember::Once, None)
            .await
            .unwrap();
        run(&db, &tools, &job).await;
        assert_eq!(
            steps(&db, &job).await,
            [(REQUEST.to_owned(), "cancelled".to_owned())]
        );
    }
    assert!(!on(&db, admin).await.internet);
    assert!(open_requests(&db, admin).await.is_empty());

    // Everything on: nothing to ask, whatever the model tries.
    let mut tx = db.scoped(admin).await.unwrap();
    let all = Features {
        internet: true,
        browser: true,
        app_builds: true,
        workshop: true,
    };
    features::set(&mut tx, admin, all).await.unwrap();
    tx.commit().await.unwrap();
    let job = run_job(&db, ada, ASK).await;
    run(&db, &tools, &job).await;
    assert!(pending(&db, ada).await.is_none());

    // Without a sandbox, an administrator installs it in Administration: nothing to approve here, a card
    // under the answer proposes it.
    let tools = registry(None);
    let ask = r#"[[tool:request_feature {"feature":"code","reason":"To compute"}]]"#;
    let job = run_job(&db, admin, ask).await;
    run(&db, &tools, &job).await;
    assert!(pending(&db, admin).await.is_none());
    assert_eq!(cards(&db, &job).await, ["part sandbox"]);
    // Anyone else can ask them to.
    let job = run_job(&db, ada, ask).await;
    run(&db, &tools, &job).await;
    assert_eq!(pending(&db, ada).await.unwrap().tool, REQUEST);
    assert!(cards(&db, &job).await.is_empty());
}

#[tokio::test]
async fn turning_on_brings_what_the_feature_needs() {
    let db = fresh_db().await;
    let (admin, ada) = people(&db).await;
    let sandbox = stand_in(ImageState::Downloading).await;
    for f in [Feature::Browser, Feature::Workshop] {
        requests::ask(&db, ada, f, "").await.unwrap();
    }

    let now = requests::turn_on(&db, admin, Feature::Browser, Features::default(), &sandbox.client)
        .await
        .unwrap();
    // The browser goes through internet access, and its image is downloaded, no other.
    assert!(now.browser && now.internet && !now.workshop);
    assert_eq!(sandbox.wanted(), ["browser"]);
    let left: Vec<String> = open_requests(&db, admin)
        .await
        .into_iter()
        .map(|r| r.feature)
        .collect();
    assert_eq!(left, ["workshop"]);
    let audited: i64 =
        sqlx::query_scalar("SELECT count(*) FROM audit_log WHERE action = 'admin.sandbox.features'")
            .fetch_one(db.system())
            .await
            .unwrap();
    assert_eq!(audited, 1);

    // Turned on from the settings instead: the job that keeps images in step answers who asked.
    let mut tx = db.scoped(admin).await.unwrap();
    let on = Features {
        workshop: true,
        ..now
    };
    features::set(&mut tx, admin, on).await.unwrap();
    tx.commit().await.unwrap();
    let here = Here {
        features: on,
        sandbox: true,
        setup: Setup::default(),
    };
    requests::settle(&db, None, &here).await.unwrap();
    assert!(open_requests(&db, admin).await.is_empty());
    assert_eq!(told(&db, ada, "instance.feature_settled").await, 2);
}

/// What is set up on a screen (ADR-0111): an administrator gets the way, anyone else asks them, and who
/// asked is told once it is there.
#[tokio::test]
async fn what_an_administrator_sets_up_is_asked_for_too() {
    let db = fresh_db().await;
    let (admin, ada) = people(&db).await;
    let sandbox = stand_in(ImageState::Ready).await;
    let tools = registry(Some(&sandbox.client));
    let ask =
        |f: &str| format!(r#"[[tool:request_feature {{"feature":"{f}","reason":"To look things up"}}]]"#);

    let job = run_job(&db, admin, &ask("search")).await;
    run(&db, &tools, &job).await;
    assert!(pending(&db, admin).await.is_none());

    for f in ["search", "kit"] {
        let job = run_job(&db, ada, &ask(f)).await;
        run(&db, &tools, &job).await;
        let a = pending(&db, ada).await.unwrap();
        approvals::decide(&db, ada, a.id, true, Remember::Once, None)
            .await
            .unwrap();
        run(&db, &tools, &job).await;
    }
    let open: Vec<String> = open_requests(&db, admin)
        .await
        .into_iter()
        .map(|r| r.feature)
        .collect();
    assert_eq!(open, ["search", "kit"]);

    // The search works: its request is answered by itself. A kit is one of many: an administrator says so.
    let here = Here {
        setup: Setup {
            search: true,
            ..Setup::default()
        },
        ..Here::default()
    };
    requests::settle(&db, None, &here).await.unwrap();
    assert_eq!(open_requests(&db, admin).await.len(), 1);
    assert!(requests::done(&db, ada, Feature::Kit).await.is_err());
    requests::done(&db, admin, Feature::Kit).await.unwrap();
    assert!(open_requests(&db, admin).await.is_empty());
    assert_eq!(told(&db, ada, "instance.feature_settled").await, 2);
}

/// A service of `scope`, or one lent to everyone, as its form saves it.
async fn connect(db: &Db, scope: Scope, kind: &str, shared: bool) {
    sqlx::query(
        "INSERT INTO model_providers (id, tenant_id, owner_user_id, kind, label, created_by)
         VALUES ($1, $2, $3, $4, $4, $5)",
    )
    .bind(Uuid::now_v7())
    .bind(scope.tenant_id)
    .bind((!shared).then_some(scope.user_id))
    .bind(kind)
    .bind(scope.user_id)
    .execute(db.system())
    .await
    .unwrap();
    requests::connected(db, scope).await.unwrap();
}

/// What no connected service creates (ADR-0253): a card for an administrator, who adds one on its screen, a request to them
/// for anyone else, and both are answered by adding it.
#[tokio::test]
async fn what_no_service_creates_is_offered_and_answered_by_adding_one() {
    let db = fresh_db().await;
    let (admin, ada) = people(&db).await;
    let bob = seed(&db, ada.tenant_id, "bob@example.test", false).await;
    let elsewhere = seed(&db, Uuid::now_v7(), "eve@example.test", false).await;
    let tools = registry(None);
    let ask = r#"[[tool:request_feature {"feature":"videos","reason":"For a birthday"}]]"#;
    let states = || async {
        sqlx::query_scalar::<_, String>("SELECT status FROM proposals ORDER BY created_at, id")
            .fetch_all(db.system())
            .await
            .unwrap()
    };

    let job = run_job(&db, admin, ask).await;
    run(&db, &tools, &job).await;
    assert!(pending(&db, admin).await.is_none());
    assert_eq!(cards(&db, &job).await, ["feature videos"]);

    for who in [ada, bob] {
        let job = run_job(&db, who, ask).await;
        run(&db, &tools, &job).await;
        let a = pending(&db, who).await.unwrap();
        assert!(a.summary.contains("Creating videos"), "{}", a.summary);
        approvals::decide(&db, who, a.id, true, Remember::Once, None)
            .await
            .unwrap();
        run(&db, &tools, &job).await;
    }
    requests::ask(&db, elsewhere, Feature::Videos, "").await.unwrap();
    assert_eq!(told(&db, admin, "instance.feature_request").await, 2);
    assert_eq!(states().await, ["open", "asked", "asked", "asked"]);

    // One that makes no video, then one of Ada's own: the administrators still have both requests.
    connect(&db, admin, "vercel", true).await;
    connect(&db, ada, "fal", false).await;
    assert_eq!(states().await, ["open", "asked", "asked", "asked"]);
    // With hers, there is nothing to ask for any more.
    let job = run_job(&db, ada, ask).await;
    run(&db, &tools, &job).await;
    assert!(pending(&db, ada).await.is_none());

    // One for everyone answers the card and both requests, and nobody of another organization.
    connect(&db, admin, "fal", true).await;
    assert_eq!(states().await, ["accepted", "accepted", "accepted", "asked"]);
    for (who, times) in [(admin, 0), (ada, 1), (bob, 1), (elsewhere, 0)] {
        assert_eq!(told(&db, who, "instance.feature_settled").await, times);
    }
}
