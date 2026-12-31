#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Virtual cards (ADR-0079) through the assistant's `card_issue` tool, against the stand-in that
//! plays every issuer: a card made for one purchase, filled from a handle bound to the shop's site
//! with its number read from the issuer at that moment, the same card for the same purchase, the
//! approval an issuer asks for, the issuers that never give the number, and the card closed once
//! the purchase is over. The issuers' addresses are global: everything runs in one test.

mod common;

use std::collections::BTreeMap;

use bragnan_agent::purchases::{self, NewRule};
use bragnan_agent::runs::{self, StartRun};
use bragnan_agent::tools::browser::fill_value;
use bragnan_agent::tools::{Registry, Risk, ToolCtx};
use bragnan_cards::testing::{self as stand_in, StandIn};
use bragnan_cards::{Environment, Kind};
use bragnan_db::testing::fresh_db;
use bragnan_db::{Db, Scope, sqlx};
use bragnan_vault::issuers::{self, NewConnection};
use bragnan_vault::{broker, issued};
use serde_json::json;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

fn map(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs
        .iter()
        .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
        .collect()
}

async fn run(db: &Db, me: Scope) -> Uuid {
    runs::start(
        db,
        me,
        StartRun {
            text: "Buy the book".into(),
            ..Default::default()
        },
    )
    .await
    .unwrap()
    .0
    .id
}

fn ctx(db: &Db, me: Scope, run_id: Uuid, call: &str) -> ToolCtx {
    ToolCtx {
        db: db.clone(),
        scope: me,
        run_id,
        step_id: Uuid::now_v7(),
        idempotency_key: format!("{run_id}:{call}"),
        cancel: CancellationToken::new(),
        embedder: None,
        envelope: common::env(),
        outside: false,
        plain: Default::default(),
    }
}

fn handle_in(content: &str) -> Option<String> {
    content
        .split_whitespace()
        .find(|w| w.starts_with("vh_"))
        .map(|w| w.trim_end_matches([':', '.', ',']).to_owned())
}

