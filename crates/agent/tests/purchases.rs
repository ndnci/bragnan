#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Purchase rules and the record of purchases (ADR-0054) against PostgreSQL: a rule covers a
//! payment on its site, for its product, in its currency, up to its amount and under its monthly
//! cap; anything else is left to the person's approval. Every attempt is recorded once per call,
//! and nobody sees another person's rules or purchases.

mod common;

use std::collections::HashSet;

use bragnan_agent::purchases::{self, NewAttempt, NewRule};
use bragnan_db::testing::fresh_db;
use bragnan_db::{Db, Scope, sqlx};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use common::{run_job, seed};

fn rule(merchant: &str, product: Option<&str>, max: &str, currency: &str, cap: Option<&str>) -> NewRule {
    NewRule {
        merchant: merchant.into(),
        product: product.map(str::to_owned),
        max_amount: max.into(),
        currency: currency.into(),
        monthly_cap: cap.map(str::to_owned),
        expires_at: None,
    }
}

fn attempt(run_id: Uuid, key: &str, merchant: &str, amount: &str, currency: &str) -> NewAttempt {
    NewAttempt {
        run_id,
        call_key: format!("{run_id}:{key}"),
        merchant: merchant.into(),
        product: "Printer ink".into(),
        amount: purchases::parse_amount(amount).unwrap(),
        currency: currency.into(),
        card_id: None,
    }
}

async fn reserve(db: &Db, scope: Scope, a: &NewAttempt, shown: &[&str]) -> Option<Uuid> {
    let shown: HashSet<String> = shown.iter().map(|s| s.to_lowercase()).collect();
    let mut tx = db.scoped(scope).await.unwrap();
    let r = purchases::reserve(&mut tx, scope, a, &|p: &str| shown.contains(&p.to_lowercase()))
        .await
        .unwrap();
    tx.commit().await.unwrap();
    r
}

#[test]
fn amounts_are_read_in_hundredths() {
    assert_eq!(purchases::parse_amount("49.99"), Some(4999));
    assert_eq!(purchases::parse_amount("49,9"), Some(4990));
    assert_eq!(purchases::parse_amount("1500"), Some(150_000));
    for bad in ["", "-1", "0", "1.999", "1e3", "12.3.4", "１２"] {
        assert_eq!(purchases::parse_amount(bad), None, "{bad}");
    }
    assert_eq!(purchases::format_amount(4999), "49.99");
    assert_eq!(purchases::format_amount(150_000), "1500.00");
}

#[tokio::test]
async fn rules_are_checked_and_private() {
    let db = fresh_db().await;
    let tenant = Uuid::now_v7();
    let ada = seed(&db, tenant, "ada@example.test", false).await;
    let bob = seed(&db, tenant, "bob@example.test", false).await;
    let mut tx = db.scoped(ada).await.unwrap();
    for (bad, field) in [
        (rule("not a host", None, "10", "EUR", None), "merchant"),
        (rule("shop.test", None, "0", "EUR", None), "max_amount"),
        (rule("shop.test", None, "10", "euro", None), "currency"),
        (rule("shop.test", None, "10", "EUR", Some("5")), "monthly_cap"),
        (
            rule("shop.test", Some(&"x".repeat(201)), "10", "EUR", None),
            "product",
        ),
    ] {
        let e = purchases::create(&mut tx, ada, bad).await.unwrap_err();
        assert!(e.fields.iter().any(|f| f.field == field), "{field}: {e:?}");
    }
    let mut past = rule("shop.test", None, "10", "EUR", None);
    past.expires_at = Some(OffsetDateTime::now_utc() - Duration::hours(1));
    let e = purchases::create(&mut tx, ada, past).await.unwrap_err();
    assert!(e.fields.iter().any(|f| f.field == "expires_at"), "{e:?}");

    // A site given as an address keeps its host only.
    let r = purchases::create(
        &mut tx,
        ada,
        rule("https://Shop.test/cart", Some("ink"), "30", "eur", Some("60")),
    )
    .await
    .unwrap();
    assert_eq!((r.merchant.as_str(), r.currency.as_str()), ("shop.test", "EUR"));
    assert_eq!(
        (r.max_amount.as_str(), r.monthly_cap.as_deref()),
        ("30.00", Some("60.00"))
    );
    tx.commit().await.unwrap();

    let mut tx = db.scoped(bob).await.unwrap();
    assert!(purchases::list(&mut tx).await.unwrap().is_empty());
    assert!(purchases::delete(&mut tx, bob, r.id).await.is_err());
    tx.commit().await.unwrap();

    let mut tx = db.scoped(ada).await.unwrap();
    assert_eq!(purchases::list(&mut tx).await.unwrap().len(), 1);
    purchases::delete(&mut tx, ada, r.id).await.unwrap();
    assert!(purchases::list(&mut tx).await.unwrap().is_empty());
    tx.commit().await.unwrap();
}

