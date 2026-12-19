//! Airwallex Issuing (AU, CA, EU, HK, SG, UK, US…): non-personalized virtual cards for one
//! successful payment, with an all-time limit, closing on their own after the purchase
//! (https://www.airwallex.com/docs/api/issuing/cards). The client id and API key are exchanged for
//! a token valid 30 minutes, kept in the connection's state and reused until it is near its end.
//! Airwallex gives the number of a non-personalized virtual card to the server that made it.

use serde_json::{Value, json};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use zeroize::Zeroizing;

use crate::http::{self, Ctx, Request, card_number, cvc, month, segment, wipe, year};
use crate::{Account, BoxFuture, Card, Created, Details, Failure, Issuer, Kind, Secrets, Spec, State, last4};

pub struct Airwallex {
    ctx: Ctx,
    secrets: Secrets,
    changed: bool,
}

fn message(body: &Value) -> Option<String> {
    body["message"].as_str().map(str::to_owned)
}

fn state(s: &str) -> State {
    match s {
        "ACTIVE" => State::Active,
        "INACTIVE" => State::Frozen,
        "PENDING" => State::Pending,
        _ => State::Closed,
    }
}

fn card(v: &Value) -> Result<Card, Failure> {
    Ok(Card {
        id: v["card_id"].as_str().ok_or(Failure::InvalidResponse)?.to_owned(),
        last4: last4(v["card_number"].as_str().unwrap_or_default()),
        exp_month: None,
        exp_year: None,
        state: state(v["card_status"].as_str().unwrap_or_default()),
    })
}

/// A token is reused until five minutes before its end.
const MARGIN: time::Duration = time::Duration::minutes(5);

impl Airwallex {
    pub(crate) fn new(ctx: Ctx, secrets: Secrets) -> Airwallex {
        Airwallex {
            ctx,
            secrets,
            changed: false,
        }
    }

    /// The access token: the kept one while it is valid, a new one otherwise.
    async fn token(&mut self) -> Result<Zeroizing<String>, Failure> {
        let now = OffsetDateTime::now_utc();
        if let (Some(t), Some(until)) = (self.secrets.state("token"), self.secrets.state("token_until"))
            && OffsetDateTime::parse(until, &Rfc3339).is_ok_and(|u| u - MARGIN > now)
        {
            return Ok(Zeroizing::new(t.to_owned()));
        }
        let id = self.secrets.credential("client_id")?.to_owned();
        let key = Zeroizing::new(self.secrets.credential("api_key")?.to_owned());
        let req = Request::default()
            .header("x-client-id", &id)
            .header("x-api-key", &key);
        let mut v = self
            .ctx
            .send(http::post(), "/api/v1/authentication/login", req)
            .await?
            .checked(message)?;
        let token = Zeroizing::new(v["token"].as_str().ok_or(Failure::InvalidResponse)?.to_owned());
        // The token's end as Airwallex says it, or thirty minutes from now.
        let until = v["expires_at"]
            .as_str()
            .and_then(|s| OffsetDateTime::parse(s, &Rfc3339).ok())
            .unwrap_or(now + time::Duration::minutes(30));
        wipe(&mut v);
        self.secrets.set_state("token", token.as_str());
        self.secrets
            .set_state("token_until", until.format(&Rfc3339).unwrap_or_default());
        self.changed = true;
        Ok(token)
    }

    async fn call(
        &mut self,
        method: bragnan_net::reqwest::Method,
        path: &str,
        body: Option<&Value>,
    ) -> Result<Value, Failure> {
        let token = self.token().await?;
        let auth = Zeroizing::new(format!("Bearer {}", token.as_str()));
        let mut req = Request::default().header("authorization", &auth);
        if let Some(b) = body {
            req = req.json(b);
        }
        let reply = self.ctx.send(method, path, req).await?;
        if reply.status == 401 {
            // A token Airwallex no longer takes: the next call logs in again.
            self.secrets.set_state("token", "");
            self.changed = true;
        }
        reply.checked(message)
    }

    async fn set_status(&mut self, id: &str, to: &str) -> Result<(), Failure> {
        let path = format!("/api/v1/issuing/cards/{}/update", segment(id)?);
        self.call(http::post(), &path, Some(&json!({ "card_status": to })))
            .await
            .map(drop)
    }
}

