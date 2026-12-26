//! The Telegram Bot API (<https://core.telegram.org/bots/api>): updates by long polling or by
//! webhook, plain-text messages (no Markdown or HTML, so nothing in a reply is interpreted) and
//! inline buttons. Only private chats are handled; groups are ignored.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bragnan_core::config::{Config, TelegramConfig};
use bragnan_core::error::{Error, ErrorKind};
use bragnan_net::reqwest::RequestBuilder;
use bragnan_net::reqwest::multipart::{Form, Part};
use serde_json::{Value, json};
use tokio::sync::{Mutex, OnceCell};

use crate::channel::{About, Channel, ChatChannel, Fut, Hook, HookReply, MenuCommand, Menus};
use crate::{Api, Attached, Inbound, Kind, Outgoing, bounded, unavailable};

pub static ABOUT: About = About {
    id: "telegram",
    title: "Telegram",
    two_way: true,
    confirmed: true,
    setting: "telegram",
    secret_field: "bot_token",
    link: "/start {code}",
    stop: "/unlink",
    slash: "/",
    files: true,
    window_hours: None,
    batches: false,
    buttons: true,
    callback: false,
    build,
};

fn build(cfg: &Config) -> Result<Option<Arc<dyn ChatChannel>>, Error> {
    Ok(match &cfg.telegram {
        Some(t) => Some(Arc::new(Telegram::new(t)?)),
        None => None,
    })
}

/// How long one `getUpdates` call waits for news.
pub const POLL_SECONDS: u64 = 25;

pub struct Telegram {
    api: Api,
    token: String,
    webhook_secret: Option<String>,
    username: OnceCell<String>,
    /// Whether the bot has forum topics in private chats, read from `getMe` every ten minutes.
    topics: Mutex<Option<(Instant, bool)>>,
}

impl std::fmt::Debug for Telegram {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Telegram").finish_non_exhaustive()
    }
}

impl Telegram {
    pub fn new(cfg: &TelegramConfig) -> Result<Self, Error> {
        Ok(Self {
            api: Api::new(&cfg.api_url, Duration::from_secs(POLL_SECONDS + 15))?,
            token: cfg.token.expose().clone(),
            webhook_secret: cfg.webhook_secret.as_ref().map(|s| s.expose().clone()),
            username: OnceCell::new(),
            topics: Mutex::new(None),
        })
    }

    /// Updates arrive by webhook (a secret is configured) rather than by polling.
    pub fn uses_webhook(&self) -> bool {
        self.webhook_secret.is_some()
    }

    /// Whether a webhook call carries the configured secret (constant-time comparison).
    pub fn webhook_allowed(&self, header: Option<&str>) -> bool {
        match (&self.webhook_secret, header) {
            (Some(secret), Some(given)) => {
                aws_lc_rs::constant_time::verify_slices_are_equal(secret.as_bytes(), given.as_bytes()).is_ok()
            }
            _ => false,
        }
    }

    async fn call(&self, method: &str, body: Value) -> Result<Value, Error> {
        self.ask(method, |r| r.json(&body)).await
    }

    async fn ask(
        &self,
        method: &str,
        fill: impl FnOnce(RequestBuilder) -> RequestBuilder + Send,
    ) -> Result<Value, Error> {
        let client = self.api.client().await?;
        // The token is part of the path: errors are never shown with their URL.
        let res = fill(client.post(self.api.url(&format!("/bot{}/{method}", self.token))))
            .send()
            .await
            .map_err(|_| unavailable("Telegram"))?;
        let status = res.status();
        let v: Value = res.json().await.map_err(|_| unavailable("Telegram"))?;
        if v["ok"].as_bool() == Some(true) {
            return Ok(v["result"].clone());
        }
        let kind = match status.as_u16() {
            // The person blocked the bot, or the chat is gone.
            403 => ErrorKind::Forbidden,
            // Not a bot (any more): a wrong or revoked token.
            401 | 404 => ErrorKind::Unauthenticated,
            400 => ErrorKind::BadRequest,
            429 => ErrorKind::RateLimited,
            _ => ErrorKind::Unavailable,
        };
        Err(Error::new(kind, format!("Telegram refused {method} ({status}).")))
    }

