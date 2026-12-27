//! Slack (<https://docs.slack.dev/>): an app of the workspace in Socket Mode. The worker opens the
//! connection (`apps.connections.open`, with the app-level token), so no public address is needed
//! and nothing arrives by webhook; every envelope is acknowledged at once. Direct messages to the
//! app (`message.im`) and its buttons (`block_actions`) are read; answers use Slack's `mrkdwn`.
//!
//! A channel the app was added to is a group, and a thread a topic, in a channel as in direct messages
//! (ADR-0186). Every message of a channel arrives with `message.channels` or `message.groups`, only those that
//! mention the app with `app_mention`: the same message may come both ways, and is then handled once.

use std::sync::Arc;
use std::time::Duration;

use bragnan_core::config::{Config, SlackConfig};
use bragnan_core::error::{Error, ErrorKind};
use bragnan_net::reqwest::RequestBuilder;
use bragnan_net::ws::WebSocket;
use serde_json::{Value, json};
use tokio::sync::{Mutex, OnceCell};

use crate::channel::{About, Channel, ChatChannel, Fut, Hook, HookReply};
use crate::places::{Named, unnamed};
use crate::socket::{self, Read};
use crate::{Api, At, Attached, FormBody, GroupFacts, Inbound, Kind, Outgoing, unavailable};

pub static ABOUT: About = About {
    id: "slack",
    title: "Slack",
    two_way: true,
    confirmed: false,
    setting: "slack",
    secret_field: "bot_token",
    link: "link {code}",
    stop: "unlink",
    slash: "",
    files: true,
    groups: true,
    topics: "thread",
    window_hours: None,
    batches: false,
    buttons: true,
    callback: false,
    build,
};

fn build(cfg: &Config) -> Result<Option<Arc<dyn ChatChannel>>, Error> {
    Ok(match &cfg.slack {
        Some(s) => Some(Arc::new(Slack::new(s)?)),
        None => None,
    })
}

/// A section of blocks holds at most 3,000 characters; a message's text 4,000.
const MAX_SECTION: usize = 3000;
const MAX_TEXT: usize = 3900;

/// Who the app is: its bot user, its workspace and the app's id (for links).
struct Me {
    /// Its id, which mentions hold (`<@U123>`).
    id: String,
    user: String,
    team: String,
    app: Option<String>,
}

pub struct Slack {
    api: Api,
    bot_token: String,
    app_token: String,
    me: OnceCell<Me>,
    socket: Mutex<Option<WebSocket>>,
}

impl Slack {
    pub fn new(cfg: &SlackConfig) -> Result<Self, Error> {
        Ok(Self {
            api: Api::new(&cfg.api_url, Duration::from_secs(30))?,
            bot_token: cfg.bot_token.expose().clone(),
            app_token: cfg.app_token.expose().clone(),
            me: OnceCell::new(),
            socket: Mutex::new(None),
        })
    }

