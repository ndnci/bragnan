//! Stripe Issuing (US, UK, EEA): virtual cards of a cardholder the person made in their Stripe
//! dashboard, cancelled after one payment, with an all-time spending limit
//! (https://docs.stripe.com/api/issuing/cards/create). The secret or restricted key goes as a
//! bearer token; bodies are form-encoded. Stripe gives the number and code of a virtual card on
//! "retrieve a card" with `expand[]=number&expand[]=cvc`.

use serde_json::Value;
use zeroize::Zeroizing;

use crate::http::{self, Ctx, Request, card_number, cvc, month, segment, wipe, year};
use crate::{Account, BoxFuture, Card, Created, Details, Failure, Issuer, Kind, Secrets, Spec, State};

/// The API version these requests are written for.
pub const API_VERSION: &str = "2026-12-16.endive";
/// The currencies Stripe issues cards in.
const CURRENCIES: [&str; 3] = ["USD", "EUR", "GBP"];

pub struct Stripe {
    ctx: Ctx,
    secrets: Secrets,
}

fn message(body: &Value) -> Option<String> {
    body["error"]["message"].as_str().map(str::to_owned)
}

fn state(s: &str) -> State {
    match s {
        "active" => State::Active,
        "inactive" => State::Frozen,
        "canceled" => State::Closed,
        _ => State::Pending,
    }
}

fn card(v: &Value) -> Result<Card, Failure> {
    Ok(Card {
        id: v["id"].as_str().ok_or(Failure::InvalidResponse)?.to_owned(),
        last4: v["last4"].as_str().unwrap_or_default().to_owned(),
        exp_month: month(&v["exp_month"]),
        exp_year: year(&v["exp_year"]),
        state: state(v["status"].as_str().unwrap_or_default()),
    })
}

impl Stripe {
    pub(crate) fn new(ctx: Ctx, secrets: Secrets) -> Stripe {
        Stripe { ctx, secrets }
    }

    async fn call(
        &self,
        method: bragnan_net::reqwest::Method,
        path: &str,
        form: Option<&[(&str, &str)]>,
        idempotency: Option<&str>,
    ) -> Result<Value, Failure> {
        let auth = Zeroizing::new(format!("Bearer {}", self.secrets.credential("secret_key")?));
        let mut req = Request::default()
            .header("authorization", &auth)
            .header("stripe-version", API_VERSION);
        if let Some(k) = idempotency {
            req = req.header("idempotency-key", k);
        }
        if let Some(f) = form {
            req = req.form(f);
        }
        self.ctx.send(method, path, req).await?.checked(message)
    }

    async fn set_status(&self, id: &str, to: &str) -> Result<(), Failure> {
        let path = format!("/v1/issuing/cards/{}", segment(id)?);
        self.call(http::post(), &path, Some(&[("status", to)]), None)
            .await
            .map(drop)
    }
}

impl Issuer for Stripe {
    fn kind(&self) -> Kind {
        Kind::StripeIssuing
    }

    fn check(&mut self) -> BoxFuture<'_, Result<Account, Failure>> {
        Box::pin(async move {
            let holder = self.secrets.credential("cardholder")?.to_owned();
            let path = format!("/v1/issuing/cardholders/{}", segment(&holder)?);
            let v = self.call(http::get(), &path, None, None).await?;
            if v["status"].as_str() != Some("active") {
                return Err(Failure::Rejected("The cardholder is not active.".into()));
            }
            Ok(Account {
                name: v["name"].as_str().map(|s| s.chars().take(100).collect()),
                currencies: CURRENCIES.iter().map(|c| (*c).to_owned()).collect(),
            })
        })
    }

    fn create<'a>(&'a mut self, spec: &'a Spec) -> BoxFuture<'a, Result<Created, Failure>> {
        Box::pin(async move {
            if !CURRENCIES.contains(&spec.currency.as_str()) {
                return Err(Failure::Unsupported);
            }
            let holder = self.secrets.credential("cardholder")?.to_owned();
            let currency = spec.currency.to_lowercase();
            let amount = spec.amount.to_string();
            let label: String = spec.label.chars().take(400).collect();
            let form = [
                ("cardholder", holder.as_str()),
                ("currency", currency.as_str()),
                ("type", "virtual"),
                ("status", "active"),
                ("spending_controls[spending_limits][0][amount]", amount.as_str()),
                ("spending_controls[spending_limits][0][interval]", "all_time"),
                ("lifecycle_controls[cancel_after][payment_count]", "1"),
                ("metadata[bragnan]", label.as_str()),
            ];
            let v = self
                .call(
                    http::post(),
                    "/v1/issuing/cards",
                    Some(&form),
                    Some(&spec.idempotency_key),
                )
                .await?;
            Ok(Created::Card(card(&v)?))
        })
    }

    fn details<'a>(&'a mut self, id: &'a str) -> BoxFuture<'a, Result<Details, Failure>> {
        Box::pin(async move {
            let path = format!("/v1/issuing/cards/{}?expand[]=number&expand[]=cvc", segment(id)?);
            let mut v = self.call(http::get(), &path, None, None).await?;
            let details = (|| {
                Some(Details {
                    number: card_number(&v["number"])?,
                    cvc: cvc(&v["cvc"])?,
                    exp_month: month(&v["exp_month"])?,
                    exp_year: year(&v["exp_year"])?,
                    holder: v["cardholder"]["name"].as_str().map(str::to_owned),
                })
            })();
            wipe(&mut v);
            details.ok_or(Failure::Forbidden)
        })
    }

    fn get<'a>(&'a mut self, id: &'a str) -> BoxFuture<'a, Result<Card, Failure>> {
        Box::pin(async move {
            let path = format!("/v1/issuing/cards/{}", segment(id)?);
            let v = self.call(http::get(), &path, None, None).await?;
            card(&v)
        })
    }

    fn freeze<'a>(&'a mut self, id: &'a str) -> BoxFuture<'a, Result<(), Failure>> {
        Box::pin(self.set_status(id, "inactive"))
    }

    fn close<'a>(&'a mut self, id: &'a str) -> BoxFuture<'a, Result<(), Failure>> {
        Box::pin(self.set_status(id, "canceled"))
    }

    fn secrets(&self) -> &Secrets {
        &self.secrets
    }

    fn changed(&self) -> bool {
        false
    }
}
