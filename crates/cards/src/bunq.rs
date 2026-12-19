//! bunq (EEA, personal and business accounts): a virtual Mastercard debit card per purchase, its
//! limit set to the amount, cancelled after (https://doc.bunq.com/api-reference/cards/card-debit).
//!
//! The person gives an API key made in their bunq app. On the first check Bragnan makes its own
//! RSA key pair, registers it (`POST /installation`), registers this server as a device with the
//! key (`POST /device-server`, bound to the address it calls from) and opens a session
//! (`POST /session-server`); the key pair, the installation token, bunq's public key and the
//! session are kept sealed in the connection. Every request with a body is signed
//! (`X-Bunq-Client-Signature`, RSA SHA-256 over the body); every successful answer after the
//! installation must carry bunq's signature over its body (`X-Bunq-Server-Signature`), checked with
//! bunq's key. bunq's public API never gives a card's full number, so a bunq card is filled in by
//! the person from their bunq app.

use aws_lc_rs::encoding::{AsDer, Pkcs8V1Der, PublicKeyX509Der};
use aws_lc_rs::rand::SystemRandom;
use aws_lc_rs::rsa::KeySize;
use aws_lc_rs::signature::{self, KeyPair, RSA_PKCS1_SHA256, RsaKeyPair, UnparsedPublicKey};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Value, json};
use time::Date;
use zeroize::Zeroizing;

use crate::http::{self, Ctx, Reply, Request};
use crate::{
    Account, BoxFuture, Card, Created, Details, Environment, Failure, Issuer, Kind, Secrets, Spec, State,
};

pub struct Bunq {
    ctx: Ctx,
    secrets: Secrets,
    changed: bool,
    /// Whether the session was opened during this call (not opened again on a refusal).
    fresh_session: bool,
}

fn message(body: &Value) -> Option<String> {
    body["Error"][0]["error_description"].as_str().map(str::to_owned)
}

/// The object of an answer, whatever bunq wraps it in (`{"Response":[{"CardDebit":{...}}]}`).
fn object(body: &Value, index: usize) -> Option<&Value> {
    body["Response"].get(index)?.as_object()?.values().next()
}

/// The first wrapper named `name` among an answer's items.
fn named<'a>(body: &'a Value, name: &str) -> Option<&'a Value> {
    body["Response"].as_array()?.iter().find_map(|i| i.get(name))
}

fn state(status: &str) -> State {
    match status {
        "ACTIVE" => State::Active,
        "DEACTIVATED" => State::Frozen,
        _ => State::Closed,
    }
}

fn card(v: &Value) -> Result<Card, Failure> {
    let id = http::text(&v["id"]).ok_or(Failure::InvalidResponse)?;
    let expiry = v["expiry_date"]
        .as_str()
        .and_then(|d| Date::parse(d, time::macros::format_description!("[year]-[month]-[day]")).ok());
    Ok(Card {
        id,
        last4: v["primary_account_numbers"][0]["four_digit"]
            .as_str()
            .unwrap_or_default()
            .to_owned(),
        exp_month: expiry.map(|d| d.month() as u8),
        exp_year: expiry.and_then(|d| u16::try_from(d.year()).ok()),
        state: state(v["status"].as_str().unwrap_or_default()),
    })
}

fn pem(label: &str, der: &[u8]) -> String {
    let b64 = STANDARD.encode(der);
    let lines: Vec<String> = b64
        .as_bytes()
        .chunks(64)
        .map(|c| String::from_utf8_lossy(c).into_owned())
        .collect();
    format!(
        "-----BEGIN {label}-----\n{}\n-----END {label}-----\n",
        lines.join("\n")
    )
}

fn pem_der(pem: &str) -> Option<Vec<u8>> {
    let body: String = pem
        .lines()
        .filter(|l| !l.starts_with("-----"))
        .collect::<String>()
        .split_whitespace()
        .collect();
    STANDARD.decode(body.as_bytes()).ok()
}

/// A digit id of bunq (users and cards are numbers).
fn number(id: &str) -> Result<&str, Failure> {
    let ok = !id.is_empty() && id.len() <= 20 && id.chars().all(|c| c.is_ascii_digit());
    ok.then_some(id).ok_or(Failure::NotFound)
}

impl Bunq {
    pub(crate) fn new(ctx: Ctx, _env: Environment, secrets: Secrets) -> Bunq {
        Bunq {
            ctx,
            secrets,
            changed: false,
            fresh_session: false,
        }
    }

    fn key(&self) -> Result<RsaKeyPair, Failure> {
        let der = Zeroizing::new(
            self.secrets
                .state("private_key")
                .and_then(|k| STANDARD.decode(k).ok())
                .ok_or(Failure::InvalidCredentials("api_key"))?,
        );
        RsaKeyPair::from_pkcs8(&der).map_err(|_| Failure::InvalidCredentials("api_key"))
    }

    fn sign(&self, body: &[u8]) -> Result<String, Failure> {
        let key = self.key()?;
        let mut sig = vec![0u8; key.public_modulus_len()];
        key.sign(&RSA_PKCS1_SHA256, &SystemRandom::new(), body, &mut sig)
            .map_err(|_| Failure::InvalidResponse)?;
        Ok(STANDARD.encode(sig))
    }

