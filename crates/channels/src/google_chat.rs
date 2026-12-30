//! A Google Chat app (ADR-0103, <https://developers.google.com/workspace/chat>). Chat calls the
//! webhook with a Google ID token whose audience is the webhook's address, issued to
//! `chat@system.gserviceaccount.com`; the app answers with the Chat API as its service account
//! (scope `chat.bot`, no administrator approval). Only direct messages are read. Answers to press
//! are card buttons; the message is changed once one is pressed. Google Chat takes pictures only
//! from a public address, so charts go as text.

use std::sync::Arc;
use std::time::{Duration, Instant};

use aws_lc_rs::signature::RsaKeyPair;
use bragnan_core::config::{Config, GoogleChatConfig};
use bragnan_core::error::{Error, ErrorKind};
use serde_json::{Value, json};
use time::OffsetDateTime;
use tokio::sync::Mutex;
use zeroize::Zeroizing;

use crate::channel::{About, Channel, ChatChannel, Fut, Hook, HookReply};
use crate::jwt::{self, KeySet};
use crate::{
    Api, Attached, FormBody, Inbound, Kind, Outgoing, format, short_label, unavailable, webhook_url,
};

pub static ABOUT: About = About {
    id: "google_chat",
    title: "Google Chat",
    two_way: true,
    confirmed: false,
    setting: "google_chat",
    secret_field: "service_account",
    link: "link {code}",
    stop: "unlink",
    slash: "",
    files: true,
    groups: false,
    topics: "",
    window_hours: None,
    batches: false,
    buttons: true,
    callback: true,
    build,
};

fn build(cfg: &Config) -> Result<Option<Arc<dyn ChatChannel>>, Error> {
    Ok(match &cfg.google_chat {
        Some(c) => Some(Arc::new(GoogleChat::new(c, &cfg.public_url)?)),
        None => None,
    })
}

/// Who signs Chat's calls.
const CHAT_ISSUER: &str = "chat@system.gserviceaccount.com";
const SCOPE: &str = "https://www.googleapis.com/auth/chat.bot";
/// A message's text takes at most 4,096 bytes.
const MAX_BYTES: usize = 4000;
const MAX_LABEL: usize = 40;

pub struct GoogleChat {
    api: Api,
    token_api: Api,
    keys: KeySet,
    key: RsaKeyPair,
    client_email: String,
    token_url: String,
    /// The webhook's address: the audience of Chat's tokens.
    audience: String,
    token: Mutex<Option<(Instant, Zeroizing<String>)>>,
}

impl std::fmt::Debug for GoogleChat {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GoogleChat").finish_non_exhaustive()
    }
}

/// The text, in Chat's own formatting, in at most [`MAX_BYTES`].
fn text_of(out: &Outgoing) -> String {
    let rich = out.rich_headed();
    let mut most = MAX_BYTES;
    loop {
        let text = rich.clone().fit(most, format::Rich::slack);
        if text.len() <= MAX_BYTES || most < 100 {
            return text;
        }
        most = most * 3 / 4;
    }
}

/// A message: its text, and its answers to press as buttons of a card.
pub fn message_body(out: &Outgoing) -> Value {
    let mut body = json!({ "text": text_of(out) });
    if !out.buttons.is_empty() {
        let buttons: Vec<Value> = out
            .buttons
            .iter()
            .map(|b| {
                json!({ "text": short_label(&b.label, MAX_LABEL), "onClick": { "action": {
                    "function": "choice", "parameters": [{ "key": "choice", "value": b.data }] } } })
            })
            .collect();
        body["cardsV2"] = json!([{ "cardId": "choices", "card": { "sections": [
            { "widgets": [{ "buttonList": { "buttons": buttons } }] }] } }]);
    }
    body
}

impl GoogleChat {
    pub fn new(cfg: &GoogleChatConfig, public_url: &str) -> Result<Self, Error> {
        let account: Value = serde_json::from_str(cfg.service_account.expose())
            .map_err(|_| Error::field("service_account", "invalid"))?;
        let key = account["private_key"]
            .as_str()
            .and_then(jwt::private_key)
            .ok_or_else(|| Error::field("service_account", "invalid"))?;
        Ok(Self {
            api: Api::new(&cfg.api_url, Duration::from_secs(30))?,
            token_api: Api::new(&cfg.token_url, Duration::from_secs(30))?,
            keys: KeySet::jwks(&cfg.certs_url),
            key,
            client_email: cfg.client_email.clone(),
            token_url: cfg.token_url.clone(),
            audience: webhook_url(public_url, ABOUT.id),
            token: Mutex::new(None),
        })
    }

