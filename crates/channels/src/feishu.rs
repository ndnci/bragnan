// Test values of the services' examples. cspell:ignore ajls
//! A bot of Feishu, or of Lark outside mainland China (ADR-0105,
//! <https://open.feishu.cn/document/server-docs/im-v1/message/events/receive>). The app sends
//! what happens to this instance's webhook, encrypted with its Encrypt Key (AES-256-CBC, the key
//! the SHA-256 of the Encrypt Key) and signed (`X-Lark-Signature`, the SHA-256 of the timestamp,
//! the nonce, the Encrypt Key and the body). The check of the address is not signed: it is
//! answered only when it decrypts and carries the Verification Token.
//!
//! Only direct messages of people are read. Answers go as rich text in Markdown; Feishu's buttons
//! need cards with a callback of their own, so answers are numbered.

use std::sync::Arc;
use std::time::Duration;

use aws_lc_rs::cipher::{AES_256, DecryptionContext, PaddedBlockDecryptingKey, UnboundCipherKey};
use aws_lc_rs::iv::FixedLength;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use bragnan_core::config::{Config, FeishuConfig, FeishuSite};
use bragnan_core::error::{Error, ErrorKind};
use bragnan_net::reqwest::RequestBuilder;
use bragnan_net::reqwest::multipart::{Form, Part};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::sync::Mutex;
use tokio::time::Instant;

use crate::channel::{About, Channel, ChatChannel, Fut, Hook, HookReply};
use crate::{Api, Attached, Inbound, Kind, Outgoing, hex, unavailable};

pub static ABOUT: About = About {
    id: "feishu",
    title: "Feishu / Lark",
    two_way: true,
    confirmed: false,
    setting: "feishu",
    secret_field: "app_secret",
    link: "link {code}",
    stop: "unlink",
    slash: "",
    files: true,
    groups: false,
    topics: "",
    window_hours: None,
    batches: false,
    buttons: false,
    callback: true,
    build,
};

fn build(cfg: &Config) -> Result<Option<Arc<dyn ChatChannel>>, Error> {
    Ok(match &cfg.feishu {
        Some(c) => Some(Arc::new(Feishu::new(c)?)),
        None => None,
    })
}

/// Rich text takes 30 KB; a character takes up to 3 bytes, and the message has its frame.
const MAX_TEXT: usize = 9000;
/// The largest call read: an event is a few kilobytes.
const MAX_BODY: usize = 256 * 1024;
/// Error codes of a token that expired or was replaced: the token is asked for again.
const STALE_TOKEN: [i64; 3] = [99_991_661, 99_991_663, 99_991_668];

pub struct Feishu {
    api: Api,
    accounts: Api,
    site: FeishuSite,
    app_id: String,
    app_secret: String,
    encrypt_key: String,
    verification_token: String,
    /// The app's token and when to ask for a new one.
    token: Mutex<Option<(String, Instant)>>,
}

impl std::fmt::Debug for Feishu {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Feishu").finish_non_exhaustive()
    }
}

fn same(a: &str, b: &str) -> bool {
    aws_lc_rs::constant_time::verify_slices_are_equal(a.as_bytes(), b.as_bytes()).is_ok()
}

