//! A bot of Nextcloud Talk (ADR-0105, <https://nextcloud-talk.readthedocs.io/en/latest/bots/>).
//! The administrator installs it with `occ talk:bot:install`, giving this instance's webhook
//! address and a shared secret; people turn it on in a conversation of their own. Talk signs each
//! call (`X-Nextcloud-Talk-Signature`, hex HMAC-SHA256 of the random header and the body), and the
//! bot signs what it sends the same way, over the random value and the message.
//!
//! A chat is a person in a conversation: the bot answers only that person's messages there, as
//! it may be on in a conversation of several. Only users of the Nextcloud server are read, not
//! guests or people of other servers. Talk has no buttons: answers are numbered.

use std::sync::Arc;
use std::time::Duration;

use aws_lc_rs::hmac;
use bragnan_core::config::{Config, NextcloudTalkConfig};
use bragnan_core::error::{Error, ErrorKind};
use bragnan_net::reqwest::StatusCode;
use serde_json::{Value, json};

use crate::channel::{About, Channel, ChatChannel, Fut, Hook, HookReply};
use crate::{Api, Inbound, Kind, Outgoing, hex, unavailable};

pub static ABOUT: About = About {
    id: "nextcloud_talk",
    title: "Nextcloud Talk",
    two_way: true,
    confirmed: false,
    setting: "nextcloud_talk",
    secret_field: "secret",
    link: "link {code}",
    stop: "unlink",
    slash: "",
    files: false,
    groups: false,
    topics: "",
    window_hours: None,
    batches: false,
    buttons: false,
    callback: true,
    build,
};

fn build(cfg: &Config) -> Result<Option<Arc<dyn ChatChannel>>, Error> {
    Ok(match &cfg.nextcloud_talk {
        Some(c) => Some(Arc::new(NextcloudTalk::new(c)?)),
        None => None,
    })
}

/// Talk takes messages of up to 32,000 characters.
const MAX_TEXT: usize = 32_000;

pub struct NextcloudTalk {
    api: Api,
    secret: String,
}

impl std::fmt::Debug for NextcloudTalk {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NextcloudTalk").finish_non_exhaustive()
    }
}

/// A conversation's token: letters and digits.
fn conversation(token: &str) -> Option<&str> {
    (!token.is_empty() && token.len() <= 64 && token.bytes().all(|b| b.is_ascii_alphanumeric()))
        .then_some(token)
}

/// The chat of a person in a conversation: `<conversation token>:<actor id>`.
fn chat_of(to: &str) -> Result<&str, Error> {
    to.split_once(':')
        .and_then(|(token, _)| conversation(token))
        .ok_or_else(|| Error::field("chat", "invalid"))
}

impl NextcloudTalk {
    pub fn new(cfg: &NextcloudTalkConfig) -> Result<Self, Error> {
        Ok(Self {
            // The Nextcloud server may be on the administrator's own network.
            api: Api::private(&cfg.url, Duration::from_secs(30))?,
            secret: cfg.secret.expose().clone(),
        })
    }

    fn sign(&self, random: &str, payload: &[u8]) -> String {
        let key = hmac::Key::new(hmac::HMAC_SHA256, self.secret.as_bytes());
        let mut ctx = hmac::Context::with_key(&key);
        ctx.update(random.as_bytes());
        ctx.update(payload);
        hex(ctx.sign().as_ref())
    }

    pub fn signed(&self, body: &[u8], random: Option<&str>, signature: Option<&str>) -> bool {
        let (Some(random), Some(given)) = (random, signature) else {
            return false;
        };
        if random.len() < 32 || random.len() > 256 {
            return false;
        }
        let expected = self.sign(random, body);
        aws_lc_rs::constant_time::verify_slices_are_equal(
            expected.as_bytes(),
            given.to_ascii_lowercase().as_bytes(),
        )
        .is_ok()
    }

