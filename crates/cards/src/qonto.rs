//! Qonto (FR, DE, IT, ES): flash cards, a virtual card with a lifetime limit that expires on a
//! given day (https://docs.qonto.com/api-reference/business-api/cards/create-a-card). The person
//! registers an app in Qonto's Developer Portal and allows it through OAuth; tokens last an hour
//! and the refresh token rotates. Creating a card is a sensitive action: Qonto answers 428 with an
//! SCA session the person approves in their Qonto app, then the same request is sent again with
//! that session. Qonto never gives a card's number to a server (only inside its own page, to the
//! cardholder), so a Qonto card is filled in by the person.

use serde_json::{Value, json};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use zeroize::Zeroizing;

use crate::http::{self, Ctx, Request, segment, wipe};
use crate::{
    Account, BoxFuture, Card, Created, Details, Environment, Failure, Issuer, Kind, Secrets, Settings, Spec,
    State, last4, whole_units_up,
};

/// What Bragnan asks Qonto for: cards, the organization and the person's membership, and a
/// refresh token.
pub const SCOPES: &str = "card.read card.write organization.read membership.read offline_access";

pub struct Qonto {
    ctx: Ctx,
    /// Qonto's sign-in host.
    oauth: String,
    callback: String,
    env: Environment,
    secrets: Secrets,
    changed: bool,
}

fn message(body: &Value) -> Option<String> {
    body["errors"][0]["detail"]
        .as_str()
        .or_else(|| body["message"].as_str())
        .map(str::to_owned)
}

fn state(s: &str) -> State {
    match s {
        "live" => State::Active,
        "paused" | "onhold" => State::Frozen,
        "pending" | "shipped_lost" => State::Pending,
        _ => State::Closed,
    }
}

fn card(v: &Value) -> Result<Card, Failure> {
    let digits = v["last_digits"]
        .as_str()
        .map(str::to_owned)
        .unwrap_or_else(|| last4(v["mask_pan"].as_str().unwrap_or_default()));
    Ok(Card {
        id: v["id"].as_str().ok_or(Failure::InvalidResponse)?.to_owned(),
        last4: digits,
        exp_month: http::month(&v["exp_month"]),
        exp_year: http::year(&v["exp_year"]),
        state: state(v["status"].as_str().unwrap_or_default()),
    })
}

/// The SCA session's token, wherever the 428 answer puts it.
fn sca_token(v: &Value) -> Option<String> {
    match v {
        Value::Object(m) => m
            .get("sca_session_token")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .or_else(|| m.values().find_map(sca_token)),
        Value::Array(a) => a.iter().find_map(sca_token),
        _ => None,
    }
}

/// A token is renewed five minutes before its end.
const MARGIN: time::Duration = time::Duration::minutes(5);

impl Qonto {
    pub(crate) fn new(ctx: Ctx, settings: &Settings, env: Environment, secrets: Secrets) -> Qonto {
        Qonto {
            ctx,
            oauth: settings.web(Kind::Qonto, env).unwrap_or_default(),
            callback: settings.callback_url(),
            env,
            secrets,
            changed: false,
        }
    }

    /// The sandbox's header, on every sandbox request.
    fn staging<'a>(&'a self, req: Request<'a>) -> Result<Request<'a>, Failure> {
        Ok(match self.env {
            Environment::Sandbox => {
                req.header("x-qonto-staging-token", self.secrets.credential("staging_token")?)
            }
            Environment::Live => req,
        })
    }

    async fn tokens(&mut self, grant: &[(&str, &str)]) -> Result<(), Failure> {
        let id = self.secrets.credential("client_id")?.to_owned();
        let secret = Zeroizing::new(self.secrets.credential("client_secret")?.to_owned());
        let mut form: Vec<(&str, &str)> = grant.to_vec();
        form.push(("client_id", &id));
        form.push(("client_secret", &secret));
        form.push(("redirect_uri", &self.callback));
        let req = self.staging(Request::default())?.form(&form);
        let url = format!("{}/oauth2/token", self.oauth);
        let reply = self.ctx.send_to(http::post(), &url, req).await?;
        if reply.status == 400 || reply.status == 401 {
            // An unknown, used or expired code or refresh token.
            return Err(Failure::Unauthorized);
        }
        let mut v = reply.checked(message)?;
        let access = v["access_token"]
            .as_str()
            .ok_or(Failure::InvalidResponse)?
            .to_owned();
        let until =
            OffsetDateTime::now_utc() + time::Duration::seconds(v["expires_in"].as_i64().unwrap_or(3600));
        self.secrets.set_state("access_token", access);
        self.secrets
            .set_state("access_until", until.format(&Rfc3339).unwrap_or_default());
        if let Some(r) = v["refresh_token"].as_str() {
            self.secrets.set_state("refresh_token", r);
        }
        wipe(&mut v);
        self.changed = true;
        Ok(())
    }

