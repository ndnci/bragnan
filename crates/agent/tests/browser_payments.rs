#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Paying with a saved card in a real browser (ADR-0054): the card is found by a handle and filled
//! in the payment provider's frame without the model seeing it, page reads hide it, pictures are
//! refused, only `pay` may click once it is there, `pay` checks the amount on the page, a bank's
//! confirmation stops the assistant, a purchase rule covers what it says, a card's limit refuses
//! a payment over it before anyone is asked, and every attempt is recorded with its card.

use std::sync::Arc;

use bragnan_agent::purchases;
use bragnan_agent::tools::browser::{self, BrowserAccess};
use bragnan_agent::tools::credentials::FIND_CREDENTIALS;
use bragnan_agent::tools::{Registry, Risk, ToolCtx, ToolError, for_call};
use bragnan_db::{Db, Scope, sqlx, testing::fresh_db};
use bragnan_files::{Limits, Stores};
use bragnan_sandbox::runner::Egress;
use bragnan_vault::store::{self, NewSecret, SecretKind};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;
use zeroize::Zeroizing;

mod common;
use common::{env, run_job, seed};

const CHECKOUT: &str = r#"<!doctype html><html><head><title>Checkout</title></head><body>
<h1>Checkout</h1>
<p>Printer ink, black, 2 cartridges</p>
<p>Total: 24,90 €</p>
<iframe title="Card details" src="/card" width="500" height="160"></iframe>
<button onclick="location.href='/bank'">Pay 24,90 €</button>
</body></html>"#;

const CARD: &str = r#"<!doctype html><html><body>
<label>Card number <input name="cc" autocomplete="cc-number"></label>
<label>Expiry <input name="exp"></label>
<label>CVC <input name="cvc"></label>
</body></html>"#;

const BANK: &str = r#"<!doctype html><html><head><title>Your bank</title></head><body>
<h1>Your bank</h1><p>Confirm this payment in your banking app.</p>
<button>Cancel</button>
</body></html>"#;

async fn shop() -> u16 {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        loop {
            let (mut s, _) = listener.accept().await.unwrap();
            tokio::spawn(async move {
                let mut buf = vec![0u8; 8192];
                let n = s.read(&mut buf).await.unwrap_or(0);
                let head = String::from_utf8_lossy(&buf[..n]);
                let page = if head.starts_with("GET /card") {
                    CARD
                } else if head.starts_with("GET /bank") {
                    BANK
                } else {
                    CHECKOUT
                };
                let response = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{page}",
                    page.len()
                );
                let _ = s.write_all(response.as_bytes()).await;
            });
        }
    });
    port
}

fn ctx(db: &Db, scope: Scope, run_id: Uuid, call: &str) -> ToolCtx {
    ToolCtx {
        db: db.clone(),
        scope,
        run_id,
        step_id: Uuid::now_v7(),
        idempotency_key: format!("{run_id}:{call}"),
        cancel: CancellationToken::new(),
        embedder: None,
        envelope: env(),
        outside: false,
        plain: Default::default(),
    }
}

async fn card(db: &Db, scope: Scope) -> Uuid {
    let ws: Uuid = sqlx::query_scalar("SELECT id FROM workspaces WHERE created_by = $1")
        .bind(scope.user_id)
        .fetch_one(db.system())
        .await
        .unwrap();
    let mut tx = db.scoped(scope).await.unwrap();
    let fields = bragnan_vault::items::check_fields(
        SecretKind::Card,
        &json!({"number": "4111 1111 1111 1111", "expiry": "01/30", "cvc": "123", "holder": "Ada Lovelace"}),
    )
    .unwrap();
    let metadata = bragnan_vault::items::metadata_of(SecretKind::Card, None, &fields).unwrap();
    let new = NewSecret {
        workspace_id: ws,
        kind: SecretKind::Card,
        name: "Virtual card".into(),
        metadata,
        tags: vec![],
        fields: Zeroizing::new(serde_json::to_string(&fields).unwrap()),
        expires_at: None,
        rotate_after: None,
    };
    let meta = store::create(&mut tx, &env(), scope, new).await.unwrap();
    tx.commit().await.unwrap();
    meta.id
}