    /// Telegram gives the path of a file, good for an hour, then the file itself. The token is in the
    /// address: no error shows it.
    async fn file(&self, id: &str, max: usize) -> Result<Vec<u8>, Error> {
        let v = self.call("getFile", json!({ "file_id": id })).await?;
        let path = v["file_path"]
            .as_str()
            .filter(|p| {
                !p.contains("..")
                    && p.bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'_' | b'-' | b'.'))
            })
            .ok_or_else(|| unavailable("Telegram"))?;
        let client = self.api.client().await?;
        let res = client
            .get(self.api.url(&format!("/file/bot{}/{path}", self.token)))
            .send()
            .await
            .map_err(|_| unavailable("Telegram"))?;
        crate::media::read(res, "Telegram", max).await
    }

    /// The bot's user name, for `https://t.me/<name>?start=<code>` links.
    pub async fn username(&self) -> Result<String, Error> {
        self.username
            .get_or_try_init(|| async {
                let me = self.call("getMe", json!({})).await?;
                me["username"]
                    .as_str()
                    .map(str::to_owned)
                    .ok_or_else(|| unavailable("Telegram"))
            })
            .await
            .cloned()
    }

    /// Waits up to [`POLL_SECONDS`] for updates after `offset`; returns them with the next offset.
    pub async fn updates(&self, offset: i64) -> Result<(Vec<Inbound>, i64), Error> {
        let result = self
            .call(
                "getUpdates",
                json!({ "offset": offset, "timeout": POLL_SECONDS,
                        "allowed_updates": ["message", "callback_query"] }),
            )
            .await?;
        let mut next = offset;
        let mut out = Vec::new();
        for u in result.as_array().into_iter().flatten() {
            if let Some(id) = u["update_id"].as_i64() {
                next = next.max(id + 1);
            }
            if let Some(i) = parse_update(u) {
                out.push(i);
            }
        }
        Ok((out, next))
    }

    /// Fills the menu beside the message box, in private chats: one list per language, which Telegram
    /// chooses by the language of the person's app, and one for all the others.
    pub async fn set_menu(&self, menus: &Menus) -> Result<(), Error> {
        for (i, (locale, commands)) in menus.iter().enumerate() {
            if i == 0 {
                self.call("setMyCommands", menu_body(None, commands)).await?;
            }
            self.call("setMyCommands", menu_body(Some(locale), commands))
                .await?;
        }
        // The button opens the list, also for a bot whose button was set to something else before.
        self.call(
            "setChatMenuButton",
            json!({ "menu_button": { "type": "commands" } }),
        )
        .await
        .map(|_| ())
    }

    /// Points Telegram at this instance's webhook (or back to polling with `None`).
    pub async fn set_webhook(&self, url: Option<&str>) -> Result<(), Error> {
        match (url, &self.webhook_secret) {
            (Some(url), Some(secret)) => self
                .call(
                    "setWebhook",
                    json!({ "url": url, "secret_token": secret,
                            "allowed_updates": ["message", "callback_query"] }),
                )
                .await
                .map(|_| ()),
            _ => self
                .call("deleteWebhook", json!({ "drop_pending_updates": false }))
                .await
                .map(|_| ()),
        }
    }

    pub async fn send(&self, chat_id: &str, out: &Outgoing) -> Result<String, Error> {
        let m = self.call("sendMessage", message_body(chat_id, out)).await?;
        Ok(m["message_id"]
            .as_i64()
            .map(|i| i.to_string())
            .unwrap_or_default())
    }

    /// A picture with a few words under it (`sendPhoto`).
    pub async fn send_picture(&self, chat_id: &str, png: Vec<u8>, caption: String) -> Result<(), Error> {
        let photo = Part::bytes(png)
            .file_name("chart.png")
            .mime_str("image/png")
            .map_err(Error::internal)?;
        let form = Form::new()
            .text("chat_id", chat_id.to_owned())
            .text("caption", caption)
            .part("photo", photo);
        self.ask("sendPhoto", |r| r.multipart(form)).await.map(|_| ())
    }

    /// Whether the bot has forum topic mode on in private chats (`has_topics_enabled` of
    /// `getMe`, Bot API 9.3+). Read again every ten minutes; `false` when Telegram cannot say.
    pub async fn topics_enabled(&self) -> bool {
        let mut slot = self.topics.lock().await;
        if let Some((at, on)) = *slot
            && at.elapsed() < Duration::from_secs(600)
        {
            return on;
        }
        let on = match self.call("getMe", json!({})).await {
            Ok(me) => me["has_topics_enabled"].as_bool().unwrap_or(false),
            Err(_) => false,
        };
        *slot = Some((Instant::now(), on));
        on
    }

    /// Creates a topic in the private chat with the person (`createForumTopic`, Bot API 9.4+);
    /// returns its `message_thread_id`.
    pub async fn create_topic(&self, chat_id: &str, name: &str) -> Result<i64, Error> {
        let name: String = name.chars().take(crate::HEADING_MAX).collect();
        let topic = self
            .call("createForumTopic", json!({ "chat_id": chat_id, "name": name }))
            .await?;
        topic["message_thread_id"]
            .as_i64()
            .ok_or_else(|| unavailable("Telegram"))
    }

    /// Shows "typing…" while the assistant works.
    pub async fn typing(&self, chat_id: &str) {
        let _ = self
            .call(
                "sendChatAction",
                json!({ "chat_id": chat_id, "action": "typing" }),
            )
            .await;
    }

    /// Stops the spinner on a pressed button, with an optional short notice.
    pub async fn answer_button(&self, callback_id: &str, notice: Option<&str>) {
        let mut body = json!({ "callback_query_id": callback_id });
        if let Some(n) = notice {
            body["text"] = json!(n.chars().take(200).collect::<String>());
        }
        let _ = self.call("answerCallbackQuery", body).await;
    }

    /// Replaces a message's text, which also removes its buttons.
    pub async fn settle(&self, chat_id: &str, message_id: &str, text: &str) -> Result<(), Error> {
        let id: i64 = message_id
            .parse()
            .map_err(|_| Error::field("message_ref", "invalid"))?;
        self.call(
            "editMessageText",
            json!({ "chat_id": chat_id, "message_id": id, "text": bounded(text) }),
        )
        .await
        .map(|_| ())
    }
}

