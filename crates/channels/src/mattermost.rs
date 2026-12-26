//! Mattermost (<https://docs.mattermost.com/api>): a bot account of the server. Mattermost sends
//! nothing to an outside service for direct messages (outgoing webhooks are for public channels),
//! so the worker keeps its WebSocket open (`/api/v4/websocket`) and reads its `posted` events. A channel the
//! bot was added to is a group, and a thread a topic (ADR-0186). Answers are Markdown. Buttons would need the server to call this instance
//! without signing its calls, so answers are numbered instead ([`crate::ask`]).

use std::sync::Arc;
use std::time::Duration;

use bragnan_core::config::{Config, MattermostConfig};
use bragnan_core::error::{Error, ErrorKind};
use bragnan_net::reqwest::multipart::{Form, Part};
use bragnan_net::reqwest::{RequestBuilder, StatusCode};
use bragnan_net::ws::WebSocket;
use serde_json::{Value, json};
use tokio::sync::{Mutex, OnceCell};

use crate::channel::{About, Channel, ChatChannel, Fut, Hook, HookReply};
use crate::places::{Named, unnamed};
use crate::socket::{self, Read};
use crate::{Api, At, Attached, GroupFacts, Inbound, Kind, Outgoing, unavailable};

pub static ABOUT: About = About {
    id: "mattermost",
    title: "Mattermost",
    two_way: true,
    confirmed: false,
    setting: "mattermost",
    secret_field: "bot_token",
    link: "link {code}",
    stop: "unlink",
    slash: "",
    files: true,
    groups: true,
    topics: "thread",
    window_hours: None,
    batches: false,
    buttons: false,
    callback: false,
    build,
};

fn build(cfg: &Config) -> Result<Option<Arc<dyn ChatChannel>>, Error> {
    Ok(match &cfg.mattermost {
        Some(m) => Some(Arc::new(Mattermost::new(m)?)),
        None => None,
    })
}

/// Mattermost allows 16,383 characters in a message.
const MAX_TEXT: usize = 16_000;

/// A quiet connection is pinged this often, so that proxies keep it.
const PING: Duration = Duration::from_secs(30);

pub struct Mattermost {
    api: Api,
    token: String,
    /// The bot's user id and name.
    me: OnceCell<(String, String)>,
    socket: Mutex<Option<WebSocket>>,
}

impl Mattermost {
    pub fn new(cfg: &MattermostConfig) -> Result<Self, Error> {
        Ok(Self {
            api: Api::private(&cfg.server_url, Duration::from_secs(30))?,
            token: cfg.token.expose().clone(),
            me: OnceCell::new(),
            socket: Mutex::new(None),
        })
    }

    async fn call(
        &self,
        method: &str,
        path: &str,
        fill: impl FnOnce(RequestBuilder) -> RequestBuilder + Send,
    ) -> Result<Value, Error> {
        let client = self.api.client().await?;
        let url = self.api.url(path);
        let request = match method {
            "GET" => client.get(url),
            "PUT" => client.put(url),
            _ => client.post(url),
        };
        let res = fill(request.bearer_auth(&self.token))
            .send()
            .await
            .map_err(|_| unavailable("Mattermost"))?;
        let status = res.status();
        let v: Value = res.json().await.map_err(|_| unavailable("Mattermost"))?;
        if status.is_success() {
            return Ok(v);
        }
        let kind = match status {
            StatusCode::UNAUTHORIZED => ErrorKind::Unauthenticated,
            StatusCode::FORBIDDEN => ErrorKind::Forbidden,
            StatusCode::TOO_MANY_REQUESTS => ErrorKind::RateLimited,
            StatusCode::BAD_REQUEST | StatusCode::NOT_FOUND => ErrorKind::BadRequest,
            _ => ErrorKind::Unavailable,
        };
        Err(Error::new(
            kind,
            format!("Mattermost refused the request ({status})."),
        ))
    }

    async fn me(&self) -> Result<&(String, String), Error> {
        self.me
            .get_or_try_init(|| async {
                let me = self.call("GET", "/api/v4/users/me", |r| r).await?;
                let id = me["id"].as_str().ok_or_else(|| unavailable("Mattermost"))?;
                Ok((
                    id.to_owned(),
                    me["username"].as_str().unwrap_or_default().to_owned(),
                ))
            })
            .await
    }

