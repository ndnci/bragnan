#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Spending limits per card (ADR-0054) against PostgreSQL: each period counts its own span in the
//! person's time zone, any combination holds, a payment over one is refused whoever approved it,
//! an unknown card or another currency is asked, two payments never share the last room, and
//! nobody sees or sets another person's limits.

mod common;

use std::collections::HashSet;

use bragnan_agent::card_limits::{self, NewLimits, Period, Verdict};
use bragnan_agent::purchases::{self, NewAttempt, NewRule};
use bragnan_db::testing::fresh_db;
use bragnan_db::{Db, Scope, sqlx};
use bragnan_vault::store::{self, NewSecret, SecretKind};
use serde_json::json;
use uuid::Uuid;
use zeroize::Zeroizing;

use common::{env, run_job, seed};

async fn item(db: &Db, scope: Scope, kind: SecretKind, fields: serde_json::Value) -> Uuid {
    let ws: Uuid = sqlx::query_scalar("SELECT id FROM workspaces WHERE created_by = $1")
        .bind(scope.user_id)
        .fetch_one(db.system())
        .await
        .unwrap();
    let mut tx = db.scoped(scope).await.unwrap();
    let fields = bragnan_vault::items::check_fields(kind, &fields).unwrap();
    let metadata = bragnan_vault::items::metadata_of(kind, None, &fields).unwrap();
    let meta = store::create(
        &mut tx,
        &env(),
        scope,
        NewSecret {
            workspace_id: ws,
            kind,
            name: "Item".into(),
            metadata,
            tags: vec![],
            fields: Zeroizing::new(serde_json::to_string(&fields).unwrap()),
            expires_at: None,
            rotate_after: None,
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    meta.id
}

async fn card(db: &Db, scope: Scope) -> Uuid {
    item(
        db,
        scope,
        SecretKind::Card,
        json!({"number": "4111 1111 1111 1111", "expiry": "01/30", "cvc": "123", "holder": "Ada Lovelace"}),
    )
    .await
}

fn limits(currency: &str, set: &[(Period, &str)]) -> NewLimits {
    let mut l = NewLimits {
        currency: currency.into(),
        ..NewLimits::default()
    };
    for (p, a) in set {
        let a = Some((*a).to_owned());
        match p {
            Period::Payment => l.payment = a,
            Period::Day => l.day = a,
            Period::Week => l.week = a,
            Period::Month => l.month = a,
            Period::Total => l.total = a,
        }
    }
    l
}

async fn set(db: &Db, scope: Scope, card: Uuid, l: NewLimits) {
    let mut tx = db.scoped(scope).await.unwrap();
    card_limits::set(&mut tx, scope, card, l).await.unwrap();
    tx.commit().await.unwrap();
}

fn attempt(run: Uuid, key: &str, amount: &str, currency: &str, card: Option<Uuid>) -> NewAttempt {
    NewAttempt {
        run_id: run,
        call_key: format!("{run}:{key}"),
        merchant: "shop.test".into(),
        product: "Printer ink".into(),
        amount: purchases::parse_amount(amount).unwrap(),
        currency: currency.into(),
        card_id: card,
    }
}

/// A payment with `card`, approved by the person and recorded at `at` (an SQL time).
async fn paid(db: &Db, scope: Scope, run: Uuid, key: &str, amount: &str, card: Uuid, at: &str) {
    // Recorded without its card first, so the setup is not refused by the limits it builds up.
    let a = attempt(run, key, amount, "EUR", None);
    let mut tx = db.scoped(scope).await.unwrap();
    purchases::begin(&mut tx, scope, &a).await.unwrap().unwrap();
    tx.commit().await.unwrap();
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "UPDATE purchase_attempts SET created_at = {at}, card_id = $2 WHERE call_key = $1"
    )))
    .bind(&a.call_key)
    .bind(card)
    .execute(db.system())
    .await
    .unwrap();
}

