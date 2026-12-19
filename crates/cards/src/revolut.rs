//! Revolut Business (UK, EEA, US…): virtual team-member cards with a one-payment and an all-time
//! limit, terminated on their own at the end of their spending period
//! (https://developer.revolut.com/docs/business/business-api). An API key from the API Console
//! with the "Cards" and "Card sensitive details" permissions, sent as a bearer token. A key made
//! with an Ed25519 signing key signs every request: `Revolut-Api-Timestamp` and
//! `Revolut-Api-Signature`, over the timestamp, the method, the path from `/api`, the query and the
//! minified body.

use aws_lc_rs::signature::Ed25519KeyPair;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Value, json};
use time::OffsetDateTime;
use zeroize::Zeroizing;

use crate::http::{self, Ctx, Request, card_number, cvc, segment, wipe};
use crate::{
    Account, BoxFuture, Card, Created, Details, Failure, Issuer, Kind, Secrets, Settings, Spec, State,
    decimal,
};

pub struct Revolut {
    ctx: Ctx,
    secrets: Secrets,
    changed: bool,
}

fn message(body: &Value) -> Option<String> {
    body["message"].as_str().map(str::to_owned)
}

fn state(s: &str) -> State {
    match s {
        "active" => State::Active,
        "frozen" | "locked" => State::Frozen,
        "terminated" => State::Closed,
        _ => State::Pending,
    }
}

/// `MM/YYYY`.
fn expiry(v: &Value) -> Option<(u8, u16)> {
    let (m, y) = v.as_str()?.split_once('/')?;
    let m: u8 = m.parse().ok().filter(|m| (1..=12).contains(m))?;
    let y: u16 = y.parse().ok().filter(|y| (2000..=2199).contains(y))?;
    Some((m, y))
}

fn card(v: &Value) -> Result<Card, Failure> {
    let exp = expiry(&v["expiry"]);
    Ok(Card {
        id: v["id"].as_str().ok_or(Failure::InvalidResponse)?.to_owned(),
        last4: v["last_digits"].as_str().unwrap_or_default().to_owned(),
        exp_month: exp.map(|e| e.0),
        exp_year: exp.map(|e| e.1),
        state: state(v["state"].as_str().unwrap_or_default()),
    })
}

/// The private signing key of a PEM (`PRIVATE KEY`, PKCS #8), when the person gave one.
fn signing_key(pem: &str) -> Result<Ed25519KeyPair, Failure> {
    let bad = Failure::InvalidCredentials("signing_key");
    let body: Zeroizing<String> = Zeroizing::new(
        pem.lines()
            .filter(|l| !l.starts_with("-----"))
            .collect::<String>()
            .split_whitespace()
            .collect(),
    );
    let der = Zeroizing::new(STANDARD.decode(body.as_bytes()).map_err(|_| bad.clone())?);
    Ed25519KeyPair::from_pkcs8(&der)
        .or_else(|_| Ed25519KeyPair::from_pkcs8_maybe_unchecked(&der))
        .map_err(|_| bad)
}

/// The signed message: timestamp, method, path, query (without `?`), minified body.
pub(crate) fn signed_message(timestamp: &str, method: &str, path: &str, query: &str, body: &str) -> String {
    format!("{timestamp}{method}{path}{query}{body}")
}

impl Revolut {
    pub(crate) fn new(ctx: Ctx, _settings: &Settings, _env: crate::Environment, secrets: Secrets) -> Revolut {
        Revolut {
            ctx,
            secrets,
            changed: false,
        }
    }

    async fn call(
        &self,
        method: bragnan_net::reqwest::Method,
        path: &str,
        body: Option<&Value>,
    ) -> Result<Value, Failure> {
        let auth = Zeroizing::new(format!("Bearer {}", self.secrets.credential("api_key")?));
        let minified = body.map(Value::to_string).unwrap_or_default();
        let mut stamp = String::new();
        let mut signature = String::new();
        if let Some(pem) = self
            .secrets
            .credentials
            .get("signing_key")
            .filter(|p| !p.trim().is_empty())
        {
            let key = signing_key(pem)?;
            let url = bragnan_net::Url::parse(&format!("{}{path}", self.ctx.base))
                .map_err(|_| Failure::NotAllowed)?;
            stamp = (OffsetDateTime::now_utc().unix_timestamp_nanos() / 1_000_000).to_string();
            let msg = signed_message(
                &stamp,
                method.as_str(),
                url.path(),
                url.query().unwrap_or_default(),
                &minified,
            );
            signature = STANDARD.encode(key.sign(msg.as_bytes()).as_ref());
        }
        let mut req = Request::default().header("authorization", &auth);
        if !signature.is_empty() {
            req = req
                .header("revolut-api-timestamp", &stamp)
                .header("revolut-api-signature", &signature);
        }
        if body.is_some() {
            req = req.raw("application/json", minified.into_bytes());
        }
        self.ctx.send(method, path, req).await?.checked(message)
    }