    async fn post(
        &self,
        channel: &str,
        thread: Option<&str>,
        message: &str,
        files: &[&str],
    ) -> Result<String, Error> {
        let body = json!({ "channel_id": channel, "root_id": thread.unwrap_or_default(),
                           "message": message, "file_ids": files });
        let v = self.call("POST", "/api/v4/posts", |r| r.json(&body)).await?;
        Ok(v["id"].as_str().unwrap_or_default().to_owned())
    }

    async fn listen(&self) -> Result<Vec<Inbound>, Error> {
        let me = self.me().await?;
        let mut slot = self.socket.lock().await;
        if slot.is_none() {
            let url = socket::ws_url(&self.api.url("/api/v4/websocket"));
            let auth = format!("Bearer {}", self.token);
            let headers = [("authorization", auth.as_str())];
            *slot = Some(socket::open(&url, self.api.policy(), &headers, "Mattermost").await?);
        }
        let Some(ws) = slot.as_mut() else {
            return Err(unavailable("Mattermost"));
        };
        let until = tokio::time::Instant::now() + socket::WAIT;
        let mut out = Vec::new();
        let mut next_ping = tokio::time::Instant::now() + PING;
        loop {
            let read = match socket::read(ws, until.min(next_ping), "Mattermost").await {
                Ok(r) => r,
                Err(e) => {
                    *slot = None;
                    return if out.is_empty() { Err(e) } else { Ok(out) };
                }
            };
            match read {
                Read::Json(v) => {
                    out.extend(parse_event(&v, me));
                    if !out.is_empty() {
                        return Ok(out);
                    }
                }
                Read::Quiet if tokio::time::Instant::now() >= until => return Ok(out),
                Read::Quiet => {
                    if let Err(e) = socket::ping(ws, "Mattermost").await {
                        *slot = None;
                        return Err(e);
                    }
                    next_ping = tokio::time::Instant::now() + PING;
                }
            }
        }
    }
}

/// One WebSocket event; `None` for what is not a message of a person. `me`: the bot's id and name.
pub fn parse_event(v: &Value, me: &(String, String)) -> Option<Inbound> {
    if v["event"].as_str() != Some("posted") {
        return None;
    }
    // The post is JSON in a string.
    let post: Value = serde_json::from_str(v["data"]["post"].as_str()?).ok()?;
    let user = post["user_id"].as_str()?;
    let kind = post["type"].as_str().unwrap_or_default();
    if user == me.0 || !kind.is_empty() || post["props"]["from_bot"].as_str() == Some("true") {
        return None;
    }
    let mut message = post["message"].as_str().unwrap_or_default().to_owned();
    let mut at =
        At::private(Some(user.to_owned())).in_topic(post["root_id"].as_str().map(str::to_owned), None);
    if v["data"]["channel_type"].as_str() != Some("D") {
        at.group = Some(Named {
            title: v["data"]["channel_display_name"].as_str().map(str::to_owned),
        });
        (message, at.mentioned) = unnamed(&message, &[&format!("@{}", me.1)]);
    }
    let about = |id: Option<&str>| {
        let mut all = post["metadata"]["files"].as_array().into_iter().flatten();
        all.find(|f| f["id"].as_str() == id).cloned().unwrap_or_default()
    };
    let ids = post["file_ids"].as_array().into_iter().flatten();
    let files = ids.filter_map(|id| {
        let f = about(id.as_str());
        Some(
            Attached::new(id.as_str())?
                .named(f["name"].as_str())
                .typed(f["mime_type"].as_str())
                .sized(f["size"].as_u64()),
        )
    });
    let name = v["data"]["sender_name"].as_str().unwrap_or(user);
    Some(Inbound {
        at,
        update_id: post["id"].as_str()?.to_owned(),
        from: post["channel_id"].as_str()?.to_owned(),
        lang: None,
        kind: Kind::said(name, &message, files.collect()),
    })
}

impl ChatChannel for Mattermost {
    fn channel(&self) -> Channel {
        Channel::MATTERMOST
    }

