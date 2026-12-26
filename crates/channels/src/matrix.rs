//! Matrix (<https://spec.matrix.org/v1.16/client-server-api/>): an account of the homeserver for
//! the assistant. Messages arrive by long polling `/sync`, which works behind NAT; invitations are
//! accepted. Only unencrypted rooms of two people are read: the assistant has no encryption keys,
//! so in an encrypted room it says that it cannot read it. Answers are HTML; Matrix has no
//! buttons, so they are numbered ([`crate::ask`]).

use std::sync::Arc;
use std::time::Duration;

use bragnan_core::config::{Config, MatrixConfig};
use bragnan_core::error::{Error, ErrorKind};
use bragnan_net::reqwest::{RequestBuilder, StatusCode};
use serde_json::{Value, json};
use tokio::sync::OnceCell;
use uuid::Uuid;

use crate::channel::{About, Channel, ChatChannel, Fut, Hook, HookReply};
use crate::format::Rich;
use crate::{Api, Inbound, Kind, Outgoing, unavailable};

pub static ABOUT: About = About {
    id: "matrix",
    title: "Matrix",
    two_way: true,
    confirmed: false,
    setting: "matrix",
    secret_field: "access_token",
    link: "link {code}",
    stop: "unlink",
    slash: "",
    window_hours: None,
    batches: false,
    buttons: false,
    callback: false,
    build,
};

fn build(cfg: &Config) -> Result<Option<Arc<dyn ChatChannel>>, Error> {
    Ok(match &cfg.matrix {
        Some(m) => Some(Arc::new(Matrix::new(m)?)),
        None => None,
    })
}

/// How long one `/sync` waits for news.
const SYNC_MS: u64 = 25_000;

/// Only what the assistant reads: messages, encrypted ones (to say so), and who is in a room.
const FILTER: &str = r#"{"room":{"timeline":{"limit":20,"types":["m.room.message","m.room.encrypted"]},"state":{"types":["m.room.encryption"],"lazy_load_members":true},"ephemeral":{"not_types":["*"]},"account_data":{"not_types":["*"]}},"presence":{"not_types":["*"]},"account_data":{"not_types":["*"]}}"#;

pub struct Matrix {
    api: Api,
    token: String,
    me: OnceCell<String>,
}

/// A path segment: room ids (`!a:b`) and event ids are escaped.
fn seg(s: &str) -> String {
    url::form_urlencoded::byte_serialize(s.as_bytes())
        .collect::<String>()
        .replace('+', "%20")
}