    async fn call_with(
        &self,
        token: &str,
        method: &str,
        fill: impl FnOnce(RequestBuilder) -> RequestBuilder + Send,
    ) -> Result<Value, Error> {
        let client = self.api.client().await?;
        let res = fill(
            client
                .post(self.api.url(&format!("/{method}")))
                .bearer_auth(token),
        )
        .send()
        .await
        .map_err(|_| unavailable("Slack"))?;
        let status = res.status();
        let v: Value = res.json().await.map_err(|_| unavailable("Slack"))?;
        if v["ok"].as_bool() == Some(true) {
            return Ok(v);
        }
        let error = v["error"].as_str().unwrap_or("unknown");
        let kind = match error {
            "invalid_auth" | "not_authed" | "account_inactive" | "token_revoked" | "token_expired" => {
                ErrorKind::Unauthenticated
            }
            "ratelimited" => ErrorKind::RateLimited,
            "channel_not_found"
            | "not_in_channel"
            | "is_archived"
            | "missing_scope"
            | "not_allowed_token_type" => ErrorKind::Forbidden,
            _ if status.as_u16() == 429 => ErrorKind::RateLimited,
            _ => ErrorKind::Unavailable,
        };
        // Slack's error names are safe to show: they hold no data.
        let error: String = error
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '_')
            .take(60)
            .collect();
        Err(Error::new(kind, format!("Slack refused {method} ({error}).")))
    }

    async fn call(&self, method: &str, body: Value) -> Result<Value, Error> {
        self.call_with(&self.bot_token, method, |r| r.json(&body)).await
    }

    async fn me(&self) -> Result<&Me, Error> {
        self.me
            .get_or_try_init(|| async {
                let a = self.call("auth.test", json!({})).await?;
                let app = match a["bot_id"].as_str() {
                    Some(bot) => self
                        .call_with(&self.bot_token, "bots.info", |r| r.form_body(&[("bot", bot)]))
                        .await
                        .ok()
                        .and_then(|b| b["bot"]["app_id"].as_str().map(str::to_owned)),
                    None => None,
                };
                Ok(Me {
                    id: a["user_id"].as_str().unwrap_or_default().to_owned(),
                    user: a["user"].as_str().unwrap_or_default().to_owned(),
                    team: a["team_id"].as_str().unwrap_or_default().to_owned(),
                    app,
                })
            })
            .await
    }

    /// Opens the Socket Mode connection: a fresh address each time.
    async fn connect(&self) -> Result<WebSocket, Error> {
        let v = self
            .call_with(&self.app_token, "apps.connections.open", |r| r)
            .await?;
        let url = v["url"].as_str().ok_or_else(|| unavailable("Slack"))?;
        socket::open(url, self.api.policy(), &[], "Slack").await
    }

    /// Waits a little for envelopes; acknowledges each one at once.
    async fn listen(&self) -> Result<Vec<Inbound>, Error> {
        let me = &self.me().await?.id;
        let mut slot = self.socket.lock().await;
        if slot.is_none() {
            *slot = Some(self.connect().await?);
        }
        let Some(ws) = slot.as_mut() else {
            return Err(unavailable("Slack"));
        };
        let until = tokio::time::Instant::now() + socket::WAIT;
        let mut out = Vec::new();
        loop {
            let read = match socket::read(ws, until, "Slack").await {
                Ok(r) => r,
                Err(e) => {
                    *slot = None;
                    return if out.is_empty() { Err(e) } else { Ok(out) };
                }
            };
            let Read::Json(v) = read else {
                return Ok(out);
            };
            match v["type"].as_str() {
                // Slack is about to close this connection: a new one is opened.
                Some("disconnect") => {
                    *slot = None;
                    return Ok(out);
                }
                Some("hello") | None => {}
                Some(_) => {
                    if let Some(id) = v["envelope_id"].as_str() {
                        socket::send(ws, &json!({ "envelope_id": id }), "Slack").await?;
                    }
                    out.extend(parse_envelope(&v, me));
                    if !out.is_empty() {
                        return Ok(out);
                    }
                }
            }
        }
    }
}

/// Where a message is: direct messages have an id that begins with `D`, everything else is a group.
fn place(channel: &str, user: Option<&str>, thread: Option<&str>) -> At {
    let at = At {
        group: (!channel.starts_with('D')).then(Named::default),
        ..At::private(user.map(str::to_owned))
    };
    at.in_topic(thread.map(str::to_owned), None)
}

/// One envelope of Socket Mode; `None` for what is not a message of a person or a button of the app. `me`: the
/// app's own user, to see that a message mentions it.
pub fn parse_envelope(v: &Value, me: &str) -> Option<Inbound> {
    let p = &v["payload"];
    match v["type"].as_str()? {
        "events_api" => {
            let e = &p["event"];
            // Messages of people only: not the app's own, not edits or joins.
            if !matches!(e["type"].as_str(), Some("message" | "app_mention"))
                || e.get("bot_id").is_some_and(|b| !b.is_null())
                || e["subtype"]
                    .as_str()
                    .is_some_and(|s| s != "file_share" && s != "thread_broadcast")
            {
                return None;
            }
            let channel = e["channel"].as_str()?;
            let ts = e["ts"].as_str().unwrap_or_default();
            let mut at = place(
                channel,
                e["user"].as_str(),
                e["thread_ts"].as_str().filter(|t| *t != ts),
            );
            let mut text = e["text"].as_str().unwrap_or_default().to_owned();
            let update_id = if at.group.is_some() {
                (text, at.mentioned) = unnamed(&text, &[&format!("<@{me}>")]);
                // The same for the two events of one message.
                format!("{channel}:{ts}")
            } else {
                p["event_id"].as_str()?.to_owned()
            };
            Some(Inbound {
                update_id,
                from: channel.to_owned(),
                at,
                lang: None,
                kind: Kind::said(
                    e["user"].as_str().unwrap_or_default(),
                    &unescape(&text),
                    attached(e),
                ),
            })
        }
        "interactive" if p["type"].as_str() == Some("block_actions") => {
            let channel = p["channel"]["id"]
                .as_str()
                .or(p["container"]["channel_id"].as_str())?;
            Some(Inbound {
                at: place(
                    channel,
                    p["user"]["id"].as_str(),
                    p["container"]["thread_ts"].as_str(),
                ),
                update_id: v["envelope_id"].as_str()?.to_owned(),
                from: channel.to_owned(),
                lang: p["user"]["locale"].as_str().map(|l| l.chars().take(16).collect()),
                kind: Kind::Button {
                    data: p["actions"][0]["value"].as_str().unwrap_or_default().to_owned(),
                    callback_id: None,
                    message_ref: p["container"]["message_ts"].as_str().map(str::to_owned),
                },
            })
        }
        _ => None,
    }
}

