//! Privacy.com (US): single-use cards with a spending limit, read with their number and code
//! (https://developers.privacy.com/docs/cards). An API key of a paid plan, sent as
//! `Authorization: api-key <key>`.

use serde_json::{Value, json};
use zeroize::Zeroizing;

use crate::http::{self, Ctx, Request, card_number, cvc, month, segment, wipe, year};
use crate::{Account, BoxFuture, Card, Created, Details, Failure, Issuer, Kind, Secrets, Spec, State};

pub struct Privacy {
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

pub(crate) fn card(v: &Value) -> Result<Card, Failure> {
    Ok(Card {
        id: v["token"].as_str().ok_or(Failure::InvalidResponse)?.to_owned(),
        last4: v["last_four"].as_str().unwrap_or_default().to_owned(),
        exp_month: month(&v["exp_month"]),
        exp_year: year(&v["exp_year"]),
        state: state(v["state"].as_str().unwrap_or_default()),
    })
}

impl Privacy {
    pub(crate) fn new(ctx: Ctx, secrets: Secrets) -> Privacy {
        Privacy { ctx, secrets }
    }

    async fn call(
        &self,
        method: bragnan_net::reqwest::Method,
        path: &str,
        body: Option<&Value>,
    ) -> Result<Value, Failure> {
        let auth = Zeroizing::new(format!("api-key {}", self.secrets.credential("api_key")?));
        let mut req = Request::default().header("authorization", &auth);
        if let Some(b) = body {
            req = req.json(b);
        }
        self.ctx.send(method, path, req).await?.checked(message)
    }

    async fn set_state(&self, id: &str, to: &str) -> Result<(), Failure> {
        let path = format!("/cards/{}", segment(id)?);
        self.call(http::patch(), &path, Some(&json!({ "state": to })))
            .await
            .map(drop)
    }
}

impl Issuer for Privacy {
    fn kind(&self) -> Kind {
        Kind::Privacy
    }

    fn check(&mut self) -> BoxFuture<'_, Result<Account, Failure>> {
        Box::pin(async move {
            self.call(http::get(), "/cards?page=1&page_size=1", None).await?;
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
            // A single-use card closes shortly after its first payment; its limit is for that one.
            let body = json!({
                "type": "SINGLE_USE",
                "memo": spec.label.chars().take(60).collect::<String>(),
                "spend_limit": spec.amount,
                "spend_limit_duration": "TRANSACTION",
                "state": "OPEN",
            });
            let mut v = self.call(http::post(), "/cards", Some(&body)).await?;
            let c = card(&v);
            wipe(&mut v);
            Ok(Created::Card(c?))
        })
    }

    fn details<'a>(&'a mut self, id: &'a str) -> BoxFuture<'a, Result<Details, Failure>> {
        Box::pin(async move {
            let path = format!("/cards/{}", segment(id)?);
            let mut v = self.call(http::get(), &path, None).await?;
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
            // Without them the key lacks the issuing access that reveals them.
            details.ok_or(Failure::Forbidden)
        })
    }

    fn get<'a>(&'a mut self, id: &'a str) -> BoxFuture<'a, Result<Card, Failure>> {
        Box::pin(async move {
            let path = format!("/cards/{}", segment(id)?);
            let mut v = self.call(http::get(), &path, None).await?;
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