    fn send<'a>(&'a self, to: &'a str, out: &'a Outgoing) -> Fut<'a, Result<String, Error>> {
        Box::pin(async move {
            let text = out.rich_headed().fit(MAX_TEXT, crate::format::Rich::markdown);
            self.post(to, out.thread.as_deref(), &text, &[]).await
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
            let client = self.api.client().await?;
            let res = client
                .get(
                    self.api
                        .url(&format!("/api/v4/files/{}", crate::segment(&file.id))),
                )
                .bearer_auth(&self.token)
                .send()
                .await
                .map_err(|_| unavailable("Mattermost"))?;
            crate::media::read(res, "Mattermost", max).await
        })
    }

    fn check(&self) -> Fut<'_, Result<(), Error>> {
        Box::pin(async { self.call("GET", "/api/v4/users/me", |r| r).await.map(|_| ()) })
    }

    fn address(&self) -> Fut<'_, Option<String>> {
        Box::pin(async {
            let name = &self.me().await.ok()?.1;
            (!name.is_empty()).then(|| format!("@{name}"))
        })
    }

    fn group<'a>(&'a self, id: &'a str) -> Fut<'a, GroupFacts> {
        Box::pin(async move {
            let path = format!("/api/v4/channels/{}/stats", crate::segment(id));
            let stats = self.call("GET", &path, |r| r).await.ok();
            GroupFacts {
                members: stats.and_then(|s| u32::try_from(s["member_count"].as_u64()?).ok()),
                hears_all: Some(true),
                ..GroupFacts::default()
            }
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
            let file = Part::bytes(png)
                .file_name("chart.png")
                .mime_str("image/png")
                .map_err(Error::internal)?;
            let form = Form::new().text("channel_id", to.to_owned()).part("files", file);
            let v = self.call("POST", "/api/v4/files", |r| r.multipart(form)).await?;
            let id = v["file_infos"][0]["id"]
                .as_str()
                .ok_or_else(|| unavailable("Mattermost"))?;
            let caption = Outgoing::text(caption).rich().markdown();
            self.post(to, topic, &caption, &[id]).await.map(|_| ())
        })
    }

    fn settle<'a>(&'a self, _to: &'a str, message_ref: &'a str, text: &'a str) -> Fut<'a, Result<(), Error>> {
        Box::pin(async move {
            if !message_ref.bytes().all(|b| b.is_ascii_alphanumeric()) {
                return Err(Error::field("message", "invalid"));
            }
            let message = Outgoing::text(text)
                .rich()
                .fit(MAX_TEXT, crate::format::Rich::markdown);
            let body = json!({ "message": message });
            self.call("PUT", &format!("/api/v4/posts/{message_ref}/patch"), |r| {
                r.json(&body)
            })
            .await
            .map(|_| ())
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

    fn posted(post: Value, channel_type: &str) -> Value {
        json!({ "event": "posted", "seq": 4, "data": { "channel_type": channel_type,
                "sender_name": "@ada", "post": post.to_string() } })
    }

    fn nova() -> (String, String) {
        ("bot".into(), "nova".into())
    }

    #[test]
    fn a_channel_is_a_group_and_a_thread_is_a_topic() {
        let post = json!({ "id": "p2", "user_id": "u1", "channel_id": "c2", "root_id": "p1",
                           "message": "@nova what now?", "type": "" });
        let mut event = posted(post, "P");
        event["data"]["channel_display_name"] = json!("Home");
        let i = parse_event(&event, &nova()).unwrap_or_else(|| panic!("read"));
        assert_eq!((i.from.as_str(), i.at.sender.as_deref()), ("c2", Some("u1")));
        assert!(i.at.mentioned);
        assert_eq!(i.at.group.and_then(|g| g.title).as_deref(), Some("Home"));
        assert_eq!(i.at.topic.map(|t| t.id).as_deref(), Some("p1"));
        assert!(matches!(i.kind, Kind::Text { text, .. } if text == "what now?"));
    }

    #[test]
    fn direct_messages_of_people_are_read_the_rest_is_not() {
        let post = json!({ "id": "p1", "user_id": "u1", "channel_id": "c1", "message": "link ABCD2345", "type": "" });
        assert_eq!(
            parse_event(&posted(post.clone(), "D"), &nova()),
            Some(Inbound {
                at: At::private(Some("u1".into())),
                update_id: "p1".into(),
                from: "c1".into(),
                lang: None,
                kind: Kind::Text {
                    name: "@ada".into(),
                    text: "link ABCD2345".into()
                }
            })
        );
        assert_eq!(
            parse_event(&posted(post.clone(), "D"), &("u1".into(), String::new())),
            None,
            "its own"
        );
        let mut joined = post.clone();
        joined["type"] = json!("system_join_channel");
        assert_eq!(parse_event(&posted(joined, "D"), &nova()), None);
        let mut picture = post;
        picture["message"] = json!("");
        picture["file_ids"] = json!(["f1"]);
        assert!(matches!(
            parse_event(&posted(picture, "D"), &nova()).map(|i| i.kind),
            Some(Kind::Files { files, .. }) if files.len() == 1 && files[0].id == "f1"
        ));
        assert_eq!(parse_event(&json!({ "event": "hello" }), &nova()), None);
    }
}