/// The files of a message; one kept elsewhere (a Google document) is only a link, and stays out.
fn attached(e: &Value) -> Vec<Attached> {
    let files = e["files"].as_array().into_iter().flatten();
    files
        .filter(|f| f["is_external"].as_bool() != Some(true) && f["mode"].as_str() != Some("external"))
        .filter_map(|f| {
            let url = f["url_private_download"].as_str().or(f["url_private"].as_str());
            Some(
                Attached::new(url)?
                    .named(f["name"].as_str())
                    .typed(f["mimetype"].as_str())
                    .sized(f["size"].as_u64())
                    .spoken(f["subtype"].as_str() == Some("slack_audio")),
            )
        })
        .collect()
}

/// What a person typed: Slack escapes `&`, `<` and `>`.
fn unescape(text: &str) -> String {
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

/// The `chat.postMessage` body: `mrkdwn` text, and buttons in an actions block.
pub fn message_body(channel: &str, out: &Outgoing) -> Value {
    let mut body = untopped(channel, out);
    if let Some(thread) = &out.thread {
        body["thread_ts"] = json!(thread);
    }
    body
}

fn untopped(channel: &str, out: &Outgoing) -> Value {
    let rich = out.rich_headed();
    if out.buttons.is_empty() {
        return json!({ "channel": channel, "text": rich.fit(MAX_TEXT, crate::format::Rich::slack),
                       "unfurl_links": false, "unfurl_media": false });
    }
    let text = rich.fit(MAX_SECTION, crate::format::Rich::slack);
    let buttons: Vec<Value> = out
        .buttons
        .iter()
        .take(25)
        .enumerate()
        .map(|(i, b)| {
            let label: String = b.label.chars().take(75).collect();
            let mut button = json!({ "type": "button", "action_id": format!("b{i}"),
                                     "text": { "type": "plain_text", "text": label }, "value": b.data });
            if i == 0 {
                button["style"] = json!("primary");
            }
            button
        })
        .collect();
    json!({ "channel": channel, "text": text, "unfurl_links": false, "blocks": [
        { "type": "section", "text": { "type": "mrkdwn", "text": text } },
        { "type": "actions", "elements": buttons }
    ] })
}

impl ChatChannel for Slack {
    fn channel(&self) -> Channel {
        Channel::SLACK
    }

    fn send<'a>(&'a self, to: &'a str, out: &'a Outgoing) -> Fut<'a, Result<String, Error>> {
        Box::pin(async move {
            let v = self.call("chat.postMessage", message_body(to, out)).await?;
            Ok(v["ts"].as_str().unwrap_or_default().to_owned())
        })
    }

    fn webhook(&self, _hook: &Hook<'_>) -> Result<HookReply, Error> {
        Err(Error::not_found())
    }

    fn fetch<'a>(
        &'a self,
        _from: &'a str,
        file: &'a Attached,
        max: usize,
    ) -> Fut<'a, Result<Vec<u8>, Error>> {
        Box::pin(async move {
            let (client, at) =
                crate::media::client_at(&file.id, &["slack.com"], self.api.policy(), "Slack").await?;
            let res = client
                .get(at)
                .bearer_auth(&self.bot_token)
                .send()
                .await
                .map_err(|_| unavailable("Slack"))?;
            // Without the permission to read files, Slack sends to its sign-in page.
            let page = res.headers().get("content-type").and_then(|t| t.to_str().ok());
            let page =
                page.is_some_and(|t| t.starts_with("text/html")) && file.mime.as_deref() != Some("text/html");
            if res.status().is_redirection() || page {
                return Err(Error::new(
                    ErrorKind::Forbidden,
                    "Slack did not give the file: its app needs the files:read permission.",
                ));
            }
            crate::media::read(res, "Slack", max).await
        })
    }

    fn check(&self) -> Fut<'_, Result<(), Error>> {
        Box::pin(async {
            self.call("auth.test", json!({})).await?;
            self.call_with(&self.app_token, "apps.connections.open", |r| r)
                .await
                .map(|_| ())
        })
    }

    /// Its name and how many are in it need `channels:read` and `groups:read`; without them, neither is known.
    fn group<'a>(&'a self, id: &'a str) -> Fut<'a, GroupFacts> {
        Box::pin(async move {
            let asked = [("channel", id), ("include_num_members", "true")];
            let about = self
                .call_with(&self.bot_token, "conversations.info", |r| r.form_body(&asked))
                .await
                .unwrap_or_default();
            let channel = &about["channel"];
            GroupFacts {
                title: channel["name"].as_str().map(|n| format!("#{n}")),
                members: channel["num_members"]
                    .as_u64()
                    .and_then(|n| u32::try_from(n).ok()),
                hears_all: None,
            }
        })
    }

    fn address(&self) -> Fut<'_, Option<String>> {
        Box::pin(async {
            let me = self.me().await.ok()?;
            (!me.user.is_empty()).then(|| format!("@{}", me.user))
        })
    }

    /// Opens the app's messages in Slack (no text can be put in them beforehand).
    fn link_url<'a>(&'a self, _code: &'a str) -> Fut<'a, Option<String>> {
        Box::pin(async {
            let me = self.me().await.ok()?;
            let app = me.app.as_ref()?;
            Some(format!(
                "https://slack.com/app_redirect?app={app}&team={}",
                me.team
            ))
        })
    }

    fn send_picture<'a>(&'a self, to: &'a str, png: Vec<u8>, caption: String) -> Fut<'a, Result<(), Error>> {
        self.send_picture_in(to, None, png, caption)
    }

    fn send_picture_in<'a>(
        &'a self,
        to: &'a str,
        topic: Option<&'a str>,
        png: Vec<u8>,
        caption: String,
    ) -> Fut<'a, Result<(), Error>> {
        Box::pin(async move {
            let length = png.len().to_string();
            let form = [("filename", "chart.png"), ("length", length.as_str())];
            let v = self
                .call_with(&self.bot_token, "files.getUploadURLExternal", |r| {
                    r.form_body(&form)
                })
                .await?;
            let (Some(upload), Some(file)) = (v["upload_url"].as_str(), v["file_id"].as_str()) else {
                return Err(unavailable("Slack"));
            };
            // Slack's upload address is another host: it is checked by the guard too.
            let url = bragnan_net::validate_url(upload).map_err(|_| unavailable("Slack"))?;
            let client = bragnan_net::client_for(&url, self.api.policy(), Duration::from_secs(60))
                .await
                .map_err(|_| unavailable("Slack"))?;
            let sent = client
                .post(url)
                .header("content-type", "image/png")
                .body(png)
                .send()
                .await
                .map_err(|_| unavailable("Slack"))?;
            if !sent.status().is_success() {
                return Err(unavailable("Slack"));
            }
            let mut body = json!({ "files": [{ "id": file, "title": "chart.png" }], "channel_id": to,
                                   "initial_comment": caption });
            if let Some(thread) = topic {
                body["thread_ts"] = json!(thread);
            }
            self.call("files.completeUploadExternal", body).await.map(|_| ())
        })
    }

    fn settle<'a>(&'a self, to: &'a str, message_ref: &'a str, text: &'a str) -> Fut<'a, Result<(), Error>> {
        Box::pin(async move {
            let text = Outgoing::text(text)
                .rich()
                .fit(MAX_TEXT, crate::format::Rich::slack);
            let body = json!({ "channel": to, "ts": message_ref, "text": text, "blocks": [] });
            self.call("chat.update", body).await.map(|_| ())
        })
    }

    fn polls(&self) -> bool {
        true
    }

    fn poll<'a>(&'a self, cursor: &'a str) -> Fut<'a, Result<(Vec<Inbound>, String), Error>> {
        Box::pin(async move { Ok((self.listen().await?, cursor.to_owned())) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Button;

    #[test]
    fn direct_messages_and_buttons_are_read_the_rest_is_not() {
        let dm = json!({ "envelope_id": "e1", "type": "events_api", "payload": { "event_id": "Ev1",
            "event": { "type": "message", "channel_type": "im", "channel": "D1", "user": "U1",
                       "text": "link ABCD2345 &amp; &lt;3" } } });
        assert_eq!(
            parse_envelope(&dm, "BOT"),
            Some(Inbound {
                at: At::private(Some("U1".into())),
                update_id: "Ev1".into(),
                from: "D1".into(),
                lang: None,
                kind: Kind::Text {
                    name: "U1".into(),
                    text: "link ABCD2345 & <3".into()
                }
            })
        );
        for (key, value) in [
            ("bot_id", json!("B1")),
            ("subtype", json!("message_changed")),
            ("type", json!("reaction_added")),
        ] {
            let mut other = dm.clone();
            other["payload"]["event"][key] = value;
            assert_eq!(parse_envelope(&other, "BOT"), None, "{key}");
        }
        let press = json!({ "envelope_id": "e2", "type": "interactive", "payload": { "type": "block_actions",
            "user": { "id": "U1" }, "channel": { "id": "D1" }, "container": { "message_ts": "171.5" },
            "actions": [{ "action_id": "b0", "value": "a:x:y" }] } });
        assert_eq!(
            parse_envelope(&press, "BOT").map(|i| i.kind),
            Some(Kind::Button {
                data: "a:x:y".into(),
                callback_id: None,
                message_ref: Some("171.5".into())
            })
        );
    }

    #[test]
    fn a_channel_is_a_group_and_a_thread_is_a_topic() {
        let said = |kind: &str| {
            json!({ "envelope_id": "e1", "type": "events_api", "payload": { "event_id": kind,
                "event": { "type": kind, "channel_type": "group", "channel": "G1", "user": "U1", "ts": "8.1",
                           "thread_ts": "7.2", "text": "<@BOT> what now?" } } })
        };
        let read = |v: &Value| parse_envelope(v, "BOT").unwrap_or_else(|| panic!("read"));
        let (one, two) = (read(&said("message")), read(&said("app_mention")));
        assert_eq!(one.update_id, two.update_id, "one message, handled once");
        assert!(one.at.group.is_some() && one.at.mentioned);
        assert_eq!(one.at.sender.as_deref(), Some("U1"));
        assert_eq!(one.at.topic.as_ref().map(|t| t.id.as_str()), Some("7.2"));
        assert!(matches!(&one.kind, Kind::Text { text, .. } if text == "what now?"));
        let answer = Outgoing::text("hi").in_thread(one.at.topic.map(|t| t.id));
        assert_eq!(message_body("G1", &answer)["thread_ts"], "7.2");
        assert!(
            message_body("G1", &Outgoing::text("hi"))
                .get("thread_ts")
                .is_none()
        );
    }

    #[test]
    fn buttons_go_in_blocks_under_the_text() {
        let out = Outgoing {
            buttons: vec![
                Button {
                    label: "Allow".into(),
                    data: "a:1:y".into(),
                },
                Button {
                    label: "Deny".into(),
                    data: "a:1:n".into(),
                },
            ],
            ..Outgoing::text("Send the mail to <Ada>?")
        };
        let body = message_body("D1", &out);
        assert_eq!(body["text"], "Send the mail to &lt;Ada&gt;?");
        assert_eq!(body["blocks"][1]["elements"][0]["value"], "a:1:y");
        assert_eq!(body["blocks"][1]["elements"][0]["style"], "primary");
        assert!(body["blocks"][1]["elements"][1].get("style").is_none());
        assert!(message_body("D1", &Outgoing::text("hi")).get("blocks").is_none());
    }
}