    async fn access(&mut self) -> Result<Zeroizing<String>, Failure> {
        let now = OffsetDateTime::now_utc();
        let fresh = self
            .secrets
            .state("access_until")
            .and_then(|u| OffsetDateTime::parse(u, &Rfc3339).ok())
            .is_some_and(|u| u - MARGIN > now);
        if !fresh || self.secrets.state("access_token").is_none() {
            let refresh = Zeroizing::new(
                self.secrets
                    .state("refresh_token")
                    .ok_or(Failure::Unauthorized)?
                    .to_owned(),
            );
            self.tokens(&[("grant_type", "refresh_token"), ("refresh_token", &refresh)])
                .await?;
        }
        Ok(Zeroizing::new(
            self.secrets.state("access_token").unwrap_or_default().to_owned(),
        ))
    }

    async fn send(
        &mut self,
        method: bragnan_net::reqwest::Method,
        path: &str,
        body: Option<&Value>,
        extra: &[(&'static str, &str)],
    ) -> Result<http::Reply, Failure> {
        let token = self.access().await?;
        let auth = Zeroizing::new(format!("Bearer {}", token.as_str()));
        let mut req = self.staging(Request::default().header("authorization", &auth))?;
        for (k, v) in extra {
            req = req.header(k, v);
        }
        if let Some(b) = body {
            req = req.json(b);
        }
        self.ctx.send(method, path, req).await
    }

    async fn call(&mut self, method: bragnan_net::reqwest::Method, path: &str) -> Result<Value, Failure> {
        self.send(method, path, None, &[]).await?.checked(message)
    }

    /// The person's membership, the organization and its main account: what a card is made with.
    async fn context(&mut self) -> Result<(String, String, String), Failure> {
        if let (Some(m), Some(o), Some(a)) = (
            self.secrets.state("membership_id"),
            self.secrets.state("organization_id"),
            self.secrets.state("bank_account_id"),
        ) {
            return Ok((m.to_owned(), o.to_owned(), a.to_owned()));
        }
        let membership = self.call(http::get(), "/v2/membership").await?;
        let m = membership["membership"]["id"]
            .as_str()
            .ok_or(Failure::InvalidResponse)?
            .to_owned();
        let org = self.call(http::get(), "/v2/organization").await?;
        let o = org["organization"]["id"]
            .as_str()
            .ok_or(Failure::InvalidResponse)?
            .to_owned();
        let accounts = org["organization"]["bank_accounts"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        let a = accounts
            .iter()
            .filter(|a| a["status"].as_str() == Some("active") && a["currency"].as_str() == Some("EUR"))
            .find(|a| a["main"].as_bool() == Some(true))
            .or_else(|| accounts.iter().find(|a| a["status"].as_str() == Some("active")))
            .and_then(|a| a["id"].as_str())
            .ok_or(Failure::Rejected(
                "The organization has no active account.".into(),
            ))?
            .to_owned();
        self.secrets.set_state("membership_id", m.clone());
        self.secrets.set_state("organization_id", o.clone());
        self.secrets.set_state("bank_account_id", a.clone());
        self.changed = true;
        Ok((m, o, a))
    }

    async fn body(&mut self, spec: &Spec) -> Result<Value, Failure> {
        let (membership, organization, account) = self.context().await?;
        Ok(json!({ "card": {
            "card_level": "flash",
            // Whole euros, from 5: the card never spends more than this in its life.
            "payment_lifespan_limit": whole_units_up(spec.amount).max(5),
            "pre_expires_at": spec.until.format(&Rfc3339).map_err(|_| Failure::InvalidResponse)?,
            "holder_id": membership,
            "initiator_id": membership,
            "organization_id": organization,
            "bank_account_id": account,
        }}))
    }

    /// The approval method: the person's paired device; the sandbox's mock, decided through
    /// Qonto's mock endpoints.
    fn preference(&self) -> &'static str {
        match self.env {
            Environment::Live => "paired-device",
            Environment::Sandbox => "mock",
        }
    }

    async fn post_card(&mut self, spec: &Spec, sca: Option<&str>) -> Result<Created, Failure> {
        if spec.currency != "EUR" {
            return Err(Failure::Unsupported);
        }
        let body = self.body(spec).await?;
        let key = spec.idempotency_key.clone();
        let pref = self.preference();
        let mut extra: Vec<(&'static str, &str)> = vec![
            ("x-qonto-idempotency-key", &key),
            ("x-qonto-2fa-preference", pref),
        ];
        if let Some(t) = sca {
            extra.push(("x-qonto-sca-session-token", t));
        }
        let reply = self.send(http::post(), "/v2/cards", Some(&body), &extra).await?;
        match reply.status {
            428 => match sca_token(&reply.body) {
                Some(token) => Ok(Created::Approval { token }),
                // No paired device: the person has to set one up in Qonto first.
                None => Err(Failure::Rejected(http::short(
                    message(&reply.body).as_deref().unwrap_or("Approval needed"),
                ))),
            },
            412 => Err(Failure::Denied),
            _ => {
                let v = reply.checked(message)?;
                Ok(Created::Card(card(&v["card"])?))
            }
        }
    }

    async fn set(&mut self, id: &str, action: &str) -> Result<(), Failure> {
        let path = format!("/v2/cards/{}/{action}", segment(id)?);
        self.send(http::put(), &path, None, &[])
            .await?
            .checked(message)
            .map(drop)
    }
}

impl Issuer for Qonto {
    fn kind(&self) -> Kind {
        Kind::Qonto
    }

    fn sign_in_url(&self, state: &str) -> Result<String, Failure> {
        let id = self.secrets.credential("client_id")?;
        let mut url = bragnan_net::Url::parse(&format!("{}/oauth2/auth", self.oauth))
            .map_err(|_| Failure::NotAllowed)?;
        url.query_pairs_mut()
            .append_pair("client_id", id)
            .append_pair("redirect_uri", &self.callback)
            .append_pair("scope", SCOPES)
            .append_pair("response_type", "code")
            .append_pair("state", state);
        Ok(url.to_string())
    }

    fn signed_in<'a>(&'a mut self, code: &'a str) -> BoxFuture<'a, Result<(), Failure>> {
        Box::pin(async move {
            self.tokens(&[("grant_type", "authorization_code"), ("code", code)])
                .await
        })
    }

    fn check(&mut self) -> BoxFuture<'_, Result<Account, Failure>> {
        Box::pin(async move {
            self.context().await?;
            let org = self.call(http::get(), "/v2/organization").await?;
            Ok(Account {
                name: org["organization"]["legal_name"]
                    .as_str()
                    .or_else(|| org["organization"]["name"].as_str())
                    .map(|s| s.chars().take(100).collect()),
                currencies: vec!["EUR".into()],
            })
        })
    }

    fn create<'a>(&'a mut self, spec: &'a Spec) -> BoxFuture<'a, Result<Created, Failure>> {
        Box::pin(self.post_card(spec, None))
    }

    fn resume<'a>(&'a mut self, spec: &'a Spec, token: &'a str) -> BoxFuture<'a, Result<Created, Failure>> {
        Box::pin(async move {
            let base = match self.env {
                Environment::Live => "/v2/sca_sessions",
                Environment::Sandbox => "/v2/mocked_sca_sessions",
            };
            let path = format!("{base}/{}", segment(token)?);
            let v = self.call(http::get(), &path).await?;
            match v["result"].as_str() {
                Some("allow") => self.post_card(spec, Some(token)).await,
                Some("deny") => Err(Failure::Denied),
                _ if !v["canceled_at"].as_str().unwrap_or_default().is_empty() => Err(Failure::Denied),
                _ => Ok(Created::Approval {
                    token: token.to_owned(),
                }),
            }
        })
    }

    fn details<'a>(&'a mut self, _id: &'a str) -> BoxFuture<'a, Result<Details, Failure>> {
        Box::pin(async { Err(Failure::Unsupported) })
    }

    fn get<'a>(&'a mut self, id: &'a str) -> BoxFuture<'a, Result<Card, Failure>> {
        Box::pin(async move {
            let path = format!("/v2/cards?ids[]={}", segment(id)?);
            let v = self.call(http::get(), &path).await?;
            card(v["cards"].get(0).ok_or(Failure::NotFound)?)
        })
    }

    fn freeze<'a>(&'a mut self, id: &'a str) -> BoxFuture<'a, Result<(), Failure>> {
        Box::pin(self.set(id, "lock"))
    }

    fn close<'a>(&'a mut self, id: &'a str) -> BoxFuture<'a, Result<(), Failure>> {
        Box::pin(self.set(id, "discard"))
    }

    fn secrets(&self) -> &Secrets {
        &self.secrets
    }

    fn changed(&self) -> bool {
        self.changed
    }
}