impl Issuer for Airwallex {
    fn kind(&self) -> Kind {
        Kind::Airwallex
    }

    fn check(&mut self) -> BoxFuture<'_, Result<Account, Failure>> {
        Box::pin(async move {
            let holder = self.secrets.credential("cardholder_id")?.to_owned();
            let path = format!("/api/v1/issuing/cardholders/{}", segment(&holder)?);
            let v = self.call(http::get(), &path, None).await?;
            if v["status"].as_str() != Some("READY") {
                return Err(Failure::Rejected("The cardholder is not ready.".into()));
            }
            let name = v["individual"]["name"]
                .as_object()
                .map(|n| {
                    format!(
                        "{} {}",
                        n.get("first_name").and_then(Value::as_str).unwrap_or_default(),
                        n.get("last_name").and_then(Value::as_str).unwrap_or_default()
                    )
                    .trim()
                    .to_owned()
                })
                .filter(|n| !n.is_empty());
            if let Some(n) = &name {
                self.secrets.set_state("holder_name", n.clone());
                self.changed = true;
            }
            Ok(Account {
                name,
                currencies: vec![],
            })
        })
    }

    fn create<'a>(&'a mut self, spec: &'a Spec) -> BoxFuture<'a, Result<Created, Failure>> {
        Box::pin(async move {
            let holder = self.secrets.credential("cardholder_id")?.to_owned();
            // The name of who makes the card: the cardholder's, as read when connecting.
            let by = self
                .secrets
                .state("holder_name")
                .ok_or(Failure::InvalidCredentials("cardholder_id"))?
                .to_owned();
            let close = spec.until.date().to_string();
            let body = json!({
                "cardholder_id": holder,
                "created_by": by,
                "form_factor": "VIRTUAL",
                "is_personalized": false,
                "program": { "purpose": "COMMERCIAL" },
                "request_id": spec.idempotency_key,
                "activate_on_issue": true,
                "auto_close_date": close,
                "nick_name": spec.label.chars().take(40).collect::<String>(),
                "authorization_controls": {
                    "allowed_transaction_count": "SINGLE",
                    "transaction_limits": {
                        "currency": spec.currency,
                        "limits": [{ "amount": spec.amount as f64 / 100.0, "interval": "ALL_TIME" }],
                    },
                },
            });
            let v = self
                .call(http::post(), "/api/v1/issuing/cards/create", Some(&body))
                .await?;
            Ok(Created::Card(card(&v)?))
        })
    }

    fn details<'a>(&'a mut self, id: &'a str) -> BoxFuture<'a, Result<Details, Failure>> {
        Box::pin(async move {
            let path = format!("/api/v1/issuing/cards/{}/details", segment(id)?);
            let mut v = self.call(http::get(), &path, None).await?;
            let details = (|| {
                Some(Details {
                    number: card_number(&v["card_number"])?,
                    cvc: cvc(&v["cvv"])?,
                    exp_month: month(&v["expiry_month"])?,
                    exp_year: year(&v["expiry_year"])?,
                    holder: v["name_on_card"].as_str().map(str::to_owned),
                })
            })();
            wipe(&mut v);
            details.ok_or(Failure::Forbidden)
        })
    }

    fn get<'a>(&'a mut self, id: &'a str) -> BoxFuture<'a, Result<Card, Failure>> {
        Box::pin(async move {
            let path = format!("/api/v1/issuing/cards/{}", segment(id)?);
            let v = self.call(http::get(), &path, None).await?;
            card(&v)
        })
    }

    fn freeze<'a>(&'a mut self, id: &'a str) -> BoxFuture<'a, Result<(), Failure>> {
        Box::pin(self.set_status(id, "INACTIVE"))
    }

    fn close<'a>(&'a mut self, id: &'a str) -> BoxFuture<'a, Result<(), Failure>> {
        Box::pin(self.set_status(id, "CLOSED"))
    }

    fn secrets(&self) -> &Secrets {
        &self.secrets
    }

    fn changed(&self) -> bool {
        self.changed
    }
}