async fn check(db: &Db, scope: Scope, card: Option<Uuid>, amount: &str, currency: &str) -> Verdict {
    let mut tx = db.scoped(scope).await.unwrap();
    let v = card_limits::check(
        &mut tx,
        card,
        currency,
        purchases::parse_amount(amount).unwrap(),
        None,
        false,
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    v
}

fn over(v: &Verdict) -> Option<(Period, i64)> {
    match v {
        Verdict::Over { period, spent, .. } => Some((*period, *spent)),
        _ => None,
    }
}

#[tokio::test]
async fn limits_are_checked_written_whole_and_private() {
    let db = fresh_db().await;
    let tenant = Uuid::now_v7();
    let ada = seed(&db, tenant, "ada@example.test", false).await;
    let bob = seed(&db, tenant, "bob@example.test", false).await;
    let visa = card(&db, ada).await;
    let login = item(
        &db,
        ada,
        SecretKind::Login,
        json!({"username": "ada", "password": "correct horse"}),
    )
    .await;

    let mut tx = db.scoped(ada).await.unwrap();
    let e = card_limits::set(&mut tx, ada, login, limits("EUR", &[(Period::Day, "10")]))
        .await
        .unwrap_err();
    assert_eq!(e.kind, bragnan_core::error::ErrorKind::Validation, "{e:?}");
    for (bad, field) in [
        (limits("EUR", &[(Period::Week, "0")]), "week"),
        (limits("EUR", &[(Period::Total, "1.999")]), "total"),
        (limits("euro", &[(Period::Day, "10")]), "currency"),
    ] {
        let e = card_limits::set(&mut tx, ada, visa, bad).await.unwrap_err();
        assert!(e.fields.iter().any(|f| f.field == field), "{field}: {e:?}");
    }
    let written = card_limits::set(
        &mut tx,
        ada,
        visa,
        limits(
            "eur",
            &[
                (Period::Month, "300"),
                (Period::Payment, "50"),
                (Period::Day, "80"),
            ],
        ),
    )
    .await
    .unwrap();
    assert_eq!(written.currency, "EUR");
    let shown: Vec<(&str, &str, Option<&str>)> = written
        .limits
        .iter()
        .map(|l| (l.period.as_str(), l.amount.as_str(), l.spent.as_deref()))
        .collect();
    assert_eq!(
        shown,
        [
            ("payment", "50.00", None),
            ("day", "80.00", Some("0.00")),
            ("month", "300.00", Some("0.00"))
        ]
    );
    // Written whole: what is left out is removed.
    card_limits::set(&mut tx, ada, visa, limits("EUR", &[(Period::Week, "100")]))
        .await
        .unwrap();
    let all = card_limits::list(&mut tx).await.unwrap();
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].limits.len(), 1);
    tx.commit().await.unwrap();

    let mut tx = db.scoped(bob).await.unwrap();
    assert!(card_limits::list(&mut tx).await.unwrap().is_empty());
    let e = card_limits::set(&mut tx, bob, visa, limits("EUR", &[(Period::Day, "1")]))
        .await
        .unwrap_err();
    assert_eq!(e.kind, bragnan_core::error::ErrorKind::NotFound, "{e:?}");
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM card_limits")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(n, 0, "row-level security hides another person's limits");
    tx.commit().await.unwrap();

    let mut tx = db.scoped(ada).await.unwrap();
    card_limits::set(&mut tx, ada, visa, limits("EUR", &[]))
        .await
        .unwrap();
    assert!(card_limits::list(&mut tx).await.unwrap().is_empty());
    tx.commit().await.unwrap();
}