#[tokio::test]
async fn the_assistant_pays_with_a_card_made_for_the_purchase() {
    let issuers_at = StandIn::start().await;
    issuers::configure(issuers_at.settings("http://localhost:3000"));
    let db = fresh_db().await;
    let env = common::env();
    let tenant = Uuid::now_v7();
    let me = common::seed(&db, tenant, "ada@example.test", false).await;
    let registry = Registry::builtin();
    let tool = registry.get("card_issue").expect("registered");
    let book = json!({ "site": "books.example.com", "amount": "24.90", "currency": "USD" });

    // Without an issuer, the model is told to use a saved card.
    let run_id = run(&db, me).await;
    let out = tool.call(ctx(&db, me, run_id, "c0"), book.clone()).await.unwrap();
    assert!(out.content.contains("No card issuer"), "{}", out.content);

    // Privacy.com, connected and checked.
    let mut tx = db.scoped(me).await.unwrap();
    let privacy = issuers::create(
        &mut tx,
        &env,
        me,
        NewConnection {
            kind: Kind::Privacy,
            environment: Environment::Sandbox,
            label: "Privacy".into(),
            credentials: map(&[("api_key", stand_in::PRIVACY_KEY)]),
            billing: map(&[("holder", "Ada Lovelace"), ("postal_code", "10001")]),
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let privacy = issuers::check(&db, &env, me, privacy.id).await.unwrap();
    assert_eq!(privacy.status, "active", "{privacy:?}");

    // Asked every time, unless a purchase rule covers the site and the amount.
    assert_eq!(tool.def().risk, Risk::Critical);
    let c = ctx(&db, me, run_id, "c1");
    assert!(!tool.standing_approval(&c, &book).await);
    let mut tx = db.scoped(me).await.unwrap();
    purchases::create(
        &mut tx,
        me,
        NewRule {
            merchant: "books.example.com".into(),
            product: None,
            max_amount: "30".into(),
            currency: "USD".into(),
            monthly_cap: None,
            expires_at: None,
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert!(tool.standing_approval(&c, &book).await);
    let dearer = json!({ "site": "books.example.com", "amount": "31", "currency": "USD" });
    assert!(!tool.standing_approval(&c, &dearer).await);
    let elsewhere = json!({ "site": "shoes.example.com", "amount": "10", "currency": "USD" });
    assert!(!tool.standing_approval(&c, &elsewhere).await);

    // The card: its limit is the amount, the model gets a handle and never the number.
    let out = tool.call(c, book.clone()).await.unwrap();
    let cards = issuers_at.cards();
    assert_eq!(cards.len(), 1, "{}", out.content);
    let card = cards[0].clone();
    assert_eq!(
        (card.limit, card.currency.as_str(), card.single_use),
        (2490, "USD", true)
    );
    assert!(!out.content.contains(&card.number), "{}", out.content);
    assert!(
        out.content.contains(&card.number[card.number.len() - 4..]),
        "{}",
        out.content
    );
    let handle = handle_in(&out.content).expect("a handle");

    // The same purchase asked again in the request gives back the same card.
    let again = tool.call(ctx(&db, me, run_id, "c2"), book.clone()).await.unwrap();
    assert_eq!(issuers_at.cards().len(), 1, "{}", again.content);

    // The handle fills the checkout on the shop's site only, with the number read now.
    let mut tx = db.scoped(me).await.unwrap();
    let item = broker::resolve(
        &mut tx,
        &env,
        me,
        &handle,
        run_id,
        "browser_act",
        "books.example.com",
    )
    .await
    .unwrap();
    assert_eq!(fill_value(&item, "number").unwrap().as_str(), card.number);
    assert_eq!(fill_value(&item, "cvc").unwrap().as_str(), card.cvc);
    assert_eq!(fill_value(&item, "holder").unwrap().as_str(), "Ada Lovelace");
    tx.commit().await.unwrap();
    let mut tx = db.scoped(me).await.unwrap();
    assert!(
        broker::resolve(
            &mut tx,
            &env,
            me,
            &handle,
            run_id,
            "browser_act",
            "shoes.example.com"
        )
        .await
        .is_err()
    );
    drop(tx);
    // Nothing of the number is kept.
    let kept: i64 =
        sqlx::query_scalar("SELECT count(*) FROM issued_cards WHERE last4 = $1 AND remote_id IS NOT NULL")
            .bind(&card.number[card.number.len() - 4..])
            .fetch_one(db.system())
            .await
            .unwrap();
    assert_eq!(kept, 1);

    // The card is not handed to another shop by find_credentials.
    let find = registry.get("find_credentials").unwrap();
    let other_shop = json!({ "site": "shoes.example.com", "for": "payment" });
    let out = find.call(ctx(&db, me, run_id, "c3"), other_shop).await.unwrap();
    assert!(!out.content.contains("Virtual card"), "{}", out.content);

    // Once the run is over (and a while after), the card is closed and its vault item gone.
    sqlx::query(
        "UPDATE runs SET status = 'succeeded', finished_at = now() - interval '11 minutes' WHERE id = $1",
    )
    .bind(run_id)
    .execute(db.system())
    .await
    .unwrap();
    assert_eq!(issued::close_due(&db, &env).await.unwrap(), 1);
    assert_eq!(issuers_at.card(&card.id).unwrap().state, "closed");
    let mut tx = db.scoped(me).await.unwrap();
    let list = issued::list(&mut tx, 10).await.unwrap();
    assert_eq!((list[0].state.as_str(), list[0].secret_id), ("closed", None));
    assert!(
        broker::resolve(
            &mut tx,
            &env,
            me,
            &handle,
            run_id,
            "browser_act",
            "books.example.com"
        )
        .await
        .is_err()
    );
    tx.commit().await.unwrap();

    // Qonto: the person allows Bragnan, approves each card in their app, and fills it in
    // themselves (Qonto never gives the number to a server).
    let bea = common::seed(&db, tenant, "bea@example.test", false).await;
    let mut tx = db.scoped(bea).await.unwrap();
    let qonto = issuers::create(
        &mut tx,
        &env,
        bea,
        NewConnection {
            kind: Kind::Qonto,
            environment: Environment::Sandbox,
            label: "Qonto".into(),
            credentials: map(&[
                ("client_id", stand_in::QONTO_CLIENT),
                ("client_secret", stand_in::QONTO_SECRET),
                ("staging_token", stand_in::QONTO_STAGING),
            ]),
            billing: BTreeMap::new(),
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(qonto.status, "sign_in");
    let url = issuers::sign_in(&db, &env, bea, qonto.id).await.unwrap();
    let state = bragnan_net::Url::parse(&url)
        .unwrap()
        .query_pairs()
        .find(|(k, _)| k == "state")
        .unwrap()
        .1
        .into_owned();
    let qonto = issuers::signed_in(&db, &env, bea, &state, &issuers_at.qonto_code())
        .await
        .unwrap();
    assert_eq!(qonto.status, "active", "{qonto:?}");

    let bea_run = run(&db, bea).await;
    let parcel = json!({ "site": "parcels.example.eu", "amount": "12", "currency": "EUR" });
    let approver = {
        let issuers_at = issuers_at.clone();
        tokio::spawn(async move {
            for _ in 0..50 {
                tokio::time::sleep(std::time::Duration::from_millis(200)).await;
                if let Some(token) = issuers_at.qonto_waiting().first() {
                    issuers_at.qonto_answer(token, true);
                    return;
                }
            }
        })
    };
    let out = tool.call(ctx(&db, bea, bea_run, "q1"), parcel).await.unwrap();
    approver.await.unwrap();
    assert!(out.content.contains("browser_handover"), "{}", out.content);
    assert_eq!(handle_in(&out.content), None, "{}", out.content);
    let made = issuers_at
        .cards()
        .into_iter()
        .find(|c| c.issuer == "qonto")
        .expect("a Qonto card");
    assert_eq!((made.limit, made.state.as_str()), (1200, "active"));
}
