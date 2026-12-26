//! Rocket.Chat (<https://developer.rocket.chat>): a user of the server with the bot role. As
//! Rocket.Chat advises, events come from its Realtime API (DDP over a WebSocket the worker keeps
//! open: `login` with the personal access token, then the bot's own messages stream) and actions go
//! through the REST API. A direct room of the bot and one person is a private chat; any other room the bot is a
//! member of is a group, a discussion included, and a thread is a topic (ADR-0186). Buttons only reach
//! an app installed in Rocket.Chat, so answers are numbered ([`crate::ask`]).

use std::sync::Arc;
use std::time::Duration;

use bragnan_core::config::{Config, RocketChatConfig};
use bragnan_core::error::{Error, ErrorKind};
use bragnan_net::reqwest::multipart::{Form, Part};
use bragnan_net::reqwest::{RequestBuilder, StatusCode};
use bragnan_net::ws::WebSocket;
use serde_json::{Value, json};
use tokio::sync::{Mutex, OnceCell};

use crate::channel::{About, Channel, ChatChannel, Fut, Hook, HookReply};
use crate::places::{Named, unnamed};
use crate::socket::{self, Read};
use crate::{Api, At, Attached, GroupFacts, Inbound, Kind, MAX_TEXT, Outgoing, unavailable};

pub static ABOUT: About = About {
    id: "rocket_chat",
    title: "Rocket.Chat",
    two_way: true,
    confirmed: false,
    setting: "rocket_chat",
    secret_field: "token",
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
    Ok(match &cfg.rocket_chat {
        Some(r) => Some(Arc::new(RocketChat::new(r)?)),
        None => None,
    })
}

pub struct RocketChat {
    api: Api,
    user_id: String,
    token: String,
    username: OnceCell<String>,
    socket: Mutex<Option<WebSocket>>,
}