#[tokio::test]
async fn each_period_counts_its_own_span_in_the_persons_time_zone() {
    let db = fresh_db().await;
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
    // Fourteen hours ahead of UTC: a day that started in Ada's zone is not UTC's.
    sqlx::query("UPDATE users SET timezone = 'Pacific/Kiritimati' WHERE id = $1")
        .bind(ada.user_id)
        .execute(db.system())
        .await
        .unwrap();
    let tz = "'Pacific/Kiritimati'";
    let start = |unit: &str| format!("(date_trunc('{unit}', now() AT TIME ZONE {tz}) AT TIME ZONE {tz})");
    let run = run_job(&db, ada, "Buy").await.run_id;
    let (daily, weekly, monthly, lifetime) = (
        card(&db, ada).await,
        card(&db, ada).await,
        card(&db, ada).await,
        card(&db, ada).await,
    );
    set(&db, ada, daily, limits("EUR", &[(Period::Day, "50")])).await;
    set(&db, ada, weekly, limits("EUR", &[(Period::Week, "100")])).await;
    set(&db, ada, monthly, limits("EUR", &[(Period::Month, "100")])).await;
    set(
        &db,
        ada,
        lifetime,
        limits("EUR", &[(Period::Total, "100"), (Period::Payment, "30")]),
    )
    .await;

    // A day: yesterday in Ada's zone does not count, today does.
    let before = format!("{} - interval '1 minute'", start("day"));
    paid(&db, ada, run, "d1", "40", daily, &before).await;
    assert_eq!(check(&db, ada, Some(daily), "40", "EUR").await, Verdict::Within);
    paid(&db, ada, run, "d2", "30", daily, "now()").await;
    assert_eq!(
        over(&check(&db, ada, Some(daily), "25", "EUR").await),
        Some((Period::Day, 3000))
    );
    assert_eq!(check(&db, ada, Some(daily), "20", "EUR").await, Verdict::Within);

    // A week from Monday, and a month from the first.
    for (c, unit, k) in [(weekly, "week", "w"), (monthly, "month", "m")] {
        let inside = format!("{} + interval '1 second'", start(unit));
        let outside = format!("{} - interval '1 second'", start(unit));
        paid(&db, ada, run, &format!("{k}1"), "70", c, &inside).await;
        paid(&db, ada, run, &format!("{k}2"), "90", c, &outside).await;
        let p = if unit == "week" {
            Period::Week
        } else {
            Period::Month
        };
        assert_eq!(
            over(&check(&db, ada, Some(c), "40", "EUR").await),
            Some((p, 7000))
        );
        assert_eq!(check(&db, ada, Some(c), "30", "EUR").await, Verdict::Within);
    }

    // In all, however long ago; and each payment on its own, checked first.
    paid(&db, ada, run, "t1", "25", lifetime, "now() - interval '400 days'").await;
    paid(&db, ada, run, "t2", "25", lifetime, "now() - interval '40 days'").await;
    paid(&db, ada, run, "t3", "25", lifetime, "now()").await;
    assert_eq!(
        over(&check(&db, ada, Some(lifetime), "35", "EUR").await),
        Some((Period::Payment, 0))
    );
    assert_eq!(
        over(&check(&db, ada, Some(lifetime), "26", "EUR").await),
        Some((Period::Total, 7500))
    );
    assert_eq!(
        check(&db, ada, Some(lifetime), "25", "EUR").await,
        Verdict::Within
    );

    // Failed and unanswered payments give their room back.
    let mut tx = db.scoped(ada).await.unwrap();
    purchases::finish(&mut tx, &format!("{run}:t3"), purchases::Status::Failed, None)
        .await
        .unwrap();
    purchases::ask(&mut tx, ada, &attempt(run, "t4", "25", "EUR", Some(lifetime)))
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(
        check(&db, ada, Some(lifetime), "30", "EUR").await,
        Verdict::Within
    );

    // What the screen shows counts the same way.
    let mut tx = db.scoped(ada).await.unwrap();
    let all = card_limits::list(&mut tx).await.unwrap();
    tx.commit().await.unwrap();
    let of = |c: Uuid| all.iter().find(|l| l.card_id == c).unwrap();
    assert_eq!(of(daily).limits[0].spent.as_deref(), Some("30.00"));
    assert_eq!(of(weekly).limits[0].spent.as_deref(), Some("70.00"));
    let total = of(lifetime).limits.iter().find(|l| l.period == "total").unwrap();
    assert_eq!(total.spent.as_deref(), Some("50.00"));
}

async fn reserve(db: &Db, scope: Scope, a: &NewAttempt) -> Option<Uuid> {
    let shown: HashSet<String> = HashSet::new();
    let mut tx = db.scoped(scope).await.unwrap();
    let r = purchases::reserve(&mut tx, scope, a, &|p: &str| shown.contains(p))
        .await
        .unwrap();
    tx.commit().await.unwrap();
    r
}