#[tokio::test]
async fn a_rule_covers_only_what_it_says_and_up_to_its_monthly_cap() {
    let db = fresh_db().await;
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
    let run = run_job(&db, ada, "Buy ink").await.run_id;
    let mut tx = db.scoped(ada).await.unwrap();
    let ink = purchases::create(
        &mut tx,
        ada,
        rule("shop.test", Some("Printer ink"), "30", "EUR", Some("50")),
    )
    .await
    .unwrap();
    let mut old = rule("old.test", None, "100", "EUR", None);
    old.expires_at = Some(OffsetDateTime::now_utc() + Duration::seconds(1));
    purchases::create(&mut tx, ada, old).await.unwrap();
    tx.commit().await.unwrap();

    // Another site, a site that only ends like it, another currency, more than the maximum, a
    // product the page does not show: not covered.
    for (key, merchant, amount, currency, shown) in [
        ("other", "other.test", "20", "EUR", &["printer ink"][..]),
        ("lookalike", "evilshop.test", "20", "EUR", &["printer ink"][..]),
        ("usd", "shop.test", "20", "USD", &["printer ink"][..]),
        ("over", "shop.test", "30.01", "EUR", &["printer ink"][..]),
        ("product", "shop.test", "20", "EUR", &["paper"][..]),
    ] {
        let a = attempt(run, key, merchant, amount, currency);
        assert_eq!(reserve(&db, ada, &a, shown).await, None, "{key}");
    }
    // A subdomain of the site, the product on the page, under the maximum: covered.
    let first = attempt(run, "first", "www.shop.test", "30", "EUR");
    assert_eq!(reserve(&db, ada, &first, &["printer ink"]).await, Some(ink.id));
    // Asking again for the same call gives the same answer and records nothing more.
    assert_eq!(reserve(&db, ada, &first, &["printer ink"]).await, Some(ink.id));
    // 30 of 50 used this month: 20 more fit, 20.01 do not.
    let over = attempt(run, "over-cap", "shop.test", "20.01", "EUR");
    assert_eq!(reserve(&db, ada, &over, &["printer ink"]).await, None);
    let fits = attempt(run, "fits", "shop.test", "20", "EUR");
    assert_eq!(reserve(&db, ada, &fits, &["printer ink"]).await, Some(ink.id));
    // A failed payment gives its room back.
    let mut tx = db.scoped(ada).await.unwrap();
    purchases::finish(
        &mut tx,
        &fits.call_key,
        purchases::Status::Failed,
        Some("not_found"),
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let again = attempt(run, "again", "shop.test", "20", "EUR");
    assert_eq!(reserve(&db, ada, &again, &["printer ink"]).await, Some(ink.id));

    // An expired rule covers nothing.
    tokio::time::sleep(std::time::Duration::from_millis(1100)).await;
    let late = attempt(run, "late", "old.test", "5", "EUR");
    assert_eq!(reserve(&db, ada, &late, &[]).await, None);

    let mut tx = db.scoped(ada).await.unwrap();
    let rules = purchases::list(&mut tx).await.unwrap();
    let r = rules.iter().find(|r| r.id == ink.id).unwrap();
    assert_eq!(r.spent_this_month, "50.00");
    tx.commit().await.unwrap();
}

#[tokio::test]
async fn every_attempt_is_recorded_once_with_what_decided_it() {
    let db = fresh_db().await;
    let tenant = Uuid::now_v7();
    let ada = seed(&db, tenant, "ada@example.test", false).await;
    let bob = seed(&db, tenant, "bob@example.test", false).await;
    let run = run_job(&db, ada, "Buy").await.run_id;
    let mut tx = db.scoped(ada).await.unwrap();
    let r = purchases::create(&mut tx, ada, rule("shop.test", None, "30", "EUR", None))
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let by_rule = attempt(run, "a", "shop.test", "12.50", "EUR");
    assert_eq!(reserve(&db, ada, &by_rule, &[]).await, Some(r.id));
    let asked = attempt(run, "b", "shop.test", "99", "EUR");
    assert_eq!(reserve(&db, ada, &asked, &[]).await, None);

    let mut tx = db.scoped(ada).await.unwrap();
    // The person approved the second one: it goes through as approved, then is submitted.
    purchases::begin(&mut tx, ada, &asked).await.unwrap().unwrap();
    purchases::begin(&mut tx, ada, &asked).await.unwrap().unwrap();
    purchases::finish(&mut tx, &asked.call_key, purchases::Status::Submitted, None)
        .await
        .unwrap();
    purchases::begin(&mut tx, ada, &by_rule).await.unwrap().unwrap();
    purchases::finish(
        &mut tx,
        &by_rule.call_key,
        purchases::Status::BankConfirmation,
        None,
    )
    .await
    .unwrap();
    // A call without a reservation (an approval given before any record) is recorded as approved.
    let direct = attempt(run, "c", "other.test", "5", "USD");
    purchases::begin(&mut tx, ada, &direct).await.unwrap().unwrap();
    let list = purchases::attempts(&mut tx, 50).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(list.len(), 3);
    let get = |k: &str| list.iter().find(|a| a.call_key.ends_with(k)).unwrap();
    assert_eq!(
        (get(":a").status.as_str(), get(":a").by_rule, get(":a").rule_id),
        ("bank_confirmation", true, Some(r.id))
    );
    assert_eq!(
        (get(":a").amount.as_str(), get(":a").currency.as_str()),
        ("12.50", "EUR")
    );
    assert_eq!(
        (get(":b").status.as_str(), get(":b").by_rule),
        ("submitted", false)
    );
    assert_eq!(
        (get(":c").status.as_str(), get(":c").merchant.as_str()),
        ("approved", "other.test")
    );

    // Removing the rule keeps the record that a rule decided.
    let mut tx = db.scoped(ada).await.unwrap();
    purchases::delete(&mut tx, ada, r.id).await.unwrap();
    let list = purchases::attempts(&mut tx, 50).await.unwrap();
    let a = list.iter().find(|a| a.call_key.ends_with(":a")).unwrap();
    assert_eq!((a.by_rule, a.rule_id), (true, None));
    tx.commit().await.unwrap();

    let mut tx = db.scoped(bob).await.unwrap();
    assert!(purchases::attempts(&mut tx, 50).await.unwrap().is_empty());
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM purchase_attempts")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(n, 0, "row-level security hides another person's purchases");
    tx.commit().await.unwrap();
}