#[tokio::test]
async fn a_saved_card_pays_a_checkout_only_through_pay() {
    let db = fresh_db().await;
    let ada = seed(&db, Uuid::now_v7(), "ada@example.test", false).await;
    let visa = card(&db, ada).await;
    let port = shop().await;
    let rules = bragnan_net::proxy::Rules::parse("", &format!("localhost:{port}")).unwrap();
    let (client, _, _docker) = bragnan_sandbox::testing::controller_with(
        128,
        Some(Egress {
            rules: Arc::new(rules),
            container: None,
            subnets: Default::default(),
        }),
        true,
    )
    .await;
    let storage = std::env::temp_dir().join(format!("bragnan-pay-{}", Uuid::now_v7()));
    let registry = Registry::builtin().with_browser(Some(BrowserAccess {
        client: client.with_internet(true).with_browser(true),
        stores: Stores::new(env(), storage.clone()),
        limits: Limits {
            default_quota: None,
            scanning: false,
        },
    }));
    let run = run_job(&db, ada, "Buy ink").await.run_id;
    let call = |name: &'static str, key: &'static str, args: Value| {
        let tool = registry.get(name).unwrap().clone();
        let c = ctx(&db, ada, run, key);
        async move { tool.call(c, args).await }
    };
    let covered = |name: &'static str, key: &'static str, args: Value| {
        let tool = registry.get(name).unwrap().clone();
        let c = ctx(&db, ada, run, key);
        async move { tool.standing_approval(&c, &args).await }
    };
    let act = |key: &'static str, args: Value| call(browser::ACT, key, args);

    // Handing out a card and paying are asked every time.
    let find = json!({ "site": "localhost", "for": "payment" });
    let finder = registry.get(FIND_CREDENTIALS).unwrap();
    assert_eq!(for_call(finder.as_ref(), &find).risk, Risk::Critical);
    let pay_args = |amount: &str| {
        json!({ "action": "pay", "role": "button", "name": "Pay", "amount": amount,
                "currency": "EUR", "product": "Printer ink" })
    };
    let actor = registry.get(browser::ACT).unwrap();
    assert_eq!(for_call(actor.as_ref(), &pay_args("24.90")).risk, Risk::Critical);
    // Without a purchase rule, nothing is covered.
    assert!(!covered(FIND_CREDENTIALS, "find-0", find.clone()).await);

    call(
        browser::OPEN,
        "open",
        json!({ "url": format!("http://localhost:{port}/checkout") }),
    )
    .await
    .unwrap();
    let found = call(FIND_CREDENTIALS, "find", find.clone()).await.unwrap();
    assert!(found.content.contains("visa ending 1111"), "{}", found.content);
    assert!(!found.content.contains("4111111111111111"));
    let handle = found
        .content
        .split_whitespace()
        .find(|w| w.starts_with("vh_"))
        .unwrap()
        .to_owned();

    // The card's fields are in the provider's frame; the model never sees their values.
    for (field, name) in [("number", "Card number"), ("expiry", "Expiry"), ("cvc", "CVC")] {
        let out = act(
            "fill",
            json!({ "action": "type", "role": "textbox", "name": name, "secret": { "handle": handle, "field": field } }),
        )
        .await
        .unwrap();
        assert!(
            out.content.starts_with(&format!("Filled in the card's {field}")),
            "{}",
            out.content
        );
    }
    // A card is never submitted by a keystroke.
    let e = act(
        "submit",
        json!({ "action": "type", "role": "textbox", "name": "CVC", "submit": true, "secret": { "handle": handle, "field": "cvc" } }),
    )
    .await
    .unwrap_err();
    assert!(matches!(e, ToolError::Invalid(_)), "{e:?}");
    let read = call(browser::READ, "read", json!({})).await.unwrap().content;
    assert!(read.contains("Card number"), "{read}");
    // The address of the page is in it, and its port can hold the first digits of the card, such as 41111.
    for hidden in ["411111", "4111 1", "01/30"] {
        assert!(!read.contains(hidden), "{read}");
    }
    assert!(read.contains("[hidden]"), "{read}");
    assert!(call(browser::SCREENSHOT, "shot", json!({})).await.is_err());
    // Only `pay` may click now.
    let e = act(
        "click",
        json!({ "action": "click", "role": "button", "name": "Pay" }),
    )
    .await
    .unwrap_err();
    assert!(format!("{e:?}").contains("`pay`"), "{e:?}");

    // The page must show the amount paid.
    let e = act("pay-wrong", pay_args("19.90")).await.unwrap_err();
    assert!(format!("{e:?}").contains("does not show this amount"), "{e:?}");

    // A rule for this shop and product covers this amount, not more, nor a product the page
    // does not show.
    sqlx::query(
        "INSERT INTO purchase_rules (id, tenant_id, user_id, merchant, product, max_amount, currency)
         VALUES ($1, $2, $3, 'localhost', 'printer ink', 3000, 'EUR')",
    )
    .bind(Uuid::now_v7())
    .bind(ada.tenant_id)
    .bind(ada.user_id)
    .execute(db.system())
    .await
    .unwrap();
    assert!(covered(FIND_CREDENTIALS, "find-1", find.clone()).await);
    assert!(
        covered(
            browser::ACT,
            "fill-1",
            json!({ "action": "type", "role": "textbox", "name": "CVC", "secret": { "handle": handle, "field": "cvc" } })
        )
        .await
    );
    assert!(!covered(browser::ACT, "pay-not-shown", pay_args("25.90")).await);
    assert!(covered(browser::ACT, "pay", pay_args("24.90")).await);

    // Paid; the bank asks the person to confirm, and the assistant waits for them.
    let out = act("pay", pay_args("24,90")).await.unwrap();
    assert!(out.content.contains("browser_handover"), "{}", out.content);
    let e = act(
        "cancel",
        json!({ "action": "click", "role": "button", "name": "Cancel" }),
    )
    .await
    .unwrap_err();
    assert!(format!("{e:?}").contains("browser_handover"), "{e:?}");

    let mut tx = db.scoped(ada).await.unwrap();
    let list = purchases::attempts(&mut tx, 10).await.unwrap();
    tx.commit().await.unwrap();
    let status = |key: &str| {
        list.iter()
            .find(|a| a.call_key == format!("{run}:{key}"))
            .map(|a| (a.status.clone(), a.by_rule, a.amount.clone()))
    };
    assert_eq!(
        status("pay"),
        Some(("bank_confirmation".into(), true, "24.90".into()))
    );
    assert_eq!(status("pay-wrong").map(|s| s.0), Some("failed".into()));
    assert_eq!(status("pay-not-shown").map(|s| s.0), Some("asked".into()));
    // The payment knows its card: the one filled on this site.
    let paid = list.iter().find(|a| a.call_key == format!("{run}:pay")).unwrap();
    assert_eq!(paid.card_id, Some(visa));

    // A daily limit on the card: another payment over it is refused before anyone is asked, and
    // recorded; within it, the rule still covers.
    let mut tx = db.scoped(ada).await.unwrap();
    bragnan_agent::card_limits::set(
        &mut tx,
        ada,
        visa,
        bragnan_agent::card_limits::NewLimits {
            currency: "EUR".into(),
            day: Some("40".into()),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let refused = actor
        .refusal(&ctx(&db, ada, run, "pay-again"), &pay_args("24.90"))
        .await
        .expect("over the daily limit");
    assert!(refused.told.contains("40.00 EUR per day"), "{}", refused.told);
    assert!(
        actor
            .refusal(&ctx(&db, ada, run, "pay-small"), &pay_args("15"))
            .await
            .is_none()
    );
    let mut tx = db.scoped(ada).await.unwrap();
    let list = purchases::attempts(&mut tx, 10).await.unwrap();
    tx.commit().await.unwrap();
    let again = list
        .iter()
        .find(|a| a.call_key == format!("{run}:pay-again"))
        .unwrap();
    assert_eq!(
        (again.status.as_str(), again.reason.as_deref()),
        ("failed", Some("card_limit"))
    );

    call(browser::CLOSE, "close", json!({})).await.unwrap();
    let _ = std::fs::remove_dir_all(storage);
}