#[tokio::test]
async fn a_rule_covers_only_what_the_card_lets_through_and_over_a_limit_nobody_can_approve() {
    let db = fresh_db().await;
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
    let run = run_job(&db, ada, "Buy").await.run_id;
    let visa = card(&db, ada).await;
    let mut tx = db.scoped(ada).await.unwrap();
    let mut rules = Vec::new();
    for currency in ["EUR", "USD"] {
        let r = purchases::create(
            &mut tx,
            ada,
            NewRule {
                merchant: "shop.test".into(),
                product: None,
                max_amount: "100".into(),
                currency: currency.into(),
                monthly_cap: None,
                expires_at: None,
            },
        )
        .await
        .unwrap();
        rules.push(r.id);
    }
    tx.commit().await.unwrap();

    // Without card limits, the rule covers a payment whatever its card.
    assert_eq!(
        reserve(&db, ada, &attempt(run, "free", "10", "EUR", None)).await,
        Some(rules[0])
    );
    set(&db, ada, visa, limits("EUR", &[(Period::Day, "50")])).await;
    // Within the card's limits, the rule still covers it.
    assert_eq!(
        reserve(&db, ada, &attempt(run, "within", "20", "EUR", Some(visa))).await,
        Some(rules[0])
    );
    // Card unknown, or limits in another currency: asked.
    let unknown = attempt(run, "unknown", "20", "EUR", None);
    assert_eq!(reserve(&db, ada, &unknown).await, None);
    assert_eq!(check(&db, ada, None, "20", "EUR").await, Verdict::UnknownCard);
    let dollars = attempt(run, "dollars", "20", "USD", Some(visa));
    assert_eq!(reserve(&db, ada, &dollars).await, None);
    assert_eq!(
        check(&db, ada, Some(visa), "20", "USD").await,
        Verdict::OtherCurrency {
            currency: "EUR".into()
        }
    );
    // The person may approve those.
    let mut tx = db.scoped(ada).await.unwrap();
    purchases::begin(&mut tx, ada, &unknown).await.unwrap().unwrap();
    purchases::begin(&mut tx, ada, &dollars).await.unwrap().unwrap();
    tx.commit().await.unwrap();

    // Over a limit: not covered, and refused even when approved.
    let too_much = attempt(run, "too-much", "40", "EUR", Some(visa));
    assert_eq!(reserve(&db, ada, &too_much).await, None);
    let mut tx = db.scoped(ada).await.unwrap();
    let refused = purchases::begin(&mut tx, ada, &too_much)
        .await
        .unwrap()
        .unwrap_err();
    assert!(refused.contains("50.00 EUR per day"), "{refused}");
    let list = purchases::attempts(&mut tx, 20).await.unwrap();
    tx.commit().await.unwrap();
    let get = |k: &str| list.iter().find(|a| a.call_key.ends_with(k)).unwrap();
    let t = get(":too-much");
    assert_eq!(
        (t.status.as_str(), t.reason.as_deref(), t.card_id),
        ("failed", Some("card_limit"), Some(visa))
    );
    assert_eq!(get(":within").card_id, Some(visa));
    assert_eq!(get(":unknown").status, "approved");
    // A refused payment gives no room back it never took: 20 within + 0.
    assert_eq!(check(&db, ada, Some(visa), "30", "EUR").await, Verdict::Within);
}

#[tokio::test]
async fn two_payments_never_share_the_last_room_under_a_limit() {
    let db = fresh_db().await;
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
    let run = run_job(&db, ada, "Buy").await.run_id;
    let visa = card(&db, ada).await;
    let mut tx = db.scoped(ada).await.unwrap();
    let rule = purchases::create(
        &mut tx,
        ada,
        NewRule {
            merchant: "shop.test".into(),
            product: None,
            max_amount: "100".into(),
            currency: "EUR".into(),
            monthly_cap: None,
            expires_at: None,
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    set(&db, ada, visa, limits("EUR", &[(Period::Week, "50")])).await;

    let (a, b) = (
        attempt(run, "a", "30", "EUR", Some(visa)),
        attempt(run, "b", "30", "EUR", Some(visa)),
    );
    let (ra, rb) = tokio::join!(reserve(&db, ada, &a), reserve(&db, ada, &b));
    let covered: Vec<_> = [ra, rb].into_iter().flatten().collect();
    assert_eq!(covered, [rule.id], "exactly one fits under the limit");
}

#[tokio::test]
async fn the_card_of_a_payment_is_the_one_filled_on_that_site() {
    let db = fresh_db().await;
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
    let run = run_job(&db, ada, "Buy").await.run_id;
    let (visa, amex) = (card(&db, ada).await, card(&db, ada).await);
    let grant = |card: Uuid, site: &'static str, used: bool| {
        let db = db.clone();
        async move {
            sqlx::query(
                "INSERT INTO secret_grants (id, tenant_id, user_id, secret_id, run_id, tool, site, handle_hash, expires_at, used_at)
                 VALUES ($1, $2, $3, $4, $5, 'browser_act', $6, $7, now() + interval '1 hour',
                         CASE WHEN $8 THEN now() END)",
            )
            .bind(Uuid::now_v7())
            .bind(ada.tenant_id)
            .bind(ada.user_id)
            .bind(card)
            .bind(run)
            .bind(site)
            .bind(Uuid::now_v7().as_bytes().repeat(2))
            .bind(used)
            .execute(db.system())
            .await
            .unwrap();
        }
    };
    let card_of = |merchant: &'static str| {
        let db = db.clone();
        async move {
            let mut tx = db.scoped(ada).await.unwrap();
            let c = card_limits::card_of_run(&mut tx, run, merchant).await.unwrap();
            tx.commit().await.unwrap();
            c
        }
    };
    assert_eq!(card_of("shop.test").await, None);
    // Handed out but never filled: not the card.
    grant(amex, "shop.test", false).await;
    assert_eq!(card_of("shop.test").await, None);
    grant(visa, "shop.test", true).await;
    assert_eq!(card_of("pay.shop.test").await, Some(visa));
    assert_eq!(card_of("other.test").await, None);
    // Two cards filled on the site: unknown.
    grant(amex, "shop.test", true).await;
    assert_eq!(card_of("shop.test").await, None);
}