    /// What a call carries: a message a user of the server wrote, or nothing to answer (people
    /// joining or leaving, reactions, system messages, guests).
    pub fn parse(event: &Value) -> Option<Inbound> {
        if event["type"].as_str() != Some("Create") {
            return None;
        }
        let actor = &event["actor"];
        let actor_id = actor["id"]
            .as_str()
            .filter(|id| id.starts_with("users/") && id.len() <= 200)?;
        let token = conversation(event["target"]["id"].as_str()?)?;
        let object = &event["object"];
        let id = match &object["id"] {
            Value::String(s) if s.len() <= 32 => s.clone(),
            Value::Number(n) => n.to_string(),
            _ => return None,
        };
        let kind = match (object["name"].as_str(), object["content"].as_str()) {
            (Some("message"), Some(content)) => {
                let content: Value = serde_json::from_str(content).ok()?;
                let mut text = content["message"].as_str()?.to_owned();
                // Mentions and files are placeholders; their names are what people see.
                if let Some(params) = content["parameters"].as_object() {
                    for (key, p) in params {
                        if let Some(name) = p["name"].as_str() {
                            text = text.replace(&format!("{{{key}}}"), name);
                        }
                    }
                }
                Kind::Text {
                    name: actor["name"]
                        .as_str()
                        .unwrap_or_default()
                        .chars()
                        .take(120)
                        .collect(),
                    text,
                }
            }
            _ => Kind::Other,
        };
        Some(Inbound {
            at: crate::At::default(),
            update_id: format!("{token}:{id}"),
            from: format!("{token}:{actor_id}"),
            lang: None,
            kind,
        })
    }

    async fn post(&self, token: &str, message: &str) -> Result<(), Error> {
        let mut seed = [0u8; 32];
        aws_lc_rs::rand::fill(&mut seed).map_err(Error::internal)?;
        let random = hex(&seed);
        let signature = self.sign(&random, message.as_bytes());
        let client = self.api.client().await?;
        let url = self.api.url(&format!(
            "/ocs/v2.php/apps/spreed/api/v1/bot/{}/message",
            crate::segment(token)
        ));
        let res = client
            .post(url)
            .header("OCS-APIRequest", "true")
            .header("accept", "application/json")
            .header("X-Nextcloud-Talk-Bot-Random", &random)
            .header("X-Nextcloud-Talk-Bot-Signature", &signature)
            .json(&json!({ "message": message }))
            .send()
            .await
            .map_err(|_| unavailable("Nextcloud Talk"))?;
        match res.status() {
            s if s.is_success() => Ok(()),
            // The secret is wrong, or the bot is not on in that conversation any more.
            StatusCode::UNAUTHORIZED => Err(Error::new(
                ErrorKind::Forbidden,
                "Nextcloud Talk refused the bot: is it still on in that conversation?",
            )),
            StatusCode::PAYLOAD_TOO_LARGE => Err(Error::new(
                ErrorKind::BadRequest,
                "The message is too long for Nextcloud Talk.",
            )),
            StatusCode::TOO_MANY_REQUESTS => Err(Error::new(
                ErrorKind::RateLimited,
                "Nextcloud Talk asks to slow down.",
            )),
            s => Err(Error::new(
                ErrorKind::Unavailable,
                format!("Nextcloud Talk refused the message ({s})."),
            )),
        }
    }
}

impl ChatChannel for NextcloudTalk {
    fn channel(&self) -> Channel {
        Channel::NEXTCLOUD_TALK
    }