impl RocketChat {
    pub fn new(cfg: &RocketChatConfig) -> Result<Self, Error> {
        Ok(Self {
            api: Api::private(&cfg.server_url, Duration::from_secs(30))?,
            user_id: cfg.user_id.clone(),
            token: cfg.token.expose().clone(),
            username: OnceCell::new(),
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
        let request = if method == "GET" {
            client.get(url)
        } else {
            client.post(url)
        };
        let res = fill(
            request
                .header("x-auth-token", &self.token)
                .header("x-user-id", &self.user_id),
        )
        .send()
        .await
        .map_err(|_| unavailable("Rocket.Chat"))?;
        let status = res.status();
        let v: Value = res.json().await.map_err(|_| unavailable("Rocket.Chat"))?;
        if status.is_success() && v["success"].as_bool() != Some(false) {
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
            format!("Rocket.Chat refused the request ({status})."),
        ))
    }

    async fn username(&self) -> Result<&String, Error> {
        self.username
            .get_or_try_init(|| async {
                let me = self.call("GET", "/api/v1/me", |r| r).await?;
                me["username"]
                    .as_str()
                    .map(str::to_owned)
                    .ok_or_else(|| unavailable("Rocket.Chat"))
            })
            .await
    }

    /// Connects, logs in and subscribes to the messages of the bot's rooms.
    async fn connect(&self) -> Result<WebSocket, Error> {
        let url = socket::ws_url(&self.api.url("/websocket"));
        let mut ws = socket::open(&url, self.api.policy(), &[], "Rocket.Chat").await?;
        let steps = [
            json!({ "msg": "connect", "version": "1", "support": ["1"] }),
            json!({ "msg": "method", "method": "login", "id": "login",
                    "params": [{ "resume": self.token }] }),
            json!({ "msg": "sub", "id": "messages", "name": "stream-room-messages",
                    "params": ["__my_messages__", false] }),
        ];
        let until = tokio::time::Instant::now() + Duration::from_secs(20);
        for step in &steps {
            socket::send(&mut ws, step, "Rocket.Chat").await?;
            // Each step waits for its answer: connected, the login's result, the subscription.
            loop {
                let Read::Json(v) = socket::read(&mut ws, until, "Rocket.Chat").await? else {
                    return Err(unavailable("Rocket.Chat"));
                };
                match v["msg"].as_str() {
                    Some("ping") => socket::send(&mut ws, &json!({ "msg": "pong" }), "Rocket.Chat").await?,
                    Some("connected" | "ready") => break,
                    Some("result") if v.get("error").is_some() => {
                        return Err(Error::new(
                            ErrorKind::Unauthenticated,
                            "Rocket.Chat refused the token.",
                        ));
                    }
                    Some("result") => break,
                    Some("nosub" | "failed") => return Err(unavailable("Rocket.Chat")),
                    _ => {}
                }
            }
        }
        Ok(ws)
    }

    async fn listen(&self) -> Result<Vec<Inbound>, Error> {
        let name = self.username().await?;
        let mut slot = self.socket.lock().await;
        if slot.is_none() {
            *slot = Some(self.connect().await?);
        }
        let Some(ws) = slot.as_mut() else {
            return Err(unavailable("Rocket.Chat"));
        };
        let until = tokio::time::Instant::now() + socket::WAIT;
        let mut out = Vec::new();
        loop {
            let read = match socket::read(ws, until, "Rocket.Chat").await {
                Ok(r) => r,
                Err(e) => {
                    *slot = None;
                    return if out.is_empty() { Err(e) } else { Ok(out) };
                }
            };
            let Read::Json(v) = read else {
                return Ok(out);
            };
            // Without a pong, the server closes the connection.
            if v["msg"].as_str() == Some("ping")
                && let Err(e) = socket::send(ws, &json!({ "msg": "pong" }), "Rocket.Chat").await
            {
                *slot = None;
                return Err(e);
            }
            out.extend(parse_change(&v, &self.user_id, name));
            if !out.is_empty() {
                return Ok(out);
            }
        }
    }

    async fn post(&self, room: &str, thread: Option<&str>, text: &str) -> Result<String, Error> {
        let mut body = json!({ "roomId": room, "text": text, "parseUrls": false });
        if let Some(thread) = thread {
            body["tmid"] = json!(thread);
        }
        let v = self
            .call("POST", "/api/v1/chat.postMessage", |r| r.json(&body))
            .await?;
        Ok(v["message"]["_id"].as_str().unwrap_or_default().to_owned())
    }
}

/// A direct room of two people has their two user ids, sorted, as its id.
fn is_direct(room: &str, a: &str, b: &str) -> bool {
    let (first, second) = if a <= b { (a, b) } else { (b, a) };
    room.len() == a.len() + b.len() && room.starts_with(first) && room.ends_with(second)
}

/// One DDP message; `None` for what is not a new message of a person in a room of the bot. `me` and `my_name`: the
/// bot's id and user name.
pub fn parse_change(v: &Value, me: &str, my_name: &str) -> Option<Inbound> {
    if v["msg"].as_str() != Some("changed") || v["collection"].as_str() != Some("stream-room-messages") {
        return None;
    }
    let m = &v["fields"]["args"][0];
    let (room, user) = (m["rid"].as_str()?, m["u"]["_id"].as_str()?);
    // Not the bot's own, not an edit, a system message or what another program wrote.
    if user == me
        || m.get("t").is_some_and(|t| !t.is_null())
        || m.get("editedAt").is_some()
        || m.get("bot").is_some_and(|b| !b.is_null())
    {
        return None;
    }
    let mut text = m["msg"].as_str().unwrap_or_default().to_owned();
    let mut at = At::private(Some(user.to_owned())).in_topic(m["tmid"].as_str().map(str::to_owned), None);
    if !is_direct(room, me, user) {
        // The stream also has the rooms the bot could open without being in them.
        let about = &v["fields"]["args"][1];
        if about["roomParticipant"].as_bool() != Some(true) {
            return None;
        }
        at.group = Some(Named {
            title: about["roomName"].as_str().map(str::to_owned),
        });
        (text, at.mentioned) = unnamed(&text, &[&format!("@{my_name}")]);
    }
    // `files` also has the small copy of a picture: `file` is the one that was sent.
    let file = Attached::new(m["file"]["_id"].as_str()).map(|f| {
        f.named(m["file"]["name"].as_str())
            .typed(m["file"]["type"].as_str())
            .sized(m["file"]["size"].as_u64())
    });
    let name = m["u"]["username"].as_str().unwrap_or(user);
    Some(Inbound {
        at,
        update_id: m["_id"].as_str()?.to_owned(),
        from: room.to_owned(),
        lang: None,
        kind: Kind::said(&format!("@{name}"), &text, file.into_iter().collect()),
    })
}

impl ChatChannel for RocketChat {
    fn channel(&self) -> Channel {
        Channel::ROCKET_CHAT
    }