    /// bunq's signature over an answer's body, with the key it gave at the installation.
    fn verified(&self, reply: &Reply) -> Result<(), Failure> {
        let server = self
            .secrets
            .state("server_public_key")
            .and_then(pem_der)
            .ok_or(Failure::InvalidResponse)?;
        let sig = reply
            .header("x-bunq-server-signature")
            .and_then(|s| STANDARD.decode(s.trim()).ok())
            .ok_or(Failure::InvalidResponse)?;
        UnparsedPublicKey::new(&signature::RSA_PKCS1_2048_8192_SHA256, &server)
            .verify(&reply.raw, &sig)
            .map_err(|_| Failure::InvalidResponse)
    }

    /// A request with bunq's headers, signed when it has a body; `auth` is the installation's or
    /// the session's token.
    async fn send(
        &self,
        method: bragnan_net::reqwest::Method,
        path: &str,
        body: Option<&Value>,
        auth: Option<&str>,
    ) -> Result<Reply, Failure> {
        let request_id = uuid::Uuid::new_v4().to_string();
        let bytes = body.map(|b| b.to_string().into_bytes());
        let signature = match (&bytes, auth) {
            (Some(b), Some(_)) => Some(self.sign(b)?),
            _ => None,
        };
        let mut req = Request::default()
            .header("cache-control", "no-cache")
            .header("user-agent", "Bragnan")
            .header("x-bunq-language", "en_US")
            .header("x-bunq-region", "en_US")
            .header("x-bunq-geolocation", "0 0 0 0 000")
            .header("x-bunq-client-request-id", &request_id);
        if let Some(a) = auth {
            req = req.header("x-bunq-client-authentication", a);
        }
        if let Some(s) = &signature {
            req = req.header("x-bunq-client-signature", s);
        }
        if let Some(b) = bytes {
            req = req.raw("application/json", b);
        }
        let reply = self.ctx.send(method, path, req).await?;
        if reply.ok() && auth.is_some() {
            self.verified(&reply)?;
        }
        Ok(reply)
    }

    /// Makes the key pair, the installation and the device, as far as they are not made yet.
    async fn install(&mut self) -> Result<(), Failure> {
        if self.secrets.state("private_key").is_none() {
            let key =
                aws_lc_rs::rsa::KeyPair::generate(KeySize::Rsa2048).map_err(|_| Failure::InvalidResponse)?;
            let der = AsDer::<Pkcs8V1Der>::as_der(&key).map_err(|_| Failure::InvalidResponse)?;
            self.secrets
                .set_state("private_key", STANDARD.encode(der.as_ref()));
            self.secrets.state.remove("installation_token");
            self.changed = true;
        }
        if self.secrets.state("installation_token").is_none() {
            let key = self.key()?;
            let public =
                AsDer::<PublicKeyX509Der>::as_der(key.public_key()).map_err(|_| Failure::InvalidResponse)?;
            let body = json!({ "client_public_key": pem("PUBLIC KEY", public.as_ref()) });
            let v = self
                .send(http::post(), "/installation", Some(&body), None)
                .await?
                .checked(message)?;
            let token = named(&v, "Token")
                .and_then(|t| t["token"].as_str())
                .ok_or(Failure::InvalidResponse)?;
            let server = named(&v, "ServerPublicKey")
                .and_then(|k| k["server_public_key"].as_str())
                .ok_or(Failure::InvalidResponse)?;
            self.secrets.set_state("installation_token", token);
            self.secrets.set_state("server_public_key", server);
            self.secrets.state.remove("device");
            self.changed = true;
        }
        if self.secrets.state("device").is_none() {
            let installation = Zeroizing::new(
                self.secrets
                    .state("installation_token")
                    .unwrap_or_default()
                    .to_owned(),
            );
            let secret = Zeroizing::new(self.secrets.credential("api_key")?.to_owned());
            let body = json!({ "description": "Bragnan", "secret": secret.as_str() });
            let v = self
                .send(http::post(), "/device-server", Some(&body), Some(&installation))
                .await?
                .checked(message)?;
            let id = object(&v, 0)
                .and_then(|o| http::text(&o["id"]))
                .ok_or(Failure::InvalidResponse)?;
            self.secrets.set_state("device", id);
            self.changed = true;
        }
        Ok(())
    }

    /// Opens a session: its token and the user it acts as.
    async fn open_session(&mut self) -> Result<(), Failure> {
        self.install().await?;
        let installation = Zeroizing::new(
            self.secrets
                .state("installation_token")
                .unwrap_or_default()
                .to_owned(),
        );
        let secret = Zeroizing::new(self.secrets.credential("api_key")?.to_owned());
        let body = json!({ "secret": secret.as_str() });
        let v = self
            .send(http::post(), "/session-server", Some(&body), Some(&installation))
            .await?
            .checked(message)?;
        let token = named(&v, "Token")
            .and_then(|t| t["token"].as_str())
            .ok_or(Failure::InvalidResponse)?
            .to_owned();
        let user = [
            "UserPerson",
            "UserCompany",
            "UserApiKey",
            "UserPaymentServiceProvider",
        ]
        .iter()
        .find_map(|n| named(&v, n))
        .and_then(|u| http::text(&u["id"]))
        .ok_or(Failure::InvalidResponse)?;
        self.secrets.set_state("session_token", token);
        self.secrets.set_state("user_id", user);
        self.changed = true;
        self.fresh_session = true;
        Ok(())
    }

