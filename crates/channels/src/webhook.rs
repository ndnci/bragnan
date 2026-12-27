// The test of the reference library of Standard Webhooks. cspell:ignore Ihrsc QIMV Rbpk Yspob
//! A person's own address, called with each notification and signed as Standard Webhooks says
//! (ADR-0106, <https://github.com/standard-webhooks/standard-webhooks/blob/main/spec/standard-webhooks.md>):
//! a home automation server, a script, a workflow tool. Bragnan makes the signing secret when the
//! address is given and shows it once; the address and the secret are sealed together.
//!
//! Every address goes through the egress guard, when given and at each call: public HTTPS only,
//! unless the administrator allowed private networks too. Redirects are not followed.

use std::sync::Arc;
use std::time::Duration;

use aws_lc_rs::hmac;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use bragnan_core::config::{Config, WebhooksConfig};
use bragnan_core::error::{Error, ErrorKind};
use bragnan_net::Policy;
use serde::{Deserialize, Serialize};
use serde_json::json;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use zeroize::Zeroizing;

use crate::channel::{About, Channel, ChatChannel, Destination, Fut};
use crate::{Outgoing, unavailable};

pub static ABOUT: About = About {
    id: "webhook",
    title: "Webhook",
    two_way: false,
    confirmed: true,
    setting: "webhooks",
    secret_field: "enabled",
    link: "",
    stop: "",
    slash: "",
    files: false,
    groups: false,
    topics: "",
    window_hours: None,
    batches: false,
    buttons: false,
    callback: false,
    build,
};

fn build(cfg: &Config) -> Result<Option<Arc<dyn ChatChannel>>, Error> {
    Ok(cfg
        .notify_webhooks
        .as_ref()
        .map(|c| Arc::new(Webhooks::new(c)) as Arc<dyn ChatChannel>))
}

/// The spec recommends 15 to 30 seconds.
const TIMEOUT: Duration = Duration::from_secs(20);
/// What the spec calls the event's type.
const TYPE: &str = "bragnan.notification";
const SECRET_PREFIX: &str = "whsec_";
/// "Between 24 bytes (192 bits) and 64 bytes (512 bits)".
const SECRET_BYTES: usize = 32;

pub struct Webhooks {
    policy: Policy,
}

impl std::fmt::Debug for Webhooks {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Webhooks").field("policy", &self.policy).finish()
    }
}

/// What is sealed: where to call and the secret to sign with.
#[derive(Serialize, Deserialize)]
struct Target {
    url: String,
    secret: String,
}

/// `v1,` and the base64 of HMAC-SHA256(secret, `id.timestamp.body`).
pub fn signature(secret: &str, id: &str, timestamp: i64, body: &[u8]) -> Result<String, Error> {
    let key = secret
        .strip_prefix(SECRET_PREFIX)
        .and_then(|k| BASE64.decode(k).ok())
        .map(Zeroizing::new)
        .ok_or_else(|| Error::field("destination", "invalid"))?;
    let key = hmac::Key::new(hmac::HMAC_SHA256, &key);
    let mut ctx = hmac::Context::with_key(&key);
    ctx.update(id.as_bytes());
    ctx.update(b".");
    ctx.update(timestamp.to_string().as_bytes());
    ctx.update(b".");
    ctx.update(body);
    Ok(format!("v1,{}", BASE64.encode(ctx.sign().as_ref())))
}

fn net_refused(e: bragnan_net::NetError) -> Error {
    use bragnan_net::NetError as N;
    match e {
        N::Forbidden | N::HttpsRequired => Error::field("destination", "not_allowed"),
        N::Unresolvable => Error::field("destination", "unresolvable"),
        N::Client => unavailable("The address"),
        _ => Error::field("destination", "invalid"),
    }
}

impl Webhooks {
    pub fn new(cfg: &WebhooksConfig) -> Self {
        Self {
            policy: if cfg.private {
                Policy::AllowPrivate
            } else {
                Policy::PublicOnly
            },
        }
    }

    fn url(&self, given: &str) -> Result<bragnan_net::Url, Error> {
        let url = bragnan_net::validate_url(given).map_err(net_refused)?;
        if self.policy == Policy::PublicOnly && url.scheme() != "https" {
            return Err(Error::field("destination", "not_allowed"));
        }
        if given.len() > 2000 {
            return Err(Error::field("destination", "too_long"));
        }
        Ok(url)
    }
}

impl ChatChannel for Webhooks {
    fn channel(&self) -> Channel {
        Channel::WEBHOOK
    }