impl Matrix {
    pub fn new(cfg: &MatrixConfig) -> Result<Self, Error> {
        Ok(Self {
            api: Api::private(
                &cfg.homeserver_url,
                Duration::from_millis(SYNC_MS) + Duration::from_secs(20),
            )?,
            token: cfg.access_token.expose().clone(),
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
        let url = self.api.url(path);
        let request = match method {
            "GET" => client.get(url),
            "PUT" => client.put(url),
            _ => client.post(url),
        };
        let res = fill(request.bearer_auth(&self.token))
            .send()
            .await
            .map_err(|_| unavailable("Matrix"))?;
        let status = res.status();
        let v: Value = res.json().await.map_err(|_| unavailable("Matrix"))?;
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
        let code = v["errcode"].as_str().unwrap_or("?");
        Err(Error::new(
            kind,
            format!("Matrix refused the request ({status}, {code})."),
        ))
    }

    /// The assistant's own user id (`@nova:example.org`).
    async fn me(&self) -> Result<&String, Error> {
        self.me
            .get_or_try_init(|| async {
                let v = self
                    .call("GET", "/_matrix/client/v3/account/whoami", |r| r)
                    .await?;
                v["user_id"]
                    .as_str()
                    .map(str::to_owned)
                    .ok_or_else(|| unavailable("Matrix"))
            })
            .await
    }

    async fn sync(&self, since: &str) -> Result<(Vec<Inbound>, String), Error> {
        let me = self.me().await?.clone();
        let timeout = SYNC_MS.to_string();
        let mut query = vec![
            ("filter", FILTER),
            ("timeout", timeout.as_str()),
            ("set_presence", "offline"),
        ];
        if !since.is_empty() {
            query.push(("since", since));
        }
        let path = format!("/_matrix/client/v3/sync?{}", crate::encode(&query));
        let v = self.call("GET", &path, |r| r).await?;
        let next = v["next_batch"]
            .as_str()
            .ok_or_else(|| unavailable("Matrix"))?
            .to_owned();
        for room in v["rooms"]["invite"]
            .as_object()
            .into_iter()
            .flat_map(|o| o.keys())
        {
            let path = format!("/_matrix/client/v3/rooms/{}/join", seg(room));
            if let Err(e) = self.call("POST", &path, |r| r.json(&json!({}))).await {
                tracing::info!(error = %e.message, "Matrix invitation not accepted");
            }
        }
        // The first sync is what happened before: only invitations are taken from it.
        if since.is_empty() {
            return Ok((Vec::new(), next));
        }
        let mut out = Vec::new();
        for (room, data) in v["rooms"]["join"].as_object().into_iter().flatten() {
            out.extend(parse_room(room, data, &me));
        }
        Ok((out, next))
    }

    async fn put_event(&self, room: &str, kind: &str, content: &Value) -> Result<String, Error> {
        let path = format!(
            "/_matrix/client/v3/rooms/{}/send/{kind}/{}",
            seg(room),
            Uuid::new_v4().simple()
        );
        let v = self.call("PUT", &path, |r| r.json(content)).await?;
        Ok(v["event_id"].as_str().unwrap_or_default().to_owned())
    }
}

/// A text message: plain words in `body`, their marks in HTML.
fn text_content(rich: &Rich) -> Value {
    let mut c = json!({ "msgtype": "m.text", "body": rich.text });
    if !rich.spans.is_empty() {
        c["format"] = json!("org.matrix.custom.html");
        c["formatted_body"] = json!(rich.html());
    }
    c
}

/// The messages of one joined room for the assistant: only rooms of two people.
pub fn parse_room(room: &str, data: &Value, me: &str) -> Vec<Inbound> {
    let members = data["summary"]["m.joined_member_count"].as_i64().unwrap_or(2);
    if members > 2 {
        return Vec::new();
    }
    let mut out = Vec::new();
    for e in data["timeline"]["events"].as_array().into_iter().flatten() {
        let (Some(id), Some(sender)) = (e["event_id"].as_str(), e["sender"].as_str()) else {
            continue;
        };
        if sender == me {
            continue;
        }
        let kind = match e["type"].as_str() {
            Some("m.room.encrypted") => Kind::Encrypted,
            Some("m.room.message") => {
                // An edit is not a new message.
                if e["content"]["m.relates_to"]["rel_type"].as_str() == Some("m.replace") {
                    continue;
                }
                match (e["content"]["msgtype"].as_str(), e["content"]["body"].as_str()) {
                    (Some("m.text"), Some(body)) => Kind::Text {
                        name: sender.chars().take(120).collect(),
                        text: body.to_owned(),
                    },
                    _ => Kind::Other,
                }
            }
            _ => continue,
        };
        out.push(Inbound {
            update_id: id.chars().take(200).collect(),
            from: room.to_owned(),
            lang: None,
            kind,
        });
    }
    out
}

impl ChatChannel for Matrix {
    fn channel(&self) -> Channel {
        Channel::MATRIX
    }

    fn send<'a>(&'a self, to: &'a str, out: &'a Outgoing) -> Fut<'a, Result<String, Error>> {
        Box::pin(async move {
            let content = text_content(&out.rich_headed());
            self.put_event(to, "m.room.message", &content).await
        })
    }

    fn webhook(&self, _hook: &Hook<'_>) -> Result<HookReply, Error> {
        Err(Error::not_found())
    }