    /// Whether a token's claims are Chat's, for this webhook.
    pub fn from_chat(&self, claims: &Value, at: Option<&str>) -> bool {
        matches!(
            claims["iss"].as_str(),
            Some("https://accounts.google.com" | "accounts.google.com")
        ) && claims["aud"].as_str() == Some(at.unwrap_or(&self.audience))
            && claims["email"].as_str() == Some(CHAT_ISSUER)
            && (claims["email_verified"] == json!(true) || claims["email_verified"] == json!("true"))
    }

    /// What a person did in a direct message with the app: a message, or a pressed button.
    pub fn parse(event: &Value) -> Option<Inbound> {
        let space = &event["space"];
        let direct = space["type"].as_str() == Some("DM")
            || space["spaceType"].as_str() == Some("DIRECT_MESSAGE")
            || space["singleUserBotDm"].as_bool() == Some(true);
        let from = space["name"]
            .as_str()
            .filter(|n| n.len() <= 64 && n.starts_with("spaces/"))?;
        if !direct || event["user"]["type"].as_str() == Some("BOT") {
            return None;
        }
        let message = event["message"]["name"].as_str().filter(|n| n.len() <= 150)?;
        let lang = event["common"]["userLocale"].as_str().map(str::to_owned);
        let (update_id, kind) = match event["type"].as_str()? {
            "MESSAGE" => {
                // What is in Google Drive has no content here, only its link.
                let files = event["message"]["attachment"].as_array().into_iter().flatten();
                let files = files.filter_map(|a| {
                    Some(
                        Attached::new(a["attachmentDataRef"]["resourceName"].as_str())?
                            .named(a["contentName"].as_str())
                            .typed(a["contentType"].as_str()),
                    )
                });
                let kind = Kind::said(
                    event["user"]["displayName"].as_str().unwrap_or_default(),
                    event["message"]["text"].as_str().unwrap_or_default(),
                    files.collect(),
                );
                (message.to_owned(), kind)
            }
            "CARD_CLICKED" => {
                let data = event["common"]["parameters"]["choice"].as_str().or_else(|| {
                    event["action"]["parameters"]
                        .as_array()?
                        .iter()
                        .find(|p| p["key"].as_str() == Some("choice"))?["value"]
                        .as_str()
                })?;
                let at = event["eventTime"].as_str().unwrap_or_default();
                let kind = Kind::Button {
                    data: data.to_owned(),
                    callback_id: None,
                    message_ref: Some(message.to_owned()),
                };
                (
                    format!("{message}@{}", at.chars().take(40).collect::<String>()),
                    kind,
                )
            }
            _ => return None,
        };
        Some(Inbound {
            at: crate::At::default(),
            update_id,
            from: from.to_owned(),
            lang,
            kind,
        })
    }

    /// An access token of the service account, kept until shortly before it expires.
    async fn access_token(&self) -> Result<Zeroizing<String>, Error> {
        let mut slot = self.token.lock().await;
        if let Some((until, t)) = slot.as_ref()
            && Instant::now() < *until
        {
            return Ok(t.clone());
        }
        let now = OffsetDateTime::now_utc().unix_timestamp();
        let assertion = jwt::sign(
            &self.key,
            &json!({ "iss": self.client_email, "scope": SCOPE, "aud": self.token_url,
                     "iat": now, "exp": now + 3600 }),
        )?;
        let res = self
            .token_api
            .client()
            .await?
            .post(self.token_api.url(""))
            .form_body(&[
                ("grant_type", "urn:ietf:params:oauth:grant-type:jwt-bearer"),
                ("assertion", assertion.as_str()),
            ])
            .send()
            .await
            .map_err(|_| unavailable("Google"))?;
        if !res.status().is_success() {
            return Err(Error::new(
                ErrorKind::Forbidden,
                "Google refused the service account.",
            ));
        }
        let v: Value = res.json().await.map_err(|_| unavailable("Google"))?;
        let token = Zeroizing::new(
            v["access_token"]
                .as_str()
                .ok_or_else(|| unavailable("Google"))?
                .to_owned(),
        );
        let life = v["expires_in"]
            .as_u64()
            .unwrap_or(3600)
            .saturating_sub(300)
            .max(60);
        *slot = Some((Instant::now() + Duration::from_secs(life), token.clone()));
        Ok(token)
    }

    async fn call(&self, method: &str, path: &str, body: &Value) -> Result<Value, Error> {
        let token = self.access_token().await?;
        let client = self.api.client().await?;
        let url = self.api.url(path);
        let request = match method {
            "PATCH" => client.patch(url),
            _ => client.post(url),
        };
        let res = request
            .bearer_auth(token.as_str())
            .json(body)
            .send()
            .await
            .map_err(|_| unavailable("Google Chat"))?;
        let status = res.status();
        if status.is_success() {
            return res.json().await.map_err(|_| unavailable("Google Chat"));
        }
        let kind = match status.as_u16() {
            429 => ErrorKind::RateLimited,
            401 | 403 => ErrorKind::Forbidden,
            404 => ErrorKind::NotFound,
            400 => ErrorKind::BadRequest,
            _ => ErrorKind::Unavailable,
        };
        Err(Error::new(
            kind,
            format!("Google Chat refused the message ({status})."),
        ))
    }
}

