//! Zulip (<https://zulip.com/api/>): a bot of the organization. Direct messages arrive through
//! the real-time events API (a queue registered by the worker, then long polling), which works
//! behind NAT. A channel the bot is subscribed to is a group (`#<id>`), with its topics (ADR-0186), which Zulip
//! names by their title. Zulip reads Markdown; it has no buttons, so answers are numbered ([`crate::ask`]).

use std::sync::Arc;
use std::time::Duration;

use bragnan_core::config::{Config, ZulipConfig};
use bragnan_core::error::{Error, ErrorKind};
use bragnan_net::reqwest::multipart::{Form, Part};
use bragnan_net::reqwest::{RequestBuilder, StatusCode};
use serde_json::Value;
#[cfg(test)]
use serde_json::json;
use tokio::sync::OnceCell;

use crate::channel::{About, Channel, ChatChannel, Fut, Hook, HookReply};
use crate::places::{Named, unnamed};
use crate::{Api, At, Attached, FormBody, GroupFacts, Inbound, Kind, Outgoing, unavailable};

pub static ABOUT: About = About {
    id: "zulip",
    title: "Zulip",
    two_way: true,
    confirmed: false,
    setting: "zulip",
    secret_field: "api_key",
    link: "link {code}",
    stop: "unlink",
    slash: "",
    files: true,
    groups: true,
    topics: "topic",
    window_hours: None,
    batches: false,
    buttons: false,
    callback: false,
    build,
};

fn build(cfg: &Config) -> Result<Option<Arc<dyn ChatChannel>>, Error> {
    Ok(match &cfg.zulip {
        Some(z) => Some(Arc::new(Zulip::new(z)?)),
        None => None,
    })
}

/// Zulip holds an events request up to 90 seconds by default.
const HOLD: Duration = Duration::from_secs(100);

/// Longest message (Zulip's default `max_message_length` is 10,000).
const MAX_TEXT: usize = 9000;

pub struct Zulip {
    api: Api,
    email: String,
    key: String,
    me: OnceCell<Me>,
}

/// Who the bot is.
pub struct Me {
    pub id: i64,
    pub email: String,
    /// What its mentions hold (`@**Nova**`).
    pub name: String,
}

impl Zulip {
    pub fn new(cfg: &ZulipConfig) -> Result<Self, Error> {
        Ok(Self {
            api: Api::private(&cfg.server_url, HOLD)?,
            email: cfg.email.clone(),
            key: cfg.api_key.expose().clone(),
            me: OnceCell::new(),
        })
    }

    async fn call(
        &self,
        method: &str,
        path: &str,
        fill: impl FnOnce(RequestBuilder) -> RequestBuilder + Send,
    ) -> Result<Value, Error> {
        let client = self.api.client().await?;
        let request = match method {
            "GET" => client.get(self.api.url(path)),
            "PATCH" => client.patch(self.api.url(path)),
            _ => client.post(self.api.url(path)),
        };
        let res = fill(request.basic_auth(&self.email, Some(&self.key)))
            .send()
            .await
            .map_err(|_| unavailable("Zulip"))?;
        let status = res.status();
        let v: Value = res.json().await.map_err(|_| unavailable("Zulip"))?;
        if v["result"].as_str() == Some("success") {
            return Ok(v);
        }
        let kind = match (status, v["code"].as_str()) {
            (_, Some("BAD_EVENT_QUEUE_ID")) => ErrorKind::NotFound,
            (StatusCode::UNAUTHORIZED, _) => ErrorKind::Unauthenticated,
            (StatusCode::FORBIDDEN, _) => ErrorKind::Forbidden,
            (StatusCode::TOO_MANY_REQUESTS, _) => ErrorKind::RateLimited,
            (StatusCode::BAD_REQUEST, _) => ErrorKind::BadRequest,
            _ => ErrorKind::Unavailable,
        };
        Err(Error::new(kind, format!("Zulip refused {path} ({status}).")))
    }

    async fn me(&self) -> Result<&Me, Error> {
        self.me
            .get_or_try_init(|| async {
                let me = self.call("GET", "/api/v1/users/me", |r| r).await?;
                let id = me["user_id"].as_i64().ok_or_else(|| unavailable("Zulip"))?;
                Ok(Me {
                    id,
                    email: me["email"].as_str().unwrap_or(&self.email).to_owned(),
                    name: me["full_name"].as_str().unwrap_or_default().to_owned(),
                })
            })
            .await
    }