    fn send<'a>(&'a self, to: &'a str, out: &'a Outgoing) -> Fut<'a, Result<String, Error>> {
        Box::pin(async move {
            let token = chat_of(to)?;
            let text = out.rich_headed().fit(MAX_TEXT, crate::format::Rich::markdown);
            self.post(token, &text).await?;
            Ok(String::new())
        })
    }

    fn webhook(&self, hook: &Hook<'_>) -> Result<HookReply, Error> {
        if hook.get {
            return Err(Error::not_found());
        }
        if !self.signed(
            hook.body,
            hook.header("x-nextcloud-talk-random"),
            hook.header("x-nextcloud-talk-signature"),
        ) {
            return Err(Error::new(
                ErrorKind::Unauthenticated,
                "Invalid or missing signature.",
            ));
        }
        let event: Value = serde_json::from_slice(hook.body).map_err(|_| Error::field("body", "invalid"))?;
        Ok(HookReply::Updates(Self::parse(&event).into_iter().collect()))
    }

    /// Talk has nothing to ask without a conversation: the server is asked whether it is a
    /// Nextcloud, installed and running.
    fn check(&self) -> Fut<'_, Result<(), Error>> {
        Box::pin(async {
            let client = self.api.client().await?;
            let v: Value = client
                .get(self.api.url("/status.php"))
                .send()
                .await
                .map_err(|_| unavailable("Nextcloud"))?
                .json()
                .await
                .map_err(|_| unavailable("Nextcloud"))?;
            if v["installed"].as_bool() == Some(true) && v["maintenance"].as_bool() != Some(true) {
                Ok(())
            } else {
                Err(Error::new(
                    ErrorKind::Unavailable,
                    "This address is not a running Nextcloud.",
                ))
            }
        })
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use axum::Router;
    use axum::http::HeaderMap;
    use axum::routing::{get, post};
    use std::sync::Mutex;

    fn talk(url: &str) -> NextcloudTalk {
        NextcloudTalk::new(&NextcloudTalkConfig {
            url: url.into(),
            secret: bragnan_core::redact::Secret::new("s".repeat(40)),
        })
        .unwrap()
    }

    fn event(actor: &str, name: &str) -> Value {
        json!({ "type": "Create",
            "actor": { "type": "Person", "id": actor, "name": "Ada Lovelace" },
            "object": { "type": "Note", "id": "1567", "name": name,
                        "content": "{\"message\":\"link 123456 {mention-user1}\",\"parameters\":{\"mention-user1\":{\"type\":\"user\",\"id\":\"bob\",\"name\":\"Bob\"}}}",
                        "mediaType": "text/markdown" },
            "target": { "type": "Collection", "id": "n3xtc10ud", "name": "world" } })
    }

    #[test]
    fn only_users_of_the_server_are_read_each_in_their_conversation() {
        assert_eq!(
            NextcloudTalk::parse(&event("users/ada", "message")),
            Some(Inbound {
                at: crate::At::default(),
                update_id: "n3xtc10ud:1567".into(),
                from: "n3xtc10ud:users/ada".into(),
                lang: None,
                kind: Kind::Text {
                    name: "Ada Lovelace".into(),
                    text: "link 123456 Bob".into()
                },
            })
        );
        assert!(NextcloudTalk::parse(&event("guests/1a2b", "message")).is_none());
        assert!(NextcloudTalk::parse(&event("federated_users/ada@other.example", "message")).is_none());
        let system = NextcloudTalk::parse(&event("users/ada", "call_started")).unwrap();
        assert_eq!(system.kind, Kind::Other);
        let mut join = event("users/ada", "message");
        join["type"] = json!("Join");
        assert!(NextcloudTalk::parse(&join).is_none());
        let mut odd = event("users/ada", "message");
        odd["target"]["id"] = json!("../x");
        assert!(NextcloudTalk::parse(&odd).is_none());
        assert_eq!(chat_of("n3xtc10ud:users/ada").unwrap(), "n3xtc10ud");
        assert!(chat_of("n3x/tc:users/ada").is_err());
    }

    #[test]
    fn only_calls_signed_with_the_secret_pass() {
        let t = talk("https://cloud.example.org");
        let body = br#"{"type":"Create"}"#;
        let random = "r".repeat(64);
        let good = t.sign(&random, body);
        let hook = |random: &str, signature: &str| {
            let headers = vec![
                ("x-nextcloud-talk-random".to_owned(), random.to_owned()),
                ("x-nextcloud-talk-signature".to_owned(), signature.to_owned()),
            ];
            t.webhook(&Hook {
                at: None,
                get: false,
                headers: &headers,
                query: &[],
                body,
            })
        };
        assert!(matches!(hook(&random, &good), Ok(HookReply::Updates(u)) if u.is_empty()));
        assert!(hook(&random, &good.to_ascii_uppercase()).is_ok());
        assert_eq!(
            hook(&random, &"0".repeat(64)).unwrap_err().kind,
            ErrorKind::Unauthenticated
        );
        // A short random value is refused, as Talk refuses it.
        let short = "r".repeat(8);
        assert!(hook(&short, &t.sign(&short, body)).is_err());
    }

    type Seen = Arc<Mutex<Vec<(HeaderMap, Value)>>>;

    #[tokio::test]
    async fn answers_are_signed_over_the_random_value_and_the_message() {
        let seen: Seen = Arc::default();
        let app = Router::new()
            .route(
                "/ocs/v2.php/apps/spreed/api/v1/bot/{token}/message",
                post(
                    |axum::extract::State(seen): axum::extract::State<Seen>,
                     headers: HeaderMap,
                     axum::Json(body): axum::Json<Value>| async move {
                        seen.lock().unwrap().push((headers, body));
                        StatusCode::CREATED
                    },
                ),
            )
            .route(
                "/status.php",
                get(|| async { axum::Json(json!({ "installed": true, "maintenance": false })) }),
            )
            .with_state(seen.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let t = talk(&url);
        t.check().await.unwrap();
        t.send("n3xtc10ud:users/ada", &Outgoing::markdown("**Hi** Ada"))
            .await
            .unwrap();
        let (headers, body) = seen.lock().unwrap()[0].clone();
        let message = body["message"].as_str().unwrap();
        assert_eq!(message, "**Hi** Ada");
        let random = headers["x-nextcloud-talk-bot-random"].to_str().unwrap();
        assert_eq!(
            headers["x-nextcloud-talk-bot-signature"].to_str().unwrap(),
            t.sign(random, message.as_bytes())
        );
        assert_eq!(headers["ocs-apirequest"], "true");
    }
}