    fn send<'a>(&'a self, to: &'a str, out: &'a Outgoing) -> Fut<'a, Result<String, Error>> {
        Box::pin(async move {
            let text = out.rich_headed().fit(MAX_TEXT, crate::format::Rich::rocket_chat);
            self.post(to, out.thread.as_deref(), &text).await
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
            let name = file.name.as_deref().unwrap_or("file");
            let path = format!(
                "/file-upload/{}/{}",
                crate::segment(&file.id),
                crate::segment(name)
            );
            let client = self.api.client().await?;
            let res = client
                .get(self.api.url(&path))
                .header("x-auth-token", &self.token)
                .header("x-user-id", &self.user_id)
                .send()
                .await
                .map_err(|_| unavailable("Rocket.Chat"))?;
            crate::media::read(res, "Rocket.Chat", max).await
        })
    }

    fn check(&self) -> Fut<'_, Result<(), Error>> {
        Box::pin(async { self.call("GET", "/api/v1/me", |r| r).await.map(|_| ()) })
    }

    fn address(&self) -> Fut<'_, Option<String>> {
        Box::pin(async { self.username().await.ok().map(|u| format!("@{u}")) })
    }

    fn link_url<'a>(&'a self, _code: &'a str) -> Fut<'a, Option<String>> {
        Box::pin(async { Some(self.api.url(&format!("/direct/{}", self.username().await.ok()?))) })
    }

    fn group<'a>(&'a self, id: &'a str) -> Fut<'a, GroupFacts> {
        Box::pin(async move {
            let path = format!("/api/v1/rooms.info?{}", crate::encode(&[("roomId", id)]));
            let about = self.call("GET", &path, |r| r).await.ok();
            GroupFacts {
                members: about.and_then(|a| u32::try_from(a["room"]["usersCount"].as_u64()?).ok()),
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
            if !to.bytes().all(|b| b.is_ascii_alphanumeric()) {
                return Err(Error::field("to", "invalid"));
            }
            let file = Part::bytes(png)
                .file_name("chart.png")
                .mime_str("image/png")
                .map_err(Error::internal)?;
            let v = self
                .call("POST", &format!("/api/v1/rooms.media/{to}"), |r| {
                    r.multipart(Form::new().part("file", file))
                })
                .await?;
            let id = v["file"]["_id"]
                .as_str()
                .ok_or_else(|| unavailable("Rocket.Chat"))?;
            if !id.bytes().all(|b| b.is_ascii_alphanumeric()) {
                return Err(unavailable("Rocket.Chat"));
            }
            let mut body = json!({ "msg": caption });
            if let Some(thread) = topic {
                body["tmid"] = json!(thread);
            }
            self.call("POST", &format!("/api/v1/rooms.mediaConfirm/{to}/{id}"), |r| {
                r.json(&body)
            })
            .await
            .map(|_| ())
        })
    }

    fn settle<'a>(&'a self, to: &'a str, message_ref: &'a str, text: &'a str) -> Fut<'a, Result<(), Error>> {
        Box::pin(async move {
            let text = Outgoing::text(text)
                .rich()
                .fit(MAX_TEXT, crate::format::Rich::rocket_chat);
            let body = json!({ "roomId": to, "msgId": message_ref, "text": text });
            self.call("POST", "/api/v1/chat.update", |r| r.json(&body))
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

    fn changed(m: Value) -> Value {
        json!({ "msg": "changed", "collection": "stream-room-messages", "id": "id",
                "fields": { "eventName": "__my_messages__", "args": [m] } })
    }

    #[test]
    fn direct_rooms_of_two_are_read_the_rest_is_not() {
        let m = json!({ "_id": "m1", "rid": "BOTaaa", "msg": "link ABCD2345",
                        "u": { "_id": "aaa", "username": "ada" } });
        assert_eq!(
            parse_change(&changed(m.clone()), "BOT", "nova"),
            Some(Inbound {
                at: At::private(Some("aaa".into())),
                update_id: "m1".into(),
                from: "BOTaaa".into(),
                lang: None,
                kind: Kind::Text {
                    name: "@ada".into(),
                    text: "link ABCD2345".into()
                }
            })
        );
        let mut channel = m.clone();
        channel["rid"] = json!("GENERAL");
        assert_eq!(parse_change(&changed(channel), "BOT", "nova"), None);
        let mut system = m.clone();
        system["t"] = json!("uj");
        assert_eq!(parse_change(&changed(system), "BOT", "nova"), None);
        let mut edited = m.clone();
        edited["editedAt"] = json!({ "$date": 1 });
        assert_eq!(parse_change(&changed(edited), "BOT", "nova"), None);
        assert_eq!(parse_change(&changed(m), "aaa", "nova"), None, "its own");
        assert_eq!(parse_change(&json!({ "msg": "ping" }), "BOT", "nova"), None);
    }

    #[test]
    fn a_room_the_bot_is_in_is_a_group_and_a_thread_is_a_topic() {
        let m = json!({ "_id": "m2", "rid": "R1", "tmid": "m1", "msg": "@nova what now?",
                        "u": { "_id": "aaa", "username": "ada" } });
        let mut v = changed(m.clone());
        v["fields"]["args"] = json!([m, { "roomParticipant": true, "roomType": "p", "roomName": "home" }]);
        let i = parse_change(&v, "BOT", "nova").unwrap_or_else(|| panic!("read"));
        assert_eq!((i.from.as_str(), i.at.sender.as_deref()), ("R1", Some("aaa")));
        assert!(i.at.mentioned);
        assert_eq!(i.at.group.and_then(|g| g.title).as_deref(), Some("home"));
        assert_eq!(i.at.topic.map(|t| t.id).as_deref(), Some("m1"));
        assert!(matches!(i.kind, Kind::Text { text, .. } if text == "what now?"));
        v["fields"]["args"][1]["roomParticipant"] = json!(false);
        assert_eq!(parse_change(&v, "BOT", "nova"), None, "a room it is not in");
    }

    #[test]
    fn a_direct_room_is_named_by_its_two_people() {
        // Sorted as JavaScript sorts: upper case first.
        assert!(is_direct("BOTaaa", "aaa", "BOT"));
        assert!(!is_direct("aaaBOT", "BOT", "aaa"));
        assert!(is_direct("BOTzzz", "BOT", "zzz"));
        assert!(!is_direct("BOTzzz1", "BOT", "zzz"));
        assert!(!is_direct("zzzBOT", "BOT", "zzz"));
    }
}