/// The `setMyCommands` body, for one language or for every other one.
fn menu_body(locale: Option<&str>, commands: &[MenuCommand]) -> Value {
    let commands: Vec<Value> = commands
        .iter()
        .map(|c| json!({ "command": c.name, "description": c.line(256) }))
        .collect();
    let mut body = json!({ "commands": commands, "scope": { "type": "all_private_chats" } });
    if let Some(l) = locale {
        body["language_code"] = json!(l);
    }
    body
}

/// The `sendMessage` body: the text and, beside it, what its parts are (entities, no parse mode, so
/// nothing in the text is interpreted), in a topic when one is given, otherwise under the subject's
/// name in bold, and buttons: on one row when they are few and short, else one under the other.
pub fn message_body(chat_id: &str, out: &Outgoing) -> Value {
    let rich = out.rich_headed();
    let mut body = json!({ "chat_id": chat_id, "text": rich.text,
                           "link_preview_options": { "is_disabled": true } });
    let entities = rich.telegram_entities();
    if !entities.is_empty() {
        body["entities"] = json!(entities);
    }
    if let Some(thread) = out.thread.as_deref().and_then(|t| t.parse::<i64>().ok()) {
        body["message_thread_id"] = json!(thread);
    }
    if !out.buttons.is_empty() {
        let buttons = out.buttons.iter();
        let buttons = buttons.map(|b| json!({ "text": b.label, "callback_data": b.data }));
        let together = out.buttons.len() <= 3 && out.buttons.iter().all(|b| b.label.chars().count() <= 14);
        let rows: Vec<Vec<Value>> = if together {
            vec![buttons.collect()]
        } else {
            buttons.map(|b| vec![b]).collect()
        };
        body["reply_markup"] = json!({ "inline_keyboard": rows });
    }
    body
}