    /// A queue of the bot's messages, direct or in its channels: `queue_id:last_event_id`.
    async fn register(&self) -> Result<String, Error> {
        let form = [
            ("event_types", r#"["message","update_message"]"#),
            ("apply_markdown", "false"),
        ];
        let v = self
            .call("POST", "/api/v1/register", |r| r.form_body(&form))
            .await?;
        let queue = v["queue_id"].as_str().ok_or_else(|| unavailable("Zulip"))?;
        Ok(format!("{queue}:{}", v["last_event_id"].as_i64().unwrap_or(-1)))
    }

    async fn events(&self, cursor: &str) -> Result<(Vec<Inbound>, String), Error> {
        let cursor = if cursor.contains(':') {
            cursor.to_owned()
        } else {
            self.register().await?
        };
        let (queue, last) = cursor.rsplit_once(':').unwrap_or((&cursor, "-1"));
        let path = format!(
            "/api/v1/events?{}",
            crate::encode(&[("queue_id", queue), ("last_event_id", last)])
        );
        let v = match self.call("GET", &path, |r| r).await {
            Ok(v) => v,
            // The queue expired (ten minutes without a request): a new one is registered.
            Err(e) if e.kind == ErrorKind::NotFound => return Ok((Vec::new(), String::new())),
            Err(e) => return Err(e),
        };
        let me = self.me().await?;
        let mut next: i64 = last.parse().unwrap_or(-1);
        let mut out = Vec::new();
        for e in v["events"].as_array().into_iter().flatten() {
            next = next.max(e["id"].as_i64().unwrap_or(next));
            if let Some(i) = parse_event(e, me) {
                out.push(i);
            }
        }
        Ok((out, format!("{queue}:{next}")))
    }

    async fn post(&self, to: &str, topic: Option<&str>, content: &str) -> Result<String, Error> {
        let (stream, id) = target(to)?;
        let people = format!("[{id}]");
        let number = id.to_string();
        // `stream` is what every version of Zulip understands.
        let form = if stream {
            vec![
                ("type", "stream"),
                ("to", number.as_str()),
                ("topic", topic.unwrap_or_default()),
                ("content", content),
            ]
        } else {
            vec![("type", "private"), ("to", people.as_str()), ("content", content)]
        };
        let v = self
            .call("POST", "/api/v1/messages", |r| r.form_body(&form))
            .await?;
        Ok(v["id"].as_i64().map(|i| i.to_string()).unwrap_or_default())
    }
}

/// Where to write: a channel (`#12`) or a person (`12`), and its id.
fn target(to: &str) -> Result<(bool, i64), Error> {
    let (stream, id) = to.strip_prefix('#').map_or((false, to), |id| (true, id));
    let id = id.parse().map_err(|_| Error::field("to", "invalid"))?;
    Ok((stream, id))
}

/// The Markdown of a message: the subject's name first, then the answer.
fn content(out: &Outgoing) -> String {
    out.rich_headed().fit(MAX_TEXT, crate::format::Rich::markdown)
}

/// The files of a message, which are links in its Markdown (`[plan.pdf](/user_uploads/2/ab/plan.pdf)`),
/// and the words without them.
fn attached(content: &str) -> (String, Vec<Attached>) {
    let mut words = String::new();
    let mut files = Vec::new();
    let mut rest = content;
    while let Some(at) = rest.find("](/user_uploads/") {
        let (before, after) = rest.split_at(at);
        let (Some(open), Some(close)) = (before.rfind('['), after.find(')')) else {
            break;
        };
        let file = Attached::new(after.get(2..close))
            .filter(|f| !f.id.contains(".."))
            .map(|f| f.named(before.get(open + 1..)));
        if let Some(f) = file {
            words.push_str(before[..open].trim_end_matches('!'));
            files.push(f);
        } else {
            words.push_str(before);
            words.push_str(&after[..=close]);
        }
        rest = &after[close + 1..];
    }
    words.push_str(rest);
    (words.trim().to_owned(), files)
}

/// A topic that has another title: all its messages, in the same channel.
fn renamed(e: &Value) -> Option<Inbound> {
    let (from, to) = (e["orig_subject"].as_str()?, e["subject"].as_str()?);
    if e["propagate_mode"].as_str() != Some("change_all") || e["new_stream_id"].is_i64() {
        return None;
    }
    let at = At {
        group: Some(Named::default()),
        ..At::default()
    };
    Some(Inbound {
        update_id: format!("e{}:{}", e["message_id"].as_i64()?, e["edit_timestamp"].as_i64()?),
        from: format!("#{}", e["stream_id"].as_i64()?),
        at: at.in_topic(Some(to.to_owned()), Some(to)),
        lang: None,
        kind: Kind::Renamed {
            from: from.to_owned(),
        },
    })
}

/// One event of the queue; `None` for what is not a message of a person, or a topic with a new title.
pub fn parse_event(e: &Value, me: &Me) -> Option<Inbound> {
    match e["type"].as_str() {
        Some("message") => {}
        Some("update_message") => return renamed(e),
        _ => return None,
    }
    let m = &e["message"];
    let sender = m["sender_id"].as_i64()?;
    if sender == me.id {
        return None;
    }
    let name = m["sender_full_name"].as_str().unwrap_or_default();
    let (mut text, files) = attached(m["content"].as_str().unwrap_or_default());
    let mut at = At::private(Some(sender.to_string()));
    let from = if m["type"].as_str() == Some("private") {
        // Between the bot and one person: a conversation of more has no id of its own to answer to.
        if m["display_recipient"].as_array().map_or(0, Vec::len) > 2 {
            return None;
        }
        sender.to_string()
    } else {
        at.group = Some(Named {
            title: m["display_recipient"].as_str().map(str::to_owned),
        });
        let topic = m["subject"].as_str();
        at = at.in_topic(topic.map(str::to_owned), topic);
        let (long, short) = (format!("@**{}|{}**", me.name, me.id), format!("@**{}**", me.name));
        (text, at.mentioned) = unnamed(&text, &[&long, &short]);
        format!("#{}", m["stream_id"].as_i64()?)
    };
    Some(Inbound {
        at,
        update_id: m["id"].as_i64()?.to_string(),
        from,
        lang: None,
        kind: Kind::said(name, &text, files),
    })
}

impl ChatChannel for Zulip {
    fn channel(&self) -> Channel {
        Channel::ZULIP
    }

