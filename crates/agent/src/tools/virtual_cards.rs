//! `card_issue` (ADR-0079): a virtual card made at the person's card issuer for one purchase.
//!
//! The card's limit is the purchase's amount and it closes by itself after the run. The model gets
//! a vault handle, bound to this run and to the shop's site, that `browser_act` fills like a saved
//! card; the number is read from the issuer at that moment and never enters the prompt, the
//! transcript or the database. Asked every time unless a purchase rule of the person covers the
//! site and the amount. An issuer that wants its own approval (Qonto) is waited for here; one that
//! never gives the number to a server (Qonto, bunq) leaves the card for the person to fill in.

use std::sync::{Arc, LazyLock};
use std::time::Duration;

use bragnan_core::error::ErrorKind;
use bragnan_db::db_err;
use bragnan_providers::BoxFuture;
use bragnan_vault::broker::{self, Grant};
use bragnan_vault::issued::{self, IssuedCard, Outcome, Request};
use serde_json::{Value, json};

use super::{Effect, Risk, Tool, ToolCtx, ToolDef, ToolError, ToolOutput};
use crate::about::Account;
use crate::missing::{Missing, What};
use crate::purchases;

pub const CARD_ISSUE: &str = "card_issue";

/// How long the tool waits for the person to approve a card in their issuer's app.
const WAIT_APPROVAL: Duration = Duration::from_secs(150);
const POLL: Duration = Duration::from_secs(3);

pub fn all() -> Vec<Arc<dyn Tool>> {
    vec![Arc::new(CardIssue)]
}

struct CardIssue;

static DEF: LazyLock<ToolDef> = LazyLock::new(|| ToolDef {
    name: CARD_ISSUE,
    title: "Make a virtual card",
    description: "Makes a virtual card at the user's card issuer for one purchase on a site: its limit is \
                  the amount, it works for this purchase and closes by itself afterwards. Use it to pay \
                  when the user has connected a card issuer, rather than a saved card. You get a handle \
                  that browser_act fills (number, expiry, cvc, holder, billing address) on that site \
                  only; then pay with browser_act `pay`. You never see the number. Give the shop's host, \
                  the total to pay and its currency. Calling it again with the same arguments in this \
                  request gives back the same card.",
    parameters: json!({
        "type": "object",
        "properties": {
            "site": { "type": "string", "minLength": 1, "maxLength": 253, "description": "Host of the shop's checkout, e.g. shop.example.com." },
            "amount": { "type": "string", "pattern": "^[0-9]{1,12}([.,][0-9]{1,2})?$", "description": "The total to pay, e.g. 42.50." },
            "currency": { "type": "string", "pattern": "^[A-Za-z]{3}$", "description": "ISO 4217 code, e.g. EUR." }
        },
        "required": ["site", "amount", "currency"],
        "additionalProperties": false
    }),
    effect: Effect::External,
    risk: Risk::Critical,
    timeout: Duration::from_secs(180),
    internal: false,
    core: false,
});

/// The purchase a call asks a card for.
struct Wanted {
    site: String,
    amount: i64,
    currency: String,
}

fn wanted(args: &Value) -> Result<Wanted, ToolError> {
    let site = args["site"]
        .as_str()
        .and_then(purchases::merchant_host)
        .ok_or_else(|| ToolError::Invalid("site must be a host such as shop.example.com".into()))?;
    let amount = args["amount"]
        .as_str()
        .and_then(purchases::parse_amount)
        .ok_or_else(|| {
            ToolError::Invalid("amount must be a positive number with at most two decimals".into())
        })?;
    let currency = args["currency"]
        .as_str()
        .and_then(bragnan_core::reference::currency)
        .ok_or_else(|| {
            ToolError::Invalid("currency must be the ISO 4217 code of a currency in use, such as EUR".into())
        })?;
    Ok(Wanted {
        site,
        amount,
        currency,
    })
}

impl Wanted {
    /// One card per purchase of a request, whatever the retries and repeated calls.
    fn call_key(&self, ctx: &ToolCtx) -> String {
        format!("{}:{}:{}:{}", ctx.run_id, self.site, self.amount, self.currency)
    }

    fn amount(&self) -> String {
        format!("{} {}", purchases::format_amount(self.amount), self.currency)
    }
}

impl Tool for CardIssue {
    fn def(&self) -> &ToolDef {
        &DEF
    }