fn space(to: &str) -> Result<&str, Error> {
    let id = to.strip_prefix("spaces/").unwrap_or_default();
    if id.is_empty()
        || !id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err(Error::field("to", "invalid"));
    }
    Ok(to)
}

impl ChatChannel for GoogleChat {
    fn channel(&self) -> Channel {
        Channel::GOOGLE_CHAT
    }

    fn send<'a>(&'a self, to: &'a str, out: &'a Outgoing) -> Fut<'a, Result<String, Error>> {
        Box::pin(async move {
            let path = format!("/v1/{}/messages", space(to)?);
            let v = self.call("POST", &path, &message_body(out)).await?;
            Ok(v["name"].as_str().unwrap_or_default().to_owned())
        })
    }

    /// Every call carries a token Google signed for this webhook; Chat wants JSON back.
    fn receive<'a>(&'a self, hook: &'a Hook<'a>) -> Fut<'a, Result<HookReply, Error>> {
        Box::pin(async move {
            if hook.get {
                return Err(Error::not_found());
            }
            let token = hook
                .header("authorization")
                .and_then(|h| h.strip_prefix("Bearer "))
                .ok_or_else(|| Error::new(ErrorKind::Unauthenticated, "Invalid or missing token."))?;
            let (claims, _) = self
                .keys
                .verify(token, OffsetDateTime::now_utc().unix_timestamp())
                .await?;
            if !self.from_chat(&claims, hook.at) {
                return Err(Error::new(
                    ErrorKind::Unauthenticated,
                    "Invalid or missing token.",
                ));
            }
            let event: Value =
                serde_json::from_slice(hook.body).map_err(|_| Error::field("body", "invalid"))?;
            Ok(HookReply::Answer {
                updates: Self::parse(&event).into_iter().collect(),
                content_type: "application/json",
                body: "{}",
            })
        })
    }

    fn fetch<'a>(
        &'a self,
        _from: &'a str,
        file: &'a Attached,
        max: usize,
    ) -> Fut<'a, Result<Vec<u8>, Error>> {
        Box::pin(async move {
            let token = self.access_token().await?;
            let client = self.api.client().await?;
            // The name of the resource is a path: its parts are escaped, not its slashes.
            let name: Vec<String> = file.id.split('/').map(crate::segment).collect();
            let res = client
                .get(self.api.url(&format!("/v1/media/{}?alt=media", name.join("/"))))
                .bearer_auth(token.as_str())
                .send()
                .await
                .map_err(|_| unavailable("Google Chat"))?;
            crate::media::read(res, "Google Chat", max).await
        })
    }

    fn check(&self) -> Fut<'_, Result<(), Error>> {
        Box::pin(async { self.access_token().await.map(|_| ()) })
    }

    /// The message loses its buttons and says what was chosen.
    fn settle<'a>(&'a self, _to: &'a str, message_ref: &'a str, text: &'a str) -> Fut<'a, Result<(), Error>> {
        Box::pin(async move {
            let valid = message_ref.starts_with("spaces/")
                && message_ref.len() <= 200
                && message_ref
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '-' | '_' | '.'));
            if !valid {
                return Err(Error::field("message_ref", "invalid"));
            }
            let path = format!("/v1/{message_ref}?updateMask=text,cardsV2");
            let body = json!({ "text": text_of(&Outgoing::text(text)), "cardsV2": [] });
            self.call("PATCH", &path, &body).await.map(|_| ())
        })
    }
}

#[cfg(test)]
mod tests {
    use bragnan_core::redact::Secret;

    use super::*;
    use crate::Button;
    use crate::jwt::test_keys;

    fn app(pem: &str) -> GoogleChat {
        let key = json!({ "type": "service_account", "client_email": "app@p.iam.gserviceaccount.com",
                          "private_key": pem });
        GoogleChat::new(
            &GoogleChatConfig {
                service_account: Secret::new(key.to_string()),
                client_email: "app@p.iam.gserviceaccount.com".into(),
                api_url: "https://chat.googleapis.com".into(),
                token_url: "https://oauth2.googleapis.com/token".into(),
                certs_url: "https://www.googleapis.com/oauth2/v3/certs".into(),
            },
            "https://b.example.test",
        )
        .unwrap_or_else(|e| panic!("{e}"))
    }