/// An `open_id`: `ou_` and letters or digits.
fn open_id(id: &str) -> Option<&str> {
    (id.len() <= 64 && id.starts_with("ou_") && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'))
        .then_some(id)
}

fn refused() -> Error {
    Error::new(ErrorKind::Unauthenticated, "Invalid or missing signature.")
}

impl Feishu {
    pub fn new(cfg: &FeishuConfig) -> Result<Self, Error> {
        Ok(Self {
            api: Api::new(&cfg.api_url, Duration::from_secs(30))?,
            accounts: Api::new(&cfg.token_url, Duration::from_secs(30))?,
            site: cfg.site,
            app_id: cfg.app_id.clone(),
            app_secret: cfg.app_secret.expose().clone(),
            encrypt_key: cfg.encrypt_key.expose().clone(),
            verification_token: cfg.verification_token.expose().clone(),
            token: Mutex::new(None),
        })
    }

    fn title(&self) -> &'static str {
        match self.site {
            FeishuSite::Feishu => "Feishu",
            FeishuSite::Lark => "Lark",
        }
    }

    /// `base64(iv + AES-256-CBC(event))`, the key the SHA-256 of the Encrypt Key.
    pub fn decrypt(&self, encrypted: &str) -> Option<Vec<u8>> {
        let raw = BASE64.decode(encrypted.trim()).ok()?;
        if raw.len() < 32 || raw.len() % 16 != 0 {
            return None;
        }
        let key = Sha256::digest(self.encrypt_key.as_bytes());
        let key = PaddedBlockDecryptingKey::cbc_pkcs7(UnboundCipherKey::new(&AES_256, &key).ok()?).ok()?;
        let mut iv = [0u8; 16];
        iv.copy_from_slice(&raw[..16]);
        let mut data = raw[16..].to_vec();
        let plain = key
            .decrypt(&mut data, DecryptionContext::Iv128(FixedLength::from(iv)))
            .ok()?;
        Some(plain.to_vec())
    }

    pub fn signed(
        &self,
        body: &[u8],
        timestamp: Option<&str>,
        nonce: Option<&str>,
        signature: Option<&str>,
    ) -> bool {
        let (Some(timestamp), Some(nonce), Some(given)) = (timestamp, nonce, signature) else {
            return false;
        };
        let mut h = Sha256::new();
        h.update(timestamp.as_bytes());
        h.update(nonce.as_bytes());
        h.update(self.encrypt_key.as_bytes());
        h.update(body);
        same(&hex(&h.finalize()), &given.to_ascii_lowercase())
    }

    /// A message of a person in a direct chat with the bot; `None` for anything else.
    pub fn parse(&self, event: &Value) -> Option<Inbound> {
        let header = &event["header"];
        if event["schema"].as_str() != Some("2.0")
            || header["event_type"].as_str() != Some("im.message.receive_v1")
            || header["app_id"].as_str() != Some(self.app_id.as_str())
        {
            return None;
        }
        let e = &event["event"];
        if e["sender"]["sender_type"].as_str() != Some("user")
            || e["message"]["chat_type"].as_str() != Some("p2p")
        {
            return None;
        }
        let from = open_id(e["sender"]["sender_id"]["open_id"].as_str()?)?;
        let id = e["message"]["message_id"].as_str().filter(|id| id.len() <= 64)?;
        let kind = match (
            e["message"]["message_type"].as_str(),
            e["message"]["content"].as_str(),
        ) {
            (Some("text"), Some(content)) => {
                let content: Value = serde_json::from_str(content).ok()?;
                Kind::Text {
                    name: String::new(),
                    text: content["text"].as_str()?.to_owned(),
                }
            }
            (Some(t @ ("image" | "audio" | "media" | "file")), Some(content)) => {
                let content: Value = serde_json::from_str(content).ok()?;
                // A file is asked with the message it is in, and as a picture or as a file.
                let (key, what) = match t {
                    "image" => (content["image_key"].as_str(), "image"),
                    _ => (content["file_key"].as_str(), "file"),
                };
                let file = key
                    .and_then(|k| Attached::new(Some(&format!("{what} {id} {k}"))))
                    .map(|f| f.named(content["file_name"].as_str()).spoken(t == "audio"));
                Kind::said("", "", file.into_iter().collect())
            }
            _ => Kind::Other,
        };
        Some(Inbound {
            at: crate::At::default(),
            update_id: id.to_owned(),
            from: from.to_owned(),
            lang: None,
            kind,
        })
    }

    async fn token(&self, fresh: bool) -> Result<String, Error> {
        let mut slot = self.token.lock().await;
        if !fresh
            && let Some((t, until)) = slot.as_ref()
            && Instant::now() < *until
        {
            return Ok(t.clone());
        }
        // Feishu's OAuth endpoint, or Lark's older one: each with its own names.
        let oauth = self.accounts.url("").ends_with("/oauth/v3/token");
        let body = if oauth {
            json!({ "grant_type": "client_credentials", "client_id": self.app_id, "client_secret": self.app_secret })
        } else {
            json!({ "app_id": self.app_id, "app_secret": self.app_secret })
        };
        let client = self.accounts.client().await?;
        let v: Value = client
            .post(self.accounts.url(""))
            .json(&body)
            .send()
            .await
            .map_err(|_| unavailable(self.title()))?
            .json()
            .await
            .map_err(|_| unavailable(self.title()))?;
        let token = v["access_token"]
            .as_str()
            .or_else(|| v["tenant_access_token"].as_str())
            .filter(|_| v["code"].as_i64() == Some(0));
        let Some(token) = token else {
            return Err(Error::new(
                ErrorKind::Forbidden,
                format!("{} refused the app's ID or secret.", self.title()),
            ));
        };
        let life = v["expires_in"]
            .as_u64()
            .or_else(|| v["expire"].as_u64())
            .unwrap_or(600);
        // Asked again well before it ends: Lark gives a new one in its last 30 minutes.
        let until = Instant::now() + Duration::from_secs(life.saturating_sub(1800).max(60));
        *slot = Some((token.to_owned(), until));
        Ok(token.to_owned())
    }

    async fn call(
        &self,
        path: &str,
        fill: impl Fn(RequestBuilder) -> RequestBuilder + Send + Sync,
    ) -> Result<Value, Error> {
        let client = self.api.client().await?;
        let mut fresh = false;
        loop {
            let token = self.token(fresh).await?;
            let res = fill(client.post(self.api.url(path)).bearer_auth(&token))
                .send()
                .await
                .map_err(|_| unavailable(self.title()))?;
            let v: Value = res.json().await.map_err(|_| unavailable(self.title()))?;
            let code = v["code"].as_i64().unwrap_or(-1);
            if code == 0 {
                return Ok(v["data"].clone());
            }
            if STALE_TOKEN.contains(&code) && !fresh {
                fresh = true;
                continue;
            }
            let kind = match code {
                230_002 | 230_013 | 230_034 => ErrorKind::Forbidden,
                230_020 | 99_991_400 => ErrorKind::RateLimited,
                230_025 | 230_001 => ErrorKind::BadRequest,
                _ => ErrorKind::Unavailable,
            };
            return Err(Error::new(
                kind,
                format!("{} refused the message ({code}).", self.title()),
            ));
        }
    }

    async fn message(&self, to: &str, msg_type: &str, content: &Value) -> Result<String, Error> {
        let to = open_id(to).ok_or_else(|| Error::field("chat", "invalid"))?;
        let body = json!({ "receive_id": to, "msg_type": msg_type, "content": content.to_string(),
                           "uuid": uuid::Uuid::new_v4().to_string() });
        let v = self
            .call("/open-apis/im/v1/messages?receive_id_type=open_id", |r| {
                r.json(&body)
            })
            .await?;
        Ok(v["message_id"].as_str().unwrap_or_default().to_owned())
    }
}

