#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Activity: the person's runs with filters and search, and one run's steps with its helpers.

mod common;

use bragnan_agent::activity::{self, Filter, Query};
use bragnan_agent::protocol::{StepKind, StepStatus};
use bragnan_agent::runs::{self, Outcome, StartRun};
use bragnan_agent::steps::{self, NewStep, StepUsage};
use bragnan_core::error::ErrorKind;
use bragnan_db::testing::fresh_db;
use uuid::Uuid;

#[tokio::test]
async fn activity_lists_runs_and_draws_one_with_its_helpers() {
    let db = fresh_db().await;
    let tenant = Uuid::now_v7();
    let me = common::seed(&db, tenant, "ada@example.test", false).await;
    let other = common::seed(&db, tenant, "bob@example.test", false).await;

    let start = |text: &str| StartRun {
        text: text.into(),
        ..Default::default()
    };
    let (done, _) = runs::start(&db, me, start("Compare three flights to Lisbon"))
        .await
        .unwrap();
    let (queued, _) = runs::start(&db, me, start("Summarize 50% of the inbox"))
        .await
        .unwrap();
    let (theirs, _) = runs::start(&db, other, start("Private request")).await.unwrap();

    // The first run works, delegates to a helper and succeeds.
    let run = runs::begin(&db, me, done.id).await.unwrap().unwrap();
    let step = |kind, title| NewStep {
        run_id: run.id,
        parent: None,
        kind,
        title,
        model: None,
        tool: None,
    };
    let tool = steps::start(
        &db,
        me,
        NewStep {
            tool: Some("web.search"),
            ..step(StepKind::Tool, "Search flights")
        },
    )
    .await
    .unwrap();
    let usage = StepUsage {
        tokens_in: 10,
        tokens_out: 5,
        cost_micros: 7,
    };
    steps::finish(
        &db,
        me,
        run.id,
        tool,
        StepStatus::Succeeded,
        Some("3 results"),
        usage,
    )
    .await
    .unwrap();
    let delegate = steps::start(&db, me, step(StepKind::Delegate, "Ask a helper"))
        .await
        .unwrap();
    let asked = time::OffsetDateTime::now_utc();
    let child = runs::create_child(&db, me, &run, delegate, Some("Read the guide"), asked)
        .await
        .unwrap();
    let child_step = steps::start(
        &db,
        me,
        NewStep {
            run_id: child.id,
            ..step(StepKind::Model, "Read prices")
        },
    )
    .await
    .unwrap();
    runs::finish(&db, me, child.id, Outcome::Succeeded).await.unwrap();
    steps::finish(
        &db,
        me,
        run.id,
        delegate,
        StepStatus::Succeeded,
        None,
        StepUsage::default(),
    )
    .await
    .unwrap();
    runs::finish(&db, me, run.id, Outcome::Succeeded).await.unwrap();

    let mut tx = db.scoped(me).await.unwrap();
    // Only top-level runs of the caller, newest first.
    let all = activity::list(&mut tx, &Query::default()).await.unwrap();
    assert_eq!(
        all.iter().map(|r| r.id).collect::<Vec<_>>(),
        vec![queued.id, done.id]
    );
    let first = &all[1];
    assert_eq!(first.title, "Compare three flights to Lisbon");
    assert_eq!((first.steps, first.helpers), (2, 1));

    let only = |filter, q: Option<&str>| Query {
        filter,
        q: q.map(str::to_owned),
        ..Default::default()
    };
    let ids = |v: Vec<activity::RunSummary>| v.into_iter().map(|r| r.id).collect::<Vec<_>>();
    assert_eq!(
        ids(activity::list(&mut tx, &only(Some(Filter::Active), None))
            .await
            .unwrap()),
        vec![queued.id]
    );
    assert_eq!(
        ids(activity::list(&mut tx, &only(Some(Filter::Succeeded), None))
            .await
            .unwrap()),
        vec![done.id]
    );
    assert!(
        activity::list(&mut tx, &only(Some(Filter::Failed), None))
            .await
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        ids(activity::list(&mut tx, &only(None, Some("lisbon")))
            .await
            .unwrap()),
        vec![done.id]
    );
    // `%` is matched literally.
    assert_eq!(
        ids(activity::list(&mut tx, &only(None, Some("50%"))).await.unwrap()),
        vec![queued.id]
    );
    assert!(
        activity::list(&mut tx, &only(None, Some("%")))
            .await
            .unwrap()
            .len()
            == 1
    );
    // Paging continues after the given run.
    let page = Query {
        before: Some(queued.id),
        limit: Some(1),
        ..Default::default()
    };
    assert_eq!(ids(activity::list(&mut tx, &page).await.unwrap()), vec![done.id]);

    // The graph has the run's and the helper's steps, and links the helper to the delegate step.
    let g = activity::graph(&mut tx, done.id).await.unwrap();
    assert_eq!(
        g.steps.iter().map(|s| s.id).collect::<Vec<_>>(),
        vec![tool, delegate, child_step]
    );
    assert_eq!(g.steps[0].summary.as_deref(), Some("3 results"));
    assert_eq!(
        (
            g.steps[0].tokens_in + g.steps[0].tokens_out,
            g.steps[0].cost_micros
        ),
        (15, 7)
    );
    assert_eq!(g.helpers.len(), 1);
    assert_eq!(g.helpers[0].run.id, child.id);
    assert_eq!(g.helpers[0].from_step_id, Some(delegate));

    // Someone else's run is not found.
    let e = activity::graph(&mut tx, theirs.id).await.unwrap_err();
    assert_eq!(e.kind, ErrorKind::NotFound);
    tx.commit().await.unwrap();
}