    /// A request in the session, opened again once when bunq no longer takes it.
    async fn call(
        &mut self,
        method: bragnan_net::reqwest::Method,
        path: &str,
        body: Option<&Value>,
    ) -> Result<Value, Failure> {
        if self.secrets.state("session_token").is_none() {
            self.open_session().await?;
        }
        let user = number(self.secrets.state("user_id").unwrap_or_default())?.to_owned();
        let path = path.replace("{user}", &user);
        let token = Zeroizing::new(self.secrets.state("session_token").unwrap_or_default().to_owned());
        let reply = self.send(method.clone(), &path, body, Some(&token)).await?;
        if reply.status == 401 && !self.fresh_session {
            self.open_session().await?;
            let token = Zeroizing::new(self.secrets.state("session_token").unwrap_or_default().to_owned());
            return self
                .send(method, &path, body, Some(&token))
                .await?
                .checked(message);
        }
        reply.checked(message)
    }

    async fn set_status(&mut self, id: &str, status: &str) -> Result<(), Failure> {
        let path = format!("/user/{{user}}/card/{}", number(id)?);
        self.call(http::put(), &path, Some(&json!({ "status": status })))
            .await
            .map(drop)
    }
}

impl Issuer for Bunq {
    fn kind(&self) -> Kind {
        Kind::Bunq
    }

    fn check(&mut self) -> BoxFuture<'_, Result<Account, Failure>> {
        Box::pin(async move {
            self.open_session().await?;
            let names = self.call(http::get(), "/user/{user}/card-name", None).await?;
            let name = object(&names, 0)
                .and_then(|o| o["possible_card_name_array"][0].as_str())
                .map(str::to_owned);
            if let Some(n) = &name {
                self.secrets.set_state("name_on_card", n.clone());
            }
            Ok(Account {
                name,
                currencies: vec!["EUR".into()],
            })
        })
    }

    fn create<'a>(&'a mut self, spec: &'a Spec) -> BoxFuture<'a, Result<Created, Failure>> {
        Box::pin(async move {
            if spec.currency != "EUR" {
                return Err(Failure::Unsupported);
            }
            if self.secrets.state("name_on_card").is_none() {
                self.check().await?;
            }
            let name = self
                .secrets
                .state("name_on_card")
                .ok_or(Failure::Rejected("bunq gave no name for the card.".into()))?
                .to_owned();
            let body = json!({
                "second_line": spec.label.chars().filter(char::is_ascii_alphanumeric).take(17).collect::<String>(),
                "name_on_card": name,
                "type": "MASTERCARD",
                "product_type": "MASTERCARD_DEBIT",
                "order_status": "VIRTUAL_DELIVERY",
            });
            let v = self
                .call(http::post(), "/user/{user}/card-debit", Some(&body))
                .await?;
            let id = object(&v, 0)
                .and_then(|o| http::text(&o["id"]))
                .ok_or(Failure::InvalidResponse)?;
            // Its limit: the amount of this purchase.
            let limit = json!({ "card_limit": { "value": crate::decimal(spec.amount), "currency": "EUR" } });
            let path = format!("/user/{{user}}/card/{}", number(&id)?);
            if let Err(e) = self.call(http::put(), &path, Some(&limit)).await {
                // A card without its limit is not left usable.
                let _ = self.set_status(&id, "CANCELLED").await;
                return Err(e);
            }
            let v = self.call(http::get(), &path, None).await?;
            Ok(Created::Card(card(
                object(&v, 0).ok_or(Failure::InvalidResponse)?,
            )?))
        })
    }

    fn details<'a>(&'a mut self, _id: &'a str) -> BoxFuture<'a, Result<Details, Failure>> {
        Box::pin(async { Err(Failure::Unsupported) })
    }

    fn get<'a>(&'a mut self, id: &'a str) -> BoxFuture<'a, Result<Card, Failure>> {
        Box::pin(async move {
            let path = format!("/user/{{user}}/card/{}", number(id)?);
            let v = self.call(http::get(), &path, None).await?;
            card(object(&v, 0).ok_or(Failure::InvalidResponse)?)
        })
    }

    fn freeze<'a>(&'a mut self, id: &'a str) -> BoxFuture<'a, Result<(), Failure>> {
        Box::pin(self.set_status(id, "DEACTIVATED"))
    }

    fn close<'a>(&'a mut self, id: &'a str) -> BoxFuture<'a, Result<(), Failure>> {
        Box::pin(self.set_status(id, "CANCELLED"))
    }

    fn secrets(&self) -> &Secrets {
        &self.secrets
    }

    fn changed(&self) -> bool {
        self.changed
    }
}