#[tokio::test]
async fn a_shared_card_binds_everyone_who_uses_it_and_only_its_owner_sets_them() {
    let db = fresh_db().await;
    let tenant = Uuid::now_v7();
    let ada = seed(&db, tenant, "ada@example.test", false).await;
    let bob = seed(&db, tenant, "bob@example.test", false).await;
    let eve = seed(&db, tenant, "eve@example.test", false).await;
    let visa = card(&db, ada).await;
    sqlx::query(
        "INSERT INTO secret_shares (secret_id, tenant_id, user_id, granted_by) VALUES ($1, $2, $3, $4)",
    )
    .bind(visa)
    .bind(tenant)
    .bind(bob.user_id)
    .bind(ada.user_id)
    .execute(db.system())
    .await
    .unwrap();
    set(&db, ada, visa, limits("EUR", &[(Period::Day, "50")])).await;

    // Bob reads the limits of the card shared with him, and they hold for him.
    let bobs = run_job(&db, bob, "Buy").await.run_id;
    let mut tx = db.scoped(bob).await.unwrap();
    purchases::begin(&mut tx, bob, &attempt(bobs, "b", "30", "EUR", Some(visa)))
        .await
        .unwrap()
        .unwrap();
    let refused = purchases::begin(&mut tx, bob, &attempt(bobs, "b2", "25", "EUR", Some(visa)))
        .await
        .unwrap();
    assert!(refused.is_err(), "Bob is bound by the card's daily limit");
    // He cannot change them, nor see them as his.
    let e = card_limits::set(&mut tx, bob, visa, limits("EUR", &[(Period::Day, "1000")]))
        .await
        .unwrap_err();
    assert_eq!(e.kind, bragnan_core::error::ErrorKind::NotFound, "{e:?}");
    assert!(card_limits::list(&mut tx).await.unwrap().is_empty());
    tx.commit().await.unwrap();

    // What Bob paid counts for Ada too, and Ada sees only the sum.
    assert_eq!(
        over(&check(&db, ada, Some(visa), "25", "EUR").await),
        Some((Period::Day, 3000))
    );
    let mut tx = db.scoped(ada).await.unwrap();
    assert!(purchases::attempts(&mut tx, 10).await.unwrap().is_empty());
    let mine = card_limits::list(&mut tx).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(mine[0].limits[0].spent.as_deref(), Some("30.00"));

    // Someone the card is not shared with learns nothing about it.
    let mut tx = db.scoped(eve).await.unwrap();
    let spent: i64 = sqlx::query_scalar("SELECT card_spent($1, 'EUR', NULL, NULL)")
        .bind(visa)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(spent, 0);
    assert_eq!(
        card_limits::check(&mut tx, Some(visa), "EUR", 100_000, None, true)
            .await
            .unwrap(),
        Verdict::Free
    );
    tx.commit().await.unwrap();
}