    fn approval_note<'a>(&'a self, _ctx: &'a ToolCtx, args: &'a Value) -> BoxFuture<'a, Option<String>> {
        Box::pin(async move {
            let w = wanted(args).ok()?;
            Some(format!(
                "A virtual card of {} for one purchase on {}, closed afterwards",
                w.amount(),
                w.site
            ))
        })
    }

    /// A purchase rule of the person for this site, currency and amount covers the card
    /// (ADR-0054); the payment itself is still checked by the rule when it is made.
    fn standing_approval<'a>(&'a self, ctx: &'a ToolCtx, args: &'a Value) -> BoxFuture<'a, bool> {
        Box::pin(async move {
            let Ok(w) = wanted(args) else {
                return false;
            };
            let Ok(mut tx) = ctx.db.scoped(ctx.scope).await else {
                return false;
            };
            let covered = purchases::covers(&mut tx, &w.site, &w.currency, w.amount)
                .await
                .unwrap_or(false);
            let _ = tx.commit().await;
            covered
        })
    }

    /// The card a crashed call asked for is found by its key: asking again gives it back.
    fn reconcile(&self, ctx: ToolCtx, args: Value) -> BoxFuture<'_, Result<Option<ToolOutput>, ToolError>> {
        Box::pin(async move { self.call(ctx, args).await.map(Some) })
    }

    fn call(&self, ctx: ToolCtx, args: Value) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let w = wanted(&args)?;
            let key = w.call_key(&ctx);
            let asked = issued::issue(
                &ctx.db,
                &ctx.envelope,
                ctx.scope,
                Request {
                    run_id: Some(ctx.run_id),
                    call_key: &key,
                    merchant: &w.site,
                    amount: w.amount,
                    currency: &w.currency,
                    issuer: None,
                },
            )
            .await;
            let mut outcome = match asked {
                Ok(o) => o,
                Err(e) => return refused(&w, e),
            };
            let started = tokio::time::Instant::now();
            while outcome.card.state == "approval" && started.elapsed() < WAIT_APPROVAL {
                tokio::select! {
                    () = ctx.cancel.cancelled() => return Err(ToolError::Failed("cancelled".into())),
                    () = tokio::time::sleep(POLL) => {}
                }
                outcome = match issued::resume(&ctx.db, &ctx.envelope, ctx.scope, outcome.card.id).await {
                    Ok(o) => o,
                    Err(e) => return refused(&w, e),
                };
            }
            answer(&ctx, &w, outcome).await
        })
    }
}

/// What the model is told when no card could be made: what to do instead, never a stack of codes.
fn refused(w: &Wanted, e: bragnan_core::error::Error) -> Result<ToolOutput, ToolError> {
    let content = match (e.kind, e.message.as_str()) {
        (ErrorKind::NotFound, "no_issuer") => {
            let missing = Missing::new(What::Account(Account::CardIssuer), "No card issuer is connected.");
            format!(
                "{} Or use a saved card (find_credentials for payment).",
                missing.told()
            )
        }
        (_, "issuer_not_ready") => "The user's card issuer is not ready: they should check it in Vault → \
                                     Payments. Use a saved card instead, or hand over the checkout."
            .to_owned(),
        (ErrorKind::Validation, _) => format!(
            "The user's card issuer does not make cards in {}. Use a saved card instead.",
            w.currency
        ),
        (_, message) => format!(
            "The card issuer did not make a card: {message}. Use a saved card instead, or hand over the checkout."
        ),
    };
    Ok(ToolOutput {
        content,
        summary: said!(
            "Could not get a virtual card for {amount} on {site}.",
            amount = w.amount(),
            site = w.site
        ),
        subject: None,
    })
}

async fn answer(ctx: &ToolCtx, w: &Wanted, o: Outcome) -> Result<ToolOutput, ToolError> {
    let Outcome { card, reveals_number } = o;
    let IssuedCard {
        issuer,
        last4,
        state,
        secret_id,
        ..
    } = &card;
    let ending = last4.as_deref().unwrap_or("?");
    let made = format!(
        "Virtual card ending {ending} from {issuer}, for {} on {}",
        w.amount(),
        w.site
    );
    let content = match (state.as_str(), secret_id) {
        ("approval", _) => {
            return Ok(ToolOutput {
                content: format!(
                    "The user has to approve this card in their {issuer} app, and has not yet. Tell them, \
                     then call card_issue again with the same arguments to continue."
                ),
                summary: said!(
                    "Waiting for the user to approve a virtual card for {site}.",
                    site = w.site
                ),
                subject: None,
            });
        }
        ("active", Some(secret_id)) if reveals_number => {
            let mut tx = ctx.db.scoped(ctx.scope).await?;
            let handle = broker::issue(
                &mut tx,
                ctx.scope,
                Grant {
                    secret_id: *secret_id,
                    run_id: ctx.run_id,
                    tool: super::browser::ACT,
                    site: &w.site,
                    ttl: broker::DEFAULT_TTL,
                },
            )
            .await?;
            tx.commit().await.map_err(db_err)?;
            format!(
                "{made}, usable once and closed after this request. Handle {}: fill number, expiry, cvc, \
                 holder or the billing address with browser_act on {}, then pay with browser_act pay.",
                handle.as_str(),
                w.site
            )
        }
        ("active", Some(_)) => format!(
            "{made}. Bragnan cannot read this issuer's card numbers: hand the checkout over to the user \
             (browser_handover) so they fill the card in from their {issuer} app, then pay."
        ),
        _ => format!(
            "The card from {issuer} for {} is no longer usable ({state}). Use a saved card instead.",
            w.site
        ),
    };
    Ok(ToolOutput {
        content,
        summary: said!(
            "Got a virtual card ending {ending} for {amount} on {site}.",
            ending = ending,
            amount = w.amount(),
            site = w.site
        ),
        subject: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_purchase_is_read_from_its_arguments() {
        let w =
            wanted(&json!({"site": "https://Shop.example.com/cart", "amount": "42,5", "currency": "eur"}))
                .expect("a purchase");
        assert_eq!(
            (w.site.as_str(), w.amount, w.currency.as_str()),
            ("shop.example.com", 4250, "EUR")
        );
        assert!(wanted(&json!({"site": "shop.example.com", "amount": "0", "currency": "EUR"})).is_err());
        assert!(wanted(&json!({"site": "shop.example.com", "amount": "10", "currency": "EURO"})).is_err());
        assert!(wanted(&json!({"site": "localhost", "amount": "10", "currency": "EUR"})).is_err());
    }
}