/// The file of a message; Telegram sends one a message, also in an album.
fn attached(m: &Value) -> Option<Attached> {
    let of = |v: &Value, voice: bool| {
        Some(
            Attached::new(v["file_id"].as_str())?
                .named(v["file_name"].as_str())
                .typed(v["mime_type"].as_str())
                .sized(v["file_size"].as_u64())
                .spoken(voice),
        )
    };
    if m["voice"].is_object() {
        return of(&m["voice"], true);
    }
    // The same picture in several sizes, the largest last.
    if let Some(p) = m["photo"].as_array().and_then(|p| p.last()) {
        return of(p, false).map(|f| f.typed(Some("image/jpeg")));
    }
    ["audio", "document", "video", "video_note"]
        .iter()
        .find(|k| m[**k].is_object())
        .and_then(|k| of(&m[*k], false))
}

/// One update from `getUpdates` or the webhook; `None` for what is not handled (groups, edits…).
pub fn parse_update(u: &Value) -> Option<Inbound> {
    let update_id = u["update_id"].as_i64()?.to_string();
    let lang = |from: &Value| {
        from["language_code"]
            .as_str()
            .map(|l| l.chars().take(16).collect())
    };
    if let Some(q) = u.get("callback_query") {
        let chat = &q["message"]["chat"];
        if chat["type"].as_str() != Some("private") {
            return None;
        }
        return Some(Inbound {
            update_id,
            from: chat["id"].as_i64()?.to_string(),
            lang: lang(&q["from"]),
            kind: Kind::Button {
                data: q["data"].as_str().unwrap_or_default().to_owned(),
                callback_id: q["id"].as_str().map(str::to_owned),
                message_ref: q["message"]["message_id"].as_i64().map(|i| i.to_string()),
            },
        });
    }
    let m = u.get("message")?;
    if m["chat"]["type"].as_str() != Some("private") {
        return None;
    }
    let from = m["chat"]["id"].as_i64()?.to_string();
    let first = m["from"]["first_name"].as_str().unwrap_or_default();
    let user = m["from"]["username"].as_str().map(|u| format!("@{u}"));
    let name = user.unwrap_or_else(|| first.to_owned());
    let text = m["text"].as_str().or(m["caption"].as_str()).unwrap_or_default();
    let kind = Kind::said(&name, text, attached(m).into_iter().collect());
    Some(Inbound {
        update_id,
        from,
        lang: lang(&m["from"]),
        kind,
    })
}

impl ChatChannel for Telegram {
    fn channel(&self) -> Channel {
        Channel::TELEGRAM
    }