    fn send<'a>(&'a self, to: &'a str, out: &'a Outgoing) -> Fut<'a, Result<String, Error>> {
        Box::pin(async move { self.post(to, out.thread.as_deref(), &content(out)).await })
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
            // A short-lived address is asked for each file.
            let v = self.call("GET", &format!("/api/v1{}", file.id), |r| r).await?;
            let path = v["url"]
                .as_str()
                .filter(|u| u.starts_with("/user_uploads/"))
                .ok_or_else(|| unavailable("Zulip"))?;
            let client = self.api.client().await?;
            let res = client
                .get(self.api.url(path))
                .send()
                .await
                .map_err(|_| unavailable("Zulip"))?;
            crate::media::read(res, "Zulip", max).await
        })
    }

    fn check(&self) -> Fut<'_, Result<(), Error>> {
        Box::pin(async { self.call("GET", "/api/v1/users/me", |r| r).await.map(|_| ()) })
    }

    fn address(&self) -> Fut<'_, Option<String>> {
        Box::pin(async { self.me().await.ok().map(|m| m.email.clone()) })
    }

    fn group<'a>(&'a self, id: &'a str) -> Fut<'a, GroupFacts> {
        Box::pin(async move {
            let there = match target(id) {
                Ok((true, id)) => self
                    .call("GET", &format!("/api/v1/streams/{id}/members"), |r| r)
                    .await
                    .ok(),
                _ => None,
            };
            GroupFacts {
                members: there.and_then(|v| u32::try_from(v["subscribers"].as_array()?.len()).ok()),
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
            let v = self
                .call("POST", "/api/v1/user_uploads", |r| {
                    r.multipart(Form::new().part("file", file))
                })
                .await?;
            let url = v["url"]
                .as_str()
                .or(v["uri"].as_str())
                .ok_or_else(|| unavailable("Zulip"))?;
            let caption = crate::format::Rich {
                text: caption,
                spans: Vec::new(),
            }
            .markdown();
            self.post(to, topic, &format!("{caption}\n[chart.png]({url})"))
                .await
                .map(|_| ())
        })
    }

    fn settle<'a>(&'a self, _to: &'a str, message_ref: &'a str, text: &'a str) -> Fut<'a, Result<(), Error>> {
        Box::pin(async move {
            let id: i64 = message_ref
                .parse()
                .map_err(|_| Error::field("message", "invalid"))?;
            let text = content(&Outgoing::text(text));
            self.call("PATCH", &format!("/api/v1/messages/{id}"), |r| {
                r.form_body(&[("content", text.as_str())])
            })
            .await
            .map(|_| ())
        })
    }

    fn typing<'a>(&'a self, to: &'a str) -> Fut<'a, ()> {
        self.typing_in(to, None)
    }

    fn typing_in<'a>(&'a self, to: &'a str, topic: Option<&'a str>) -> Fut<'a, ()> {
        Box::pin(async move {
            let Ok((stream, id)) = target(to) else {
                return;
            };
            let (people, number) = (format!("[{id}]"), id.to_string());
            let form = if stream {
                vec![
                    ("type", "stream"),
                    ("op", "start"),
                    ("stream_id", number.as_str()),
                    ("topic", topic.unwrap_or_default()),
                ]
            } else {
                vec![("op", "start"), ("to", people.as_str())]
            };
            let _ = self.call("POST", "/api/v1/typing", |r| r.form_body(&form)).await;
        })
    }

    fn polls(&self) -> bool {
        true
    }

    fn poll<'a>(&'a self, cursor: &'a str) -> Fut<'a, Result<(Vec<Inbound>, String), Error>> {
        Box::pin(self.events(cursor))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn nova(id: i64) -> Me {
        Me {
            id,
            email: "nova-bot@zulip.test".into(),
            name: "Nova".into(),
        }
    }

    #[test]
    fn a_channel_is_a_group_with_topics_that_can_be_renamed() {
        let said = json!({ "id": 3, "type": "message", "message": { "id": 78, "sender_id": 9, "stream_id": 12,
            "sender_full_name": "Ada", "type": "stream", "content": "@**Nova** what now?",
            "display_recipient": "home", "subject": "trip" } });
        let i = parse_event(&said, &nova(1)).unwrap_or_else(|| panic!("read"));
        assert_eq!((i.from.as_str(), i.at.sender.as_deref()), ("#12", Some("9")));
        assert!(i.at.mentioned);
        assert_eq!(i.at.group.and_then(|g| g.title).as_deref(), Some("home"));
        assert_eq!(i.at.topic.map(|t| t.id).as_deref(), Some("trip"));
        assert!(matches!(i.kind, Kind::Text { text, .. } if text == "what now?"));
        assert!(matches!(target("#12"), Ok((true, 12))) && matches!(target("9"), Ok((false, 9))));

        let mut moved = json!({ "id": 4, "type": "update_message", "message_id": 78, "edit_timestamp": 5,
            "stream_id": 12, "orig_subject": "trip", "subject": "trip to Porto", "propagate_mode": "change_all" });
        let i = parse_event(&moved, &nova(1)).unwrap_or_else(|| panic!("renamed"));
        assert_eq!(i.kind, Kind::Renamed { from: "trip".into() });
        assert_eq!(i.at.topic.map(|t| t.id).as_deref(), Some("trip to Porto"));
        // Only some of its messages went elsewhere: the topic is still there.
        moved["propagate_mode"] = json!("change_one");
        assert_eq!(parse_event(&moved, &nova(1)), None);
    }

    #[test]
    fn direct_messages_of_one_person_are_read_others_are_not() {
        let dm = json!({ "id": 3, "type": "message", "message": { "id": 77, "sender_id": 9,
            "sender_full_name": "Ada", "type": "private", "content": "link ABCD2345",
            "display_recipient": [{ "id": 9 }, { "id": 1 }] } });
        assert_eq!(
            parse_event(&dm, &nova(1)),
            Some(Inbound {
                at: At::private(Some("9".into())),
                update_id: "77".into(),
                from: "9".into(),
                lang: None,
                kind: Kind::Text {
                    name: "Ada".into(),
                    text: "link ABCD2345".into()
                }
            })
        );
        assert_eq!(parse_event(&dm, &nova(9)), None, "its own message");
        let mut group = dm.clone();
        group["message"]["display_recipient"] = json!([{ "id": 9 }, { "id": 1 }, { "id": 4 }]);
        assert_eq!(parse_event(&group, &nova(1)), None);
        assert_eq!(
            parse_event(&json!({ "id": 4, "type": "heartbeat" }), &nova(1)),
            None
        );
    }
}