    fn check(&self) -> Fut<'_, Result<(), Error>> {
        Box::pin(async {
            self.call("GET", "/_matrix/client/v3/account/whoami", |r| r)
                .await
                .map(|_| ())
        })
    }

    fn address(&self) -> Fut<'_, Option<String>> {
        Box::pin(async { self.me().await.ok().cloned() })
    }

    fn link_url<'a>(&'a self, _code: &'a str) -> Fut<'a, Option<String>> {
        Box::pin(async { Some(format!("https://matrix.to/#/{}", self.me().await.ok()?)) })
    }

    fn send_picture<'a>(&'a self, to: &'a str, png: Vec<u8>, caption: String) -> Fut<'a, Result<(), Error>> {
        Box::pin(async move {
            let size = png.len();
            let v = self
                .call("POST", "/_matrix/media/v3/upload?filename=chart.png", |r| {
                    r.header("content-type", "image/png").body(png)
                })
                .await?;
            let uri = v["content_uri"].as_str().ok_or_else(|| unavailable("Matrix"))?;
            let content = json!({ "msgtype": "m.image", "body": caption, "filename": "chart.png",
                                  "url": uri, "info": { "mimetype": "image/png", "size": size } });
            self.put_event(to, "m.room.message", &content).await.map(|_| ())
        })
    }

    /// An edit of the question (`m.replace`): clients show the new text in its place.
    fn settle<'a>(&'a self, to: &'a str, message_ref: &'a str, text: &'a str) -> Fut<'a, Result<(), Error>> {
        Box::pin(async move {
            let new = text_content(&Outgoing::text(text).rich());
            let content = json!({ "msgtype": "m.text", "body": format!("* {text}"), "m.new_content": new,
                                  "m.relates_to": { "rel_type": "m.replace", "event_id": message_ref } });
            self.put_event(to, "m.room.message", &content).await.map(|_| ())
        })
    }

    fn typing<'a>(&'a self, to: &'a str) -> Fut<'a, ()> {
        Box::pin(async move {
            let Ok(me) = self.me().await else {
                return;
            };
            let path = format!("/_matrix/client/v3/rooms/{}/typing/{}", seg(to), seg(me));
            let body = json!({ "typing": true, "timeout": 30_000 });
            let _ = self.call("PUT", &path, |r| r.json(&body)).await;
        })
    }

    fn polls(&self) -> bool {
        true
    }

    fn poll<'a>(&'a self, cursor: &'a str) -> Fut<'a, Result<(Vec<Inbound>, String), Error>> {
        Box::pin(self.sync(cursor))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_room_of_two_is_read_and_encryption_is_said() {
        let room = json!({ "summary": { "m.joined_member_count": 2 }, "timeline": { "events": [
            { "type": "m.room.message", "event_id": "$1", "sender": "@ada:x.example",
              "content": { "msgtype": "m.text", "body": "link ABCD2345" } },
            { "type": "m.room.message", "event_id": "$2", "sender": "@nova:x.example",
              "content": { "msgtype": "m.text", "body": "mine" } },
            { "type": "m.room.message", "event_id": "$3", "sender": "@ada:x.example",
              "content": { "msgtype": "m.text", "body": "* edited", "m.relates_to": { "rel_type": "m.replace" } } },
            { "type": "m.room.message", "event_id": "$4", "sender": "@ada:x.example",
              "content": { "msgtype": "m.image", "body": "cat.png" } },
            { "type": "m.room.encrypted", "event_id": "$5", "sender": "@ada:x.example", "content": {} }
        ] } });
        let got = parse_room("!r:x.example", &room, "@nova:x.example");
        let kinds: Vec<&Kind> = got.iter().map(|i| &i.kind).collect();
        assert_eq!(
            kinds,
            [
                &Kind::Text {
                    name: "@ada:x.example".into(),
                    text: "link ABCD2345".into()
                },
                &Kind::Other,
                &Kind::Encrypted
            ]
        );
        assert!(got.iter().all(|i| i.from == "!r:x.example"));
        let mut crowded = room.clone();
        crowded["summary"]["m.joined_member_count"] = json!(3);
        assert!(parse_room("!r:x.example", &crowded, "@nova:x.example").is_empty());
    }

    #[test]
    fn ids_are_escaped_in_paths() {
        assert_eq!(seg("!abc:x.example"), "%21abc%3Ax.example");
        assert_eq!(seg("$e/v t"), "%24e%2Fv%20t");
    }
}