    fn send<'a>(&'a self, to: &'a str, out: &'a Outgoing) -> Fut<'a, Result<String, Error>> {
        Box::pin(Telegram::send(self, to, out))
    }

    /// Telegram sends one update with its secret token; it does not check subscriptions.
    fn webhook(&self, hook: &Hook<'_>) -> Result<HookReply, Error> {
        if hook.get {
            return Err(Error::not_found());
        }
        if !self.webhook_allowed(hook.header("x-telegram-bot-api-secret-token")) {
            return Err(Error::new(
                ErrorKind::Unauthenticated,
                "Invalid or missing secret token.",
            ));
        }
        let update: Value = serde_json::from_slice(hook.body).map_err(|_| Error::field("body", "invalid"))?;
        Ok(HookReply::Updates(parse_update(&update).into_iter().collect()))
    }

    fn fetch<'a>(
        &'a self,
        _from: &'a str,
        file: &'a Attached,
        max: usize,
    ) -> Fut<'a, Result<Vec<u8>, Error>> {
        Box::pin(async move { self.file(&file.id, max).await })
    }

    fn check(&self) -> Fut<'_, Result<(), Error>> {
        Box::pin(async { self.username().await.map(|_| ()) })
    }

    fn address(&self) -> Fut<'_, Option<String>> {
        Box::pin(async { self.username().await.ok().map(|u| format!("@{u}")) })
    }

    fn link_url<'a>(&'a self, code: &'a str) -> Fut<'a, Option<String>> {
        Box::pin(async move {
            let bot = self.username().await.ok()?;
            Some(format!("https://t.me/{bot}?start={code}"))
        })
    }

    fn send_picture<'a>(&'a self, to: &'a str, png: Vec<u8>, caption: String) -> Fut<'a, Result<(), Error>> {
        Box::pin(Telegram::send_picture(self, to, png, caption))
    }

    fn settle<'a>(&'a self, to: &'a str, message_ref: &'a str, text: &'a str) -> Fut<'a, Result<(), Error>> {
        Box::pin(Telegram::settle(self, to, message_ref, text))
    }

    fn acknowledge<'a>(&'a self, callback_id: &'a str, notice: Option<&'a str>) -> Fut<'a, bool> {
        Box::pin(async move {
            self.answer_button(callback_id, notice).await;
            true
        })
    }

    fn typing<'a>(&'a self, to: &'a str) -> Fut<'a, ()> {
        Box::pin(Telegram::typing(self, to))
    }

    fn topics(&self) -> Fut<'_, bool> {
        Box::pin(self.topics_enabled())
    }

    fn create_topic<'a>(&'a self, to: &'a str, name: &'a str) -> Fut<'a, Result<String, Error>> {
        Box::pin(async move {
            Telegram::create_topic(self, to, name)
                .await
                .map(|t| t.to_string())
        })
    }

    fn polls(&self) -> bool {
        !self.uses_webhook()
    }

    fn poll<'a>(&'a self, cursor: &'a str) -> Fut<'a, Result<(Vec<Inbound>, String), Error>> {
        Box::pin(async move {
            let offset = cursor.parse().unwrap_or(0);
            let (updates, after) = self.updates(offset).await?;
            Ok((updates, after.to_string()))
        })
    }

    fn set_menu<'a>(&'a self, menus: &'a Menus) -> Fut<'a, Result<(), Error>> {
        Box::pin(Telegram::set_menu(self, menus))
    }

    fn set_webhook<'a>(&'a self, url: Option<&'a str>) -> Fut<'a, Result<(), Error>> {
        Box::pin(Telegram::set_webhook(self, url))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn private_messages_and_buttons_are_read_groups_are_not() {
        let text = json!({ "update_id": 7, "message": { "message_id": 1, "text": "/start ABCD",
            "chat": { "id": 42, "type": "private" }, "from": { "id": 42, "first_name": "Ada", "username": "ada" } } });
        assert_eq!(
            parse_update(&text),
            Some(Inbound {
                update_id: "7".into(),
                from: "42".into(),
                lang: None,
                kind: Kind::Text {
                    name: "@ada".into(),
                    text: "/start ABCD".into()
                }
            })
        );
        let button = json!({ "update_id": 8, "callback_query": { "id": "cb1", "data": "a:x:y",
            "from": { "id": 42, "language_code": "fr" },
            "message": { "message_id": 5, "chat": { "id": 42, "type": "private" } } } });
        assert_eq!(
            parse_update(&button),
            Some(Inbound {
                update_id: "8".into(),
                from: "42".into(),
                lang: Some("fr".into()),
                kind: Kind::Button {
                    data: "a:x:y".into(),
                    callback_id: Some("cb1".into()),
                    message_ref: Some("5".into())
                }
            })
        );
        let group =
            json!({ "update_id": 9, "message": { "text": "hi", "chat": { "id": -5, "type": "group" } } });
        assert_eq!(parse_update(&group), None);
        let photo =
            json!({ "update_id": 10, "message": { "photo": [], "chat": { "id": 42, "type": "private" } } });
        assert_eq!(
            parse_update(&photo),
            Some(Inbound {
                update_id: "10".into(),
                from: "42".into(),
                lang: None,
                kind: Kind::Other
            })
        );
    }

    #[test]
    fn an_answer_is_laid_out_with_entities() {
        let b = message_body("42", &Outgoing::markdown("**Porto** 🎮 `a*b`").headed("Trip"));
        assert_eq!(b["text"], "Trip\nPorto 🎮 a*b");
        assert_eq!(
            b["entities"],
            json!([{ "type": "bold", "offset": 0, "length": 4 },
                   { "type": "bold", "offset": 5, "length": 5 },
                   { "type": "code", "offset": 14, "length": 3 }])
        );
        assert_eq!(b.get("parse_mode"), None);
        // Anything else is sent as it is.
        let plain = message_body("42", &Outgoing::text("**not** marked"));
        assert_eq!(plain["text"], "**not** marked");
        assert_eq!(plain.get("entities"), None);
    }

    #[test]
    fn buttons_are_on_one_row_when_they_fit() {
        let with = |labels: &[&str]| {
            let button = |l: &&str| crate::Button {
                label: (*l).to_owned(),
                data: "x".into(),
            };
            let out = Outgoing {
                buttons: labels.iter().map(button).collect(),
                ..Outgoing::text("Which one?")
            };
            let rows = message_body("42", &out)["reply_markup"]["inline_keyboard"].clone();
            rows.as_array().map_or(0, Vec::len)
        };
        assert_eq!(with(&["Allow", "Deny"]), 1);
        assert_eq!(with(&["The fast train at 9:12", "The slow one"]), 2);
        assert_eq!(with(&["1", "2", "3", "4"]), 4);
    }

    #[test]
    fn subjects_go_to_their_topic_or_start_in_bold() {
        let out = Outgoing::text("In stock at 499 €").headed("PS5 ✨ alert");
        let b = message_body("42", &out);
        assert_eq!(b["text"], "PS5 ✨ alert\nIn stock at 499 €");
        assert_eq!(b["entities"][0]["type"], "bold");
        assert_eq!(b["entities"][0]["offset"], 0);
        // "✨" is one UTF-16 unit; an emoji outside the basic plane would count two.
        assert_eq!(b["entities"][0]["length"], 11);
        assert_eq!(b.get("parse_mode"), None);
        assert_eq!(b.get("message_thread_id"), None);
        let two = message_body("42", &Outgoing::text("x").headed("🎮"));
        assert_eq!(two["entities"][0]["length"], 2);
        let topic = message_body("42", &out.clone().in_thread(Some("9".into())));
        assert_eq!(topic["text"], "In stock at 499 €");
        assert_eq!(topic["message_thread_id"], 9);
        assert_eq!(topic.get("entities"), None);
        let plain = message_body("42", &Outgoing::text("hi"));
        assert_eq!(plain.get("entities"), None);
    }

    #[test]
    fn the_webhook_needs_the_secret() {
        let cfg = |secret: Option<&str>| TelegramConfig {
            token: bragnan_core::redact::Secret::new("1:a".into()),
            webhook_secret: secret.map(|s| bragnan_core::redact::Secret::new(s.into())),
            api_url: "https://api.telegram.org".into(),
        };
        let t = Telegram::new(&cfg(Some("s3cret-value-0123"))).unwrap_or_else(|e| panic!("{e}"));
        assert!(t.webhook_allowed(Some("s3cret-value-0123")));
        assert!(!t.webhook_allowed(Some("s3cret-value-0124")));
        assert!(!t.webhook_allowed(None));
        let polling = Telegram::new(&cfg(None)).unwrap_or_else(|e| panic!("{e}"));
        assert!(!polling.uses_webhook() && polling.polls());
        assert!(!polling.webhook_allowed(Some("anything")));
        let hook = |secret: &str| {
            let headers = [("x-telegram-bot-api-secret-token".to_owned(), secret.to_owned())];
            let body = br#"{"update_id":3,"message":{"text":"hi","chat":{"id":7,"type":"private"}}}"#;
            ChatChannel::webhook(
                &t,
                &Hook {
                    get: false,
                    headers: &headers,
                    query: &[],
                    body,
                },
            )
        };
        assert!(matches!(hook("s3cret-value-0123"), Ok(HookReply::Updates(u)) if u.len() == 1));
        assert!(hook("wrong").is_err());
    }
}