    /// The team member cards are made for: the id the person gave, or the one of their email.
    async fn holder(&mut self) -> Result<String, Failure> {
        let given = self.secrets.credential("holder")?.to_owned();
        if !given.contains('@') {
            return Ok(given);
        }
        if let Some(id) = self.secrets.state("holder_id") {
            return Ok(id.to_owned());
        }
        let members = self.call(http::get(), "/team-members?count=1000", None).await?;
        let id = members
            .as_array()
            .into_iter()
            .flatten()
            .find(|m| {
                m["email"]
                    .as_str()
                    .is_some_and(|e| e.eq_ignore_ascii_case(given.trim()))
            })
            .and_then(|m| m["id"].as_str())
            .ok_or(Failure::Rejected("No team member has this email.".into()))?
            .to_owned();
        self.secrets.set_state("holder_id", id.clone());
        self.changed = true;
        Ok(id)
    }

    async fn post_empty(&self, path: String) -> Result<(), Failure> {
        self.call(http::post(), &path, None).await.map(drop)
    }
}

impl Issuer for Revolut {
    fn kind(&self) -> Kind {
        Kind::RevolutBusiness
    }

    fn check(&mut self) -> BoxFuture<'_, Result<Account, Failure>> {
        Box::pin(async move {
            self.holder().await?;
            let accounts = self.call(http::get(), "/accounts", None).await?;
            let mut currencies: Vec<String> = accounts
                .as_array()
                .into_iter()
                .flatten()
                .filter(|a| a["state"].as_str() == Some("active"))
                .filter_map(|a| a["currency"].as_str().map(str::to_owned))
                .collect();
            currencies.sort();
            currencies.dedup();
            Ok(Account {
                name: None,
                currencies,
            })
        })
    }

    fn create<'a>(&'a mut self, spec: &'a Spec) -> BoxFuture<'a, Result<Created, Failure>> {
        Box::pin(async move {
            let holder = self.holder().await?;
            let amount: f64 = decimal(spec.amount)
                .parse()
                .map_err(|_| Failure::InvalidResponse)?;
            let limit = json!({ "amount": amount, "currency": spec.currency });
            let today = OffsetDateTime::now_utc().date();
            let body = json!({
                "request_id": spec.idempotency_key.chars().take(40).collect::<String>(),
                "virtual": true,
                "holder_id": holder,
                "label": spec.label.chars().take(30).collect::<String>(),
                "spending_limits": { "single": limit, "all_time": limit },
                "spending_period": {
                    "start_date": today.to_string(),
                    "end_date": spec.until.date().max(today).to_string(),
                    "end_date_action": "terminate",
                },
            });
            let v = self.call(http::post(), "/cards", Some(&body)).await?;
            Ok(Created::Card(card(&v)?))
        })
    }

    fn details<'a>(&'a mut self, id: &'a str) -> BoxFuture<'a, Result<Details, Failure>> {
        Box::pin(async move {
            let path = format!("/cards/{}/sensitive-details", segment(id)?);
            let mut v = self.call(http::get(), &path, None).await?;
            let details = (|| {
                let (exp_month, exp_year) = expiry(&v["expiry"])?;
                Some(Details {
                    number: card_number(&v["pan"])?,
                    cvc: cvc(&v["cvv"])?,
                    exp_month,
                    exp_year,
                    holder: None,
                })
            })();
            wipe(&mut v);
            details.ok_or(Failure::InvalidResponse)
        })
    }

    fn get<'a>(&'a mut self, id: &'a str) -> BoxFuture<'a, Result<Card, Failure>> {
        Box::pin(async move {
            let path = format!("/cards/{}", segment(id)?);
            let v = self.call(http::get(), &path, None).await?;
            card(&v)
        })
    }

    fn freeze<'a>(&'a mut self, id: &'a str) -> BoxFuture<'a, Result<(), Failure>> {
        Box::pin(async move { self.post_empty(format!("/cards/{}/freeze", segment(id)?)).await })
    }

    fn close<'a>(&'a mut self, id: &'a str) -> BoxFuture<'a, Result<(), Failure>> {
        Box::pin(async move {
            let path = format!("/cards/{}", segment(id)?);
            self.call(http::delete(), &path, None).await.map(drop)
        })
    }

    fn secrets(&self) -> &Secrets {
        &self.secrets
    }

    fn changed(&self) -> bool {
        self.changed
    }
}