impl ChatChannel for Feishu {
    fn channel(&self) -> Channel {
        Channel::FEISHU
    }

    fn send<'a>(&'a self, to: &'a str, out: &'a Outgoing) -> Fut<'a, Result<String, Error>> {
        Box::pin(async move {
            let text = out.rich_headed().fit(MAX_TEXT, crate::format::Rich::markdown);
            let content = json!({ "en_us": { "content": [[{ "tag": "md", "text": text }]] } });
            self.message(to, "post", &content).await
        })
    }

    fn send_picture<'a>(&'a self, to: &'a str, png: Vec<u8>, caption: String) -> Fut<'a, Result<(), Error>> {
        Box::pin(async move {
            let v = self
                .call("/open-apis/im/v1/images", |r| {
                    let image = Part::bytes(png.clone()).file_name("chart.png");
                    r.multipart(Form::new().text("image_type", "message").part("image", image))
                })
                .await?;
            let key = v["image_key"].as_str().ok_or_else(|| unavailable(self.title()))?;
            self.message(to, "image", &json!({ "image_key": key })).await?;
            if !caption.trim().is_empty() {
                self.message(
                    to,
                    "text",
                    &json!({ "text": caption.chars().take(MAX_TEXT).collect::<String>() }),
                )
                .await?;
            }
            Ok(())
        })
    }

    fn webhook(&self, hook: &Hook<'_>) -> Result<HookReply, Error> {
        if hook.get || hook.body.len() > MAX_BODY {
            return Err(Error::not_found());
        }
        let outer: Value = serde_json::from_slice(hook.body).map_err(|_| Error::field("body", "invalid"))?;
        // Every call is encrypted: the Encrypt Key is part of the setup.
        let plain = outer["encrypt"]
            .as_str()
            .and_then(|e| self.decrypt(e))
            .ok_or_else(refused)?;
        let event: Value = serde_json::from_slice(&plain).map_err(|_| refused())?;
        if event["type"].as_str() == Some("url_verification") {
            let token = event["token"].as_str().unwrap_or_default();
            let challenge = event["challenge"].as_str().filter(|c| c.len() <= 256);
            return match challenge {
                Some(c) if same(token, &self.verification_token) => {
                    Ok(HookReply::Json(json!({ "challenge": c })))
                }
                _ => Err(refused()),
            };
        }
        if !self.signed(
            hook.body,
            hook.header("x-lark-request-timestamp"),
            hook.header("x-lark-request-nonce"),
            hook.header("x-lark-signature"),
        ) || !same(
            event["header"]["token"].as_str().unwrap_or_default(),
            &self.verification_token,
        ) {
            return Err(refused());
        }
        Ok(HookReply::Updates(self.parse(&event).into_iter().collect()))
    }

    fn fetch<'a>(
        &'a self,
        _from: &'a str,
        file: &'a Attached,
        max: usize,
    ) -> Fut<'a, Result<Vec<u8>, Error>> {
        Box::pin(async move {
            let mut parts = file.id.splitn(3, ' ');
            let (Some(what), Some(message), Some(key)) = (parts.next(), parts.next(), parts.next()) else {
                return Err(Error::field("file", "invalid"));
            };
            let path = format!(
                "/open-apis/im/v1/messages/{}/resources/{}?type={what}",
                crate::segment(message),
                crate::segment(key)
            );
            let client = self.api.client().await?;
            let token = self.token(false).await?;
            let res = client
                .get(self.api.url(&path))
                .bearer_auth(&token)
                .send()
                .await
                .map_err(|_| unavailable(self.title()))?;
            crate::media::read(res, self.title(), max).await
        })
    }

    fn check(&self) -> Fut<'_, Result<(), Error>> {
        Box::pin(async { self.token(true).await.map(|_| ()) })
    }

    /// Opens a chat with the bot in Feishu. Lark documents no such link for bots.
    fn link_url<'a>(&'a self, _code: &'a str) -> Fut<'a, Option<String>> {
        Box::pin(async move {
            (self.site == FeishuSite::Feishu).then(|| {
                format!(
                    "https://applink.feishu.cn/client/bot/open?appId={}",
                    crate::segment(&self.app_id)
                )
            })
        })
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use aws_lc_rs::cipher::PaddedBlockEncryptingKey;
    use axum::Router;
    use axum::extract::State;
    use axum::routing::post;
    use std::sync::Mutex as StdMutex;

    fn feishu(url: &str, site: FeishuSite) -> Feishu {
        let token_url = match site {
            FeishuSite::Feishu => format!("{url}/oauth/v3/token"),
            FeishuSite::Lark => format!("{url}/open-apis/auth/v3/tenant_access_token/internal"),
        };
        Feishu::new(&FeishuConfig {
            site,
            app_id: "cli_a1".into(),
            app_secret: bragnan_core::redact::Secret::new("as".into()),
            encrypt_key: bragnan_core::redact::Secret::new("test key".into()),
            verification_token: bragnan_core::redact::Secret::new("vt".into()),
            api_url: url.into(),
            token_url,
        })
        .unwrap()
    }

    fn encrypt(key: &str, plain: &[u8]) -> String {
        let key = Sha256::digest(key.as_bytes());
        let key =
            PaddedBlockEncryptingKey::cbc_pkcs7(UnboundCipherKey::new(&AES_256, &key).unwrap()).unwrap();
        let mut data = plain.to_vec();
        let ctx = key.encrypt(&mut data).unwrap();
        let iv: &[u8] = (&ctx).try_into().unwrap();
        BASE64.encode([iv, &data].concat())
    }

    fn message(chat_type: &str) -> Value {
        json!({ "schema": "2.0",
                "header": { "event_id": "e1", "event_type": "im.message.receive_v1", "app_id": "cli_a1", "token": "vt" },
                "event": { "sender": { "sender_id": { "open_id": "ou_7d8a6e" }, "sender_type": "user" },
                           "message": { "message_id": "om_1", "chat_id": "oc_1", "chat_type": chat_type,
                                        "message_type": "text", "content": "{\"text\":\"link 123456\"}" } } })
    }

    #[test]
    fn files_are_asked_with_the_message_they_are_in() {
        let read = |kind: &str, content: Value| {
            let mut v = message("p2p");
            v["event"]["message"]["message_type"] = json!(kind);
            v["event"]["message"]["content"] = json!(content.to_string());
            let f = feishu("https://open.feishu.cn", FeishuSite::Feishu);
            match f.parse(&v).unwrap().kind {
                Kind::Files { mut files, .. } => files.remove(0),
                other => panic!("{other:?}"),
            }
        };
        let picture = read("image", json!({ "image_key": "img_1" }));
        assert_eq!((picture.id.as_str(), picture.voice), ("image om_1 img_1", false));
        let voice = read("audio", json!({ "file_key": "file_1", "duration": 2000 }));
        assert_eq!((voice.id.as_str(), voice.voice), ("file om_1 file_1", true));
        let plan = read("file", json!({ "file_key": "file_2", "file_name": "plan.pdf" }));
        assert_eq!(plan.name.as_deref(), Some("plan.pdf"));
    }

    #[test]
    fn calls_are_decrypted_with_the_encrypt_key() {
        // The example of Feishu's documentation.
        let f = feishu("https://open.feishu.cn", FeishuSite::Feishu);
        assert_eq!(
            f.decrypt("P37w+VZImNgPEO1RBhJ6RtKl7n6zymIbEG1pReEzghk=").unwrap(),
            b"hello world"
        );
        assert!(f.decrypt("not base64").is_none());
    }

    #[test]
    fn the_address_check_needs_the_token_and_messages_the_signature() {
        let f = feishu("https://open.feishu.cn", FeishuSite::Feishu);
        let call = |plain: &Value, headers: &[(String, String)]| {
            let body = json!({ "encrypt": encrypt("test key", plain.to_string().as_bytes()) }).to_string();
            f.webhook(&Hook {
                at: None,
                get: false,
                headers,
                query: &[],
                body: body.as_bytes(),
            })
        };
        let check = json!({ "challenge": "ajls384kdj", "token": "vt", "type": "url_verification" });
        assert_eq!(
            call(&check, &[]).unwrap(),
            HookReply::Json(json!({ "challenge": "ajls384kdj" }))
        );
        let wrong = json!({ "challenge": "ajls384kdj", "token": "other", "type": "url_verification" });
        assert!(call(&wrong, &[]).is_err());

        let body =
            json!({ "encrypt": encrypt("test key", message("p2p").to_string().as_bytes()) }).to_string();
        let mut h = Sha256::new();
        h.update(b"1700000000nonce1test key");
        h.update(body.as_bytes());
        let headers = vec![
            ("x-lark-request-timestamp".to_owned(), "1700000000".to_owned()),
            ("x-lark-request-nonce".to_owned(), "nonce1".to_owned()),
            ("x-lark-signature".to_owned(), hex(&h.finalize())),
        ];
        let signed = f
            .webhook(&Hook {
                at: None,
                get: false,
                headers: &headers,
                query: &[],
                body: body.as_bytes(),
            })
            .unwrap();
        let HookReply::Updates(u) = signed else {
            panic!("updates")
        };
        assert_eq!(u[0].from, "ou_7d8a6e");
        assert_eq!(
            u[0].kind,
            Kind::Text {
                name: String::new(),
                text: "link 123456".into()
            }
        );
        // Unsigned, the same message is refused.
        assert!(call(&message("p2p"), &[]).is_err());
        // A group's message, or another app's, is not read.
        assert!(f.parse(&message("group")).is_none());
        let mut other = message("p2p");
        other["header"]["app_id"] = json!("cli_other");
        assert!(f.parse(&other).is_none());
    }

    type Seen = Arc<StdMutex<Vec<(String, Value)>>>;

    async fn token(State(seen): State<Seen>, axum::Json(body): axum::Json<Value>) -> axum::Json<Value> {
        seen.lock().unwrap().push(("token".into(), body));
        axum::Json(json!({ "code": 0, "tenant_access_token": "t-1", "expire": 7200 }))
    }

    async fn send(
        State(seen): State<Seen>,
        headers: axum::http::HeaderMap,
        axum::Json(body): axum::Json<Value>,
    ) -> axum::Json<Value> {
        assert_eq!(headers["authorization"], "Bearer t-1");
        seen.lock().unwrap().push(("message".into(), body));
        axum::Json(json!({ "code": 0, "data": { "message_id": "om_2" } }))
    }

    #[tokio::test]
    async fn lark_answers_with_its_own_token_as_markdown() {
        let seen: Seen = Arc::default();
        let app = Router::new()
            .route("/open-apis/auth/v3/tenant_access_token/internal", post(token))
            .route("/open-apis/im/v1/messages", post(send))
            .with_state(seen.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let f = feishu(&url, FeishuSite::Lark);
        let id = f.send("ou_7d8a6e", &Outgoing::markdown("**Hi**")).await.unwrap();
        assert_eq!(id, "om_2");
        let seen = seen.lock().unwrap().clone();
        assert_eq!(seen[0].1, json!({ "app_id": "cli_a1", "app_secret": "as" }));
        let sent = &seen[1].1;
        assert_eq!(sent["receive_id"], "ou_7d8a6e");
        assert_eq!(sent["msg_type"], "post");
        let content: Value = serde_json::from_str(sent["content"].as_str().unwrap()).unwrap();
        assert_eq!(
            content["en_us"]["content"][0][0],
            json!({ "tag": "md", "text": "**Hi**" })
        );
        assert!(f.send("../x", &Outgoing::text("x")).await.is_err());
    }
}