    #[tokio::test]
    async fn only_chats_own_token_for_this_webhook_passes() {
        let google = test_keys::pair();
        let mut chat = app(&test_keys::pem(&test_keys::pair()));
        chat.keys = KeySet::fixed(test_keys::jwks(&google, "g1", &[]));
        let now = OffsetDateTime::now_utc().unix_timestamp();
        let claims = json!({ "iss": "https://accounts.google.com", "aud": "https://b.example.test/api/v1/channels/google_chat/webhook",
            "email": CHAT_ISSUER, "email_verified": true, "iat": now, "exp": now + 3600 });
        let event = json!({ "type": "MESSAGE", "eventTime": "2026-12-21T10:00:00Z",
            "space": { "name": "spaces/AAAA1", "type": "DM", "singleUserBotDm": true },
            "user": { "name": "users/42", "displayName": "Ada", "type": "HUMAN" },
            "message": { "name": "spaces/AAAA1/messages/M1", "text": "link ABCD" },
            "common": { "userLocale": "fr" } })
        .to_string();
        let call = |claims: &Value| {
            vec![(
                "authorization".to_owned(),
                format!("Bearer {}", test_keys::token(&google, "g1", claims)),
            )]
        };
        let headers = call(&claims);
        let hook = Hook {
            at: None,
            get: false,
            headers: &headers,
            query: &[],
            body: event.as_bytes(),
        };
        let got = chat.receive(&hook).await.unwrap_or_else(|e| panic!("{e}"));
        let HookReply::Answer {
            updates,
            content_type,
            body,
        } = got
        else {
            panic!("JSON is answered");
        };
        assert_eq!((content_type, body), ("application/json", "{}"));
        assert_eq!(updates[0].from, "spaces/AAAA1");
        assert_eq!(updates[0].lang.as_deref(), Some("fr"));
        for (field, value) in [
            (
                "aud",
                json!("https://elsewhere.test/api/v1/channels/google_chat/webhook"),
            ),
            ("email", json!("someone@p.iam.gserviceaccount.com")),
            ("email_verified", json!(false)),
            ("iss", json!("https://evil.test")),
        ] {
            let mut bad = claims.clone();
            bad[field] = value;
            let headers = call(&bad);
            let hook = Hook {
                headers: &headers,
                ..hook
            };
            assert!(chat.receive(&hook).await.is_err(), "{field}");
        }
        assert!(chat.receive(&Hook { headers: &[], ..hook }).await.is_err());

        // Called by another domain of the instance: the token is for that address, and for no other (ADR-0265).
        let old = "https://old.example.test/api/v1/channels/google_chat/webhook";
        let mut former = claims.clone();
        former["aud"] = json!(old);
        let headers = call(&former);
        let by_the_old = Hook {
            at: Some(old),
            headers: &headers,
            ..hook
        };
        assert!(chat.receive(&by_the_old).await.is_ok());
        assert!(
            chat.receive(&Hook {
                at: None,
                ..by_the_old
            })
            .await
            .is_err()
        );
    }

    #[test]
    fn direct_messages_and_pressed_buttons_are_read() {
        let dm = json!({ "type": "CARD_CLICKED", "eventTime": "2026-12-21T10:00:01Z",
            "space": { "name": "spaces/AAAA1", "spaceType": "DIRECT_MESSAGE" },
            "user": { "name": "users/42", "type": "HUMAN" },
            "message": { "name": "spaces/AAAA1/messages/M2" },
            "common": { "invokedFunction": "choice", "parameters": { "choice": "a:1:y" } } });
        let got = GoogleChat::parse(&dm).unwrap_or_else(|| panic!("a pressed button"));
        assert!(
            matches!(&got.kind, Kind::Button { data, message_ref: Some(m), .. } if data == "a:1:y" && m == "spaces/AAAA1/messages/M2")
        );
        let mut room = dm.clone();
        room["space"] = json!({ "name": "spaces/ROOM", "spaceType": "SPACE" });
        assert_eq!(GoogleChat::parse(&room), None);
        let added = json!({ "type": "ADDED_TO_SPACE", "space": { "name": "spaces/AAAA1", "type": "DM" },
            "message": { "name": "spaces/AAAA1/messages/M3" } });
        assert_eq!(GoogleChat::parse(&added), None);
    }

    #[test]
    fn answers_to_press_are_card_buttons() {
        let out = Outgoing {
            buttons: vec![Button {
                label: "Allow".into(),
                data: "a:1:y".into(),
            }],
            ..Outgoing::markdown("May I **send** it?")
        };
        let body = message_body(&out);
        assert_eq!(body["text"], "May I *send* it?");
        let button = &body["cardsV2"][0]["card"]["sections"][0]["widgets"][0]["buttonList"]["buttons"][0];
        assert_eq!(button["onClick"]["action"]["parameters"][0]["value"], "a:1:y");
        assert!(space("spaces/AAAA1").is_ok() && space("spaces/../x").is_err() && space("users/1").is_err());
        let long = Outgoing::text("é".repeat(5000));
        assert!(text_of(&long).len() <= MAX_BYTES);
    }
}