    fn send<'a>(&'a self, to: &'a str, out: &'a Outgoing) -> Fut<'a, Result<String, Error>> {
        Box::pin(async move {
            let target: Target =
                serde_json::from_str(to).map_err(|_| Error::field("destination", "invalid"))?;
            let url = self.url(&target.url)?;
            let now = OffsetDateTime::now_utc();
            let id = format!("msg_{}", uuid::Uuid::now_v7().simple());
            let body = json!({
                "type": TYPE,
                "timestamp": now.format(&Rfc3339).map_err(Error::internal)?,
                "data": {
                    "title": out.heading,
                    "text": crate::clip_chars(&out.text, 16_000),
                    "markdown": out.markdown,
                },
            })
            .to_string();
            let timestamp = now.unix_timestamp();
            let signed = signature(&target.secret, &id, timestamp, body.as_bytes())?;
            let client = bragnan_net::client_for(&url, self.policy, TIMEOUT)
                .await
                .map_err(net_refused)?;
            let res = client
                .post(url)
                .header("content-type", "application/json")
                .header("webhook-id", &id)
                .header("webhook-timestamp", timestamp.to_string())
                .header("webhook-signature", signed)
                .body(body)
                .send()
                .await
                .map_err(|_| unavailable("The address"))?;
            let status = res.status().as_u16();
            match status {
                200..=299 => Ok(id),
                410 => Err(Error::new(
                    ErrorKind::Forbidden,
                    "The address answered that it is gone.",
                )),
                429 | 500..=599 => Err(unavailable("The address")),
                300..=399 => Err(Error::new(
                    ErrorKind::BadRequest,
                    "The address redirects elsewhere; redirects are not followed.",
                )),
                _ => Err(Error::new(
                    ErrorKind::BadRequest,
                    format!("The address refused the notification ({status})."),
                )),
            }
        })
    }

    /// Nothing to ask: each person's address is checked when given.
    fn check(&self) -> Fut<'_, Result<(), Error>> {
        Box::pin(async { Ok(()) })
    }

    /// Checks the address against the egress guard now, and makes its signing secret.
    fn destination<'a>(&'a self, given: &'a str) -> Fut<'a, Result<Destination, Error>> {
        Box::pin(async move {
            let url = self.url(given.trim())?;
            bragnan_net::client_for(&url, self.policy, TIMEOUT)
                .await
                .map_err(net_refused)?;
            let mut key = Zeroizing::new([0u8; SECRET_BYTES]);
            aws_lc_rs::rand::fill(key.as_mut())
                .map_err(|_| Error::new(ErrorKind::Internal, "No randomness available."))?;
            let secret = format!("{SECRET_PREFIX}{}", BASE64.encode(key.as_ref()));
            let label = url.host_str().unwrap_or_default().to_owned();
            let send_to = serde_json::to_string(&Target {
                url: url.to_string(),
                secret: secret.clone(),
            })
            .map_err(Error::internal)?;
            Ok(Destination {
                send_to,
                label,
                secret: Some(secret),
            })
        })
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use axum::Router;
    use axum::extract::State;
    use axum::http::{HeaderMap, StatusCode};
    use axum::routing::post;
    use std::sync::Mutex;

    #[test]
    fn signatures_match_the_reference_library() {
        // The test of the reference Rust library of Standard Webhooks.
        let sig = signature(
            "whsec_C2FVsBQIhrscChlQIMV+b5sSYspob7oD",
            "msg_27UH4WbU6Z5A5EzD8u03UvzRbpk",
            1_649_367_553,
            br#"{"email":"test@example.com","username":"test_user"}"#,
        )
        .unwrap();
        assert_eq!(sig, "v1,tZ1I4/hDygAJgO5TYxiSd6Sd0kDW6hPenDe+bTa3Kkw=");
    }

    #[tokio::test]
    async fn public_https_only_unless_private_networks_are_allowed() {
        let public = Webhooks::new(&WebhooksConfig { private: false });
        for (given, code) in [
            ("http://hooks.example.org/x", "not_allowed"),
            ("https://127.0.0.1/x", "not_allowed"),
            ("https://10.0.0.2/x", "not_allowed"),
            ("https://169.254.169.254/latest", "not_allowed"),
            ("https://user:pass@hooks.example.org/x", "invalid"),
            ("ftp://hooks.example.org", "invalid"),
        ] {
            let e = public.destination(given).await.err().unwrap();
            assert_eq!(e.fields[0].code, code, "{given}");
        }
        // Cloud metadata stays refused even then.
        let private = Webhooks::new(&WebhooksConfig { private: true });
        assert!(
            private
                .destination("http://169.254.169.254/latest")
                .await
                .is_err()
        );
    }

    type Seen = Arc<Mutex<Vec<(HeaderMap, String)>>>;

    async fn hook(State(seen): State<Seen>, headers: HeaderMap, body: String) -> StatusCode {
        seen.lock().unwrap().push((headers, body));
        StatusCode::NO_CONTENT
    }

    #[tokio::test]
    async fn notifications_are_signed_with_the_secret_shown_once() {
        let seen: Seen = Arc::default();
        let app = Router::new()
            .route("/hook", post(hook))
            .route("/gone", post(|| async { StatusCode::GONE }))
            .with_state(seen.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let webhooks = Webhooks::new(&WebhooksConfig { private: true });

        let d = webhooks
            .destination(&format!("http://{addr}/hook"))
            .await
            .unwrap();
        let secret = d.secret.clone().unwrap();
        assert!(secret.starts_with("whsec_") && BASE64.decode(&secret[6..]).unwrap().len() == 32);
        assert_eq!(d.label, "127.0.0.1");
        assert!(d.send_to.contains(&secret));

        let id = webhooks
            .send(
                &d.send_to,
                &Outgoing::text("The backup is done.").headed("Server"),
            )
            .await
            .unwrap();
        let (headers, body) = seen.lock().unwrap()[0].clone();
        let header = |n: &str| headers.get(n).unwrap().to_str().unwrap().to_owned();
        assert_eq!(header("webhook-id"), id);
        let ts: i64 = header("webhook-timestamp").parse().unwrap();
        assert!((OffsetDateTime::now_utc().unix_timestamp() - ts).abs() < 60);
        assert_eq!(
            header("webhook-signature"),
            signature(&secret, &id, ts, body.as_bytes()).unwrap()
        );
        let v: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(v["type"], "bragnan.notification");
        assert_eq!(
            v["data"],
            json!({ "title": "Server", "text": "The backup is done.", "markdown": false })
        );

        let gone = webhooks
            .destination(&format!("http://{addr}/gone"))
            .await
            .unwrap();
        let e = webhooks
            .send(&gone.send_to, &Outgoing::text("Hi"))
            .await
            .unwrap_err();
        assert_eq!(e.kind, ErrorKind::Forbidden);
    }
}
