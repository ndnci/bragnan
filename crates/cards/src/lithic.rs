//! Lithic (US): single-use cards with a spending limit (https://docs.lithic.com/reference/postcards).
//! The API key goes as it is in `Authorization`; the API version is pinned. In production the card
//! number is only given to programs Lithic has found PCI compliant.

use serde_json::{Value, json};

use crate::http::{self, Ctx, Request, card_number, cvc, month, segment, wipe, year};
use crate::{Account, BoxFuture, Card, Created, Details, Failure, Issuer, Kind, Secrets, Spec, State};

/// The API version these requests are written for.
pub const API_VERSION: &str = "2026-07-01";

pub struct Lithic {
    ctx: Ctx,
    secrets: Secrets,
}

fn message(body: &Value) -> Option<String> {
    body["message"].as_str().map(str::to_owned)
}

fn state(s: &str) -> State {
    match s {
        "OPEN" => State::Active,
        "PAUSED" => State::Frozen,
        "CLOSED" => State::Closed,
        _ => State::Pending,
    }
}

fn card(v: &Value) -> Result<Card, Failure> {
    Ok(Card {
        id: v["token"].as_str().ok_or(Failure::InvalidResponse)?.to_owned(),
        last4: v["last_four"].as_str().unwrap_or_default().to_owned(),
        exp_month: month(&v["exp_month"]),
        exp_year: year(&v["exp_year"]),
        state: state(v["state"].as_str().unwrap_or_default()),
    })
}

impl Lithic {
    pub(crate) fn new(ctx: Ctx, secrets: Secrets) -> Lithic {
        Lithic { ctx, secrets }
    }

    async fn call(
        &self,
        method: bragnan_net::reqwest::Method,
        path: &str,
        body: Option<&Value>,
        idempotency: Option<&str>,
    ) -> Result<Value, Failure> {
        let key = self.secrets.credential("api_key")?;
        let mut req = Request::default()
            .header("authorization", key)
            .header("api-version", API_VERSION);
        if let Some(k) = idempotency {
            req = req.header("idempotency-key", k);
        }
        if let Some(b) = body {
            req = req.json(b);
        }
        self.ctx.send(method, path, req).await?.checked(message)
    }

    async fn set_state(&self, id: &str, to: &str) -> Result<(), Failure> {
        let path = format!("/v1/cards/{}", segment(id)?);
        self.call(http::patch(), &path, Some(&json!({ "state": to })), None)
            .await
            .map(drop)
    }
}

impl Issuer for Lithic {
    fn kind(&self) -> Kind {
        Kind::Lithic
    }

    fn check(&mut self) -> BoxFuture<'_, Result<Account, Failure>> {
        Box::pin(async move {
            self.call(http::get(), "/v1/cards?page_size=1", None, None)
                .await?;
            Ok(Account {
                name: None,
                currencies: vec!["USD".into()],
            })
        })
    }

    fn create<'a>(&'a mut self, spec: &'a Spec) -> BoxFuture<'a, Result<Created, Failure>> {
        Box::pin(async move {
            if spec.currency != "USD" {
                return Err(Failure::Unsupported);
            }
            // Closed upon its first successful authorization, which may not exceed the limit.
            let body = json!({
                "type": "SINGLE_USE",
                "memo": spec.label.chars().take(60).collect::<String>(),
                "spend_limit": spec.amount,
                "spend_limit_duration": "TRANSACTION",
                "state": "OPEN",
            });
            let mut v = self
                .call(
                    http::post(),
                    "/v1/cards",
                    Some(&body),
                    Some(&spec.idempotency_key),
                )
                .await?;
            let c = card(&v);
            wipe(&mut v);
            Ok(Created::Card(c?))
        })
    }

    fn details<'a>(&'a mut self, id: &'a str) -> BoxFuture<'a, Result<Details, Failure>> {
        Box::pin(async move {
            let path = format!("/v1/cards/{}", segment(id)?);
            let mut v = self.call(http::get(), &path, None, None).await?;
            let details = (|| {
                Some(Details {
                    number: card_number(&v["pan"])?,
                    cvc: cvc(&v["cvv"])?,
                    exp_month: month(&v["exp_month"])?,
                    exp_year: year(&v["exp_year"])?,
                    holder: None,
                })
            })();
            wipe(&mut v);
            // Lithic leaves them out for programs it has not found PCI compliant.
            details.ok_or(Failure::Forbidden)
        })
    }

    fn get<'a>(&'a mut self, id: &'a str) -> BoxFuture<'a, Result<Card, Failure>> {
        Box::pin(async move {
            let path = format!("/v1/cards/{}", segment(id)?);
            let mut v = self.call(http::get(), &path, None, None).await?;
            let c = card(&v);
            wipe(&mut v);
            c
        })
    }

    fn freeze<'a>(&'a mut self, id: &'a str) -> BoxFuture<'a, Result<(), Failure>> {
        Box::pin(self.set_state(id, "PAUSED"))
    }

    fn close<'a>(&'a mut self, id: &'a str) -> BoxFuture<'a, Result<(), Failure>> {
        Box::pin(self.set_state(id, "CLOSED"))
    }

    fn secrets(&self) -> &Secrets {
        &self.secrets
    }

    fn changed(&self) -> bool {
        false
    }
}
