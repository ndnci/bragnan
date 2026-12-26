// Test values of the services' examples. cspell:ignore dingabc dsfs
//! A robot of a DingTalk app of the organization, in Stream mode (ADR-0105,
//! <https://open.dingtalk.com/document/direction/stream-mode-protocol-access-description>): the
//! worker asks DingTalk for a ticket, opens a WebSocket with it and reads what is written to the
//! robot, acknowledging each push; nothing calls this instance. Answers go through the robot's
//! one-to-one messages API, as Markdown. Buttons need card templates made in DingTalk's console:
//! answers are numbered.

use std::sync::Arc;
use std::time::Duration;

use bragnan_core::config::{Config, DingtalkConfig};
use bragnan_core::error::{Error, ErrorKind};
use bragnan_net::Policy;
use bragnan_net::reqwest::StatusCode;
use bragnan_net::ws::WebSocket;
use serde_json::{Value, json};
use tokio::sync::Mutex;
use tokio::time::Instant;

use crate::channel::{About, Channel, ChatChannel, Fut};
use crate::socket::{self, Read};
use crate::{Api, Attached, Inbound, Kind, Outgoing, unavailable};

pub static ABOUT: About = About {
    id: "dingtalk",
    title: "DingTalk",
    two_way: true,
    confirmed: false,
    setting: "dingtalk",
    secret_field: "client_secret",
    link: "link {code}",
    stop: "unlink",
    slash: "",
    files: true,
    groups: false,
    topics: "",
    window_hours: None,
    // Each message sent counts against the organization's monthly calls.
    batches: true,
    buttons: false,
    callback: false,
    build,
};

fn build(cfg: &Config) -> Result<Option<Arc<dyn ChatChannel>>, Error> {
    Ok(match &cfg.dingtalk {
        Some(c) => Some(Arc::new(Dingtalk::new(c)?)),
        None => None,
    })
}

/// A Markdown message of a robot: kept to a size DingTalk shows whole.
const MAX_TEXT: usize = 4000;
/// The topic of what people write to the robot.
const ROBOT_TOPIC: &str = "/v1.0/im/bot/messages/get";

pub struct Dingtalk {
    api: Api,
    client_id: String,
    client_secret: String,
    robot_code: String,
    token: Mutex<Option<(String, Instant)>>,
    stream: Mutex<Option<WebSocket>>,
}

impl std::fmt::Debug for Dingtalk {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Dingtalk").finish_non_exhaustive()
    }
}

/// A person's id in the organization (`senderStaffId`).
fn staff_id(id: &str) -> Option<&str> {
    (!id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-'))
    .then_some(id)
}

/// The answer a push of the stream needs, which DingTalk waits for: a ping echoed, others
/// acknowledged. `None` for what needs none (the notice that the connection ends).
pub fn reply_to(frame: &Value) -> Option<Value> {
    let headers = &frame["headers"];
    let id = headers["messageId"].as_str()?;
    let data = match (frame["type"].as_str(), headers["topic"].as_str()) {
        (Some("SYSTEM"), Some("ping")) => frame["data"].as_str().unwrap_or("{}").to_owned(),
        (Some("SYSTEM"), _) => return None,
        (Some("CALLBACK"), _) => json!({ "response": {} }).to_string(),
        _ => json!({ "status": "SUCCESS", "message": "success" }).to_string(),
    };
    Some(
        json!({ "code": 200, "headers": { "contentType": "application/json", "messageId": id },
                 "message": "OK", "data": data }),
    )
}

/// A message written to the robot in a one-to-one chat; `None` for anything else.
pub fn parse(frame: &Value) -> Option<Inbound> {
    if frame["type"].as_str() != Some("CALLBACK") || frame["headers"]["topic"].as_str() != Some(ROBOT_TOPIC) {
        return None;
    }
    let m: Value = serde_json::from_str(frame["data"].as_str()?).ok()?;
    if m["conversationType"].as_str() != Some("1") {
        return None;
    }
    let from = staff_id(m["senderStaffId"].as_str()?)?;
    let id = m["msgId"].as_str().filter(|id| id.len() <= 128)?;
    let kind = match (m["msgtype"].as_str(), m["text"]["content"].as_str()) {
        (Some("text"), Some(text)) => Kind::Text {
            name: m["senderNick"]
                .as_str()
                .unwrap_or_default()
                .chars()
                .take(120)
                .collect(),
            text: text.trim().to_owned(),
        },
        // DingTalk writes down by itself what is said in a voice message.
        (Some(t @ ("picture" | "audio" | "video" | "file")), _) => {
            let written = m["content"]["recognition"].as_str().unwrap_or_default();
            let file = Attached::new(m["content"]["downloadCode"].as_str())
                .filter(|_| written.is_empty())
                .map(|f| f.named(m["content"]["fileName"].as_str()).spoken(t == "audio"));
            let name = m["senderNick"].as_str().unwrap_or_default();
            Kind::said(name, written, file.into_iter().collect())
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

impl Dingtalk {
    pub fn new(cfg: &DingtalkConfig) -> Result<Self, Error> {
        Ok(Self {
            api: Api::new(&cfg.api_url, Duration::from_secs(30))?,
            client_id: cfg.client_id.clone(),
            client_secret: cfg.client_secret.expose().clone(),
            robot_code: cfg.robot_code.clone(),
            token: Mutex::new(None),
            stream: Mutex::new(None),
        })
    }

    async fn post(&self, path: &str, token: Option<&str>, body: &Value) -> Result<Value, Error> {
        let client = self.api.client().await?;
        let mut request = client.post(self.api.url(path)).json(body);
        if let Some(t) = token {
            request = request.header("x-acs-dingtalk-access-token", t);
        }
        let res = request.send().await.map_err(|_| unavailable("DingTalk"))?;
        let status = res.status();
        let v: Value = res.json().await.unwrap_or(Value::Null);
        if status.is_success() {
            return Ok(v);
        }
        let kind = match status {
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => ErrorKind::Forbidden,
            StatusCode::TOO_MANY_REQUESTS => ErrorKind::RateLimited,
            StatusCode::BAD_REQUEST => ErrorKind::BadRequest,
            _ => ErrorKind::Unavailable,
        };
        Err(Error::new(
            kind,
            format!(
                "DingTalk refused the request ({}).",
                v["code"].as_str().unwrap_or(status.as_str())
            ),
        ))
    }

    async fn token(&self, fresh: bool) -> Result<String, Error> {
        let mut slot = self.token.lock().await;
        if !fresh
            && let Some((t, until)) = slot.as_ref()
            && Instant::now() < *until
        {
            return Ok(t.clone());
        }
        let v = self
            .post(
                "/v1.0/oauth2/accessToken",
                None,
                &json!({ "appKey": self.client_id, "appSecret": self.client_secret }),
            )
            .await?;
        let token = v["accessToken"].as_str().ok_or_else(|| unavailable("DingTalk"))?;
        let life = v["expireIn"].as_u64().unwrap_or(600);
        let until = Instant::now() + Duration::from_secs(life.saturating_sub(300).max(60));
        *slot = Some((token.to_owned(), until));
        Ok(token.to_owned())
    }

    /// A ticket, then the WebSocket it opens (once, within 90 seconds).
    async fn open(&self) -> Result<WebSocket, Error> {
        let v = self
            .post(
                "/v1.0/gateway/connections/open",
                None,
                &json!({ "clientId": self.client_id, "clientSecret": self.client_secret,
                         "subscriptions": [{ "type": "CALLBACK", "topic": ROBOT_TOPIC }],
                         "ua": concat!("bragnan/", env!("CARGO_PKG_VERSION")) }),
            )
            .await?;
        let (Some(endpoint), Some(ticket)) = (v["endpoint"].as_str(), v["ticket"].as_str()) else {
            return Err(unavailable("DingTalk"));
        };
        let base = if endpoint.contains("://") {
            endpoint.trim_end_matches('/').to_owned()
        } else {
            format!("wss://{}/connect", endpoint.trim_end_matches('/'))
        };
        // Only DingTalk's own servers, but for a test server on this computer.
        let host = url::Url::parse(&base)
            .ok()
            .and_then(|u| u.host_str().map(str::to_owned));
        let trusted = host.is_some_and(|h| h == "dingtalk.com" || h.ends_with(".dingtalk.com"))
            && base.starts_with("wss://");
        if !trusted && self.api.policy() != Policy::AllowPrivate {
            return Err(unavailable("DingTalk"));
        }
        let url = format!("{base}?ticket={}", crate::segment(ticket));
        socket::open(&url, self.api.policy(), &[], "DingTalk").await
    }

    async fn listen(&self) -> Result<Vec<Inbound>, Error> {
        let mut slot = self.stream.lock().await;
        if slot.is_none() {
            *slot = Some(self.open().await?);
        }
        let until = Instant::now() + socket::WAIT;
        let mut out = Vec::new();
        while let Some(ws) = slot.as_mut() {
            let frame = match socket::read(ws, until, "DingTalk").await {
                Ok(Read::Json(v)) => v,
                Ok(Read::Quiet) => break,
                Err(e) => {
                    *slot = None;
                    return if out.is_empty() { Err(e) } else { Ok(out) };
                }
            };
            if let Some(answer) = reply_to(&frame)
                && socket::send(ws, &answer, "DingTalk").await.is_err()
            {
                *slot = None;
                break;
            }
            // DingTalk ends the connection: a new ticket and a new one, at the next poll.
            if frame["type"].as_str() == Some("SYSTEM")
                && frame["headers"]["topic"].as_str() == Some("disconnect")
            {
                *slot = None;
                break;
            }
            if let Some(inbound) = parse(&frame) {
                out.push(inbound);
                break;
            }
        }
        Ok(out)
    }
}

impl ChatChannel for Dingtalk {
    fn channel(&self) -> Channel {
        Channel::DINGTALK
    }

    fn send<'a>(&'a self, to: &'a str, out: &'a Outgoing) -> Fut<'a, Result<String, Error>> {
        Box::pin(async move {
            let to = staff_id(to).ok_or_else(|| Error::field("chat", "invalid"))?;
            let rich = out.rich_headed();
            // The title is what notifications and the chat list show.
            let title: String = rich
                .text
                .lines()
                .next()
                .unwrap_or("Bragnan")
                .chars()
                .take(40)
                .collect();
            let text = rich.fit(MAX_TEXT, crate::format::Rich::markdown);
            let body = json!({ "robotCode": self.robot_code, "userIds": [to], "msgKey": "sampleMarkdown",
                               "msgParam": json!({ "title": title, "text": text }).to_string() });
            let mut fresh = false;
            let v = loop {
                let token = self.token(fresh).await?;
                match self
                    .post("/v1.0/robot/oToMessages/batchSend", Some(&token), &body)
                    .await
                {
                    Err(e) if e.kind == ErrorKind::Forbidden && !fresh => fresh = true,
                    r => break r?,
                }
            };
            let listed = |key: &str| {
                v[key]
                    .as_array()
                    .is_some_and(|a| a.iter().any(|x| x.as_str() == Some(to)))
            };
            if listed("invalidStaffIdList") {
                return Err(Error::new(
                    ErrorKind::Forbidden,
                    "DingTalk does not know this person in the organization.",
                ));
            }
            if listed("flowControlledStaffIdList") {
                return Err(Error::new(ErrorKind::RateLimited, "DingTalk asks to slow down."));
            }
            Ok(v["processQueryKey"].as_str().unwrap_or_default().to_owned())
        })
    }

    fn fetch<'a>(
        &'a self,
        _from: &'a str,
        file: &'a Attached,
        max: usize,
    ) -> Fut<'a, Result<Vec<u8>, Error>> {
        Box::pin(async move {
            let body = json!({ "downloadCode": file.id, "robotCode": self.robot_code });
            let token = self.token(false).await?;
            let v = self
                .post("/v1.0/robot/messageFiles/download", Some(&token), &body)
                .await?;
            let url = v["downloadUrl"].as_str().ok_or_else(|| unavailable("DingTalk"))?;
            crate::media::at_address(url, self.api.policy(), "DingTalk", max).await
        })
    }

    fn check(&self) -> Fut<'_, Result<(), Error>> {
        Box::pin(async { self.token(true).await.map(|_| ()) })
    }

    fn polls(&self) -> bool {
        true
    }

    fn poll<'a>(&'a self, cursor: &'a str) -> Fut<'a, Result<(Vec<Inbound>, String), Error>> {
        Box::pin(async move { Ok((self.listen().await?, cursor.to_owned())) })
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use axum::Router;
    use axum::extract::State;
    use axum::routing::post;
    use std::sync::Mutex as StdMutex;

    fn robot(conversation_type: &str) -> Value {
        let data = json!({ "conversationId": "cid1", "conversationType": conversation_type, "msgId": "msgL1",
                           "senderNick": "Ada", "senderStaffId": "manager4321", "robotCode": "dingabc",
                           "msgtype": "text", "text": { "content": " link 123456 " } });
        json!({ "specVersion": "1.0", "type": "CALLBACK",
                "headers": { "contentType": "application/json", "messageId": "m1", "topic": ROBOT_TOPIC },
                "data": data.to_string() })
    }

    #[test]
    fn one_to_one_messages_are_read_and_every_push_answered() {
        assert_eq!(
            parse(&robot("1")),
            Some(Inbound {
                at: crate::At::default(),
                update_id: "msgL1".into(),
                from: "manager4321".into(),
                lang: None,
                kind: Kind::Text {
                    name: "Ada".into(),
                    text: "link 123456".into()
                },
            })
        );
        assert!(parse(&robot("2")).is_none());
        assert_eq!(
            reply_to(&robot("1")).unwrap(),
            json!({ "code": 200, "headers": { "contentType": "application/json", "messageId": "m1" },
                    "message": "OK", "data": "{\"response\":{}}" })
        );
        let ping = json!({ "type": "SYSTEM", "headers": { "topic": "ping", "messageId": "p1" },
                           "data": "{\"opaque\":\"123-dsfs\"}" });
        assert_eq!(reply_to(&ping).unwrap()["data"], "{\"opaque\":\"123-dsfs\"}");
        let bye = json!({ "type": "SYSTEM", "headers": { "topic": "disconnect", "messageId": "d1" }, "data": "{}" });
        assert!(reply_to(&bye).is_none());
        assert!(staff_id("../x").is_none());
    }

    type Seen = Arc<StdMutex<Vec<Value>>>;

    #[tokio::test]
    async fn answers_go_to_the_person_as_markdown() {
        let seen: Seen = Arc::default();
        let app = Router::new()
            .route(
                "/v1.0/oauth2/accessToken",
                post(|| async { axum::Json(json!({ "accessToken": "at", "expireIn": 7200 })) }),
            )
            .route(
                "/v1.0/robot/oToMessages/batchSend",
                post(
                    |State(seen): State<Seen>,
                     headers: axum::http::HeaderMap,
                     axum::Json(body): axum::Json<Value>| async move {
                        assert_eq!(headers["x-acs-dingtalk-access-token"], "at");
                        seen.lock().unwrap().push(body);
                        axum::Json(json!({ "processQueryKey": "pqk", "invalidStaffIdList": ["gone1"] }))
                    },
                ),
            )
            .with_state(seen.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let d = Dingtalk::new(&DingtalkConfig {
            client_id: "dingabc".into(),
            client_secret: bragnan_core::redact::Secret::new("ds".into()),
            robot_code: "dingabc".into(),
            api_url: url,
        })
        .unwrap();
        d.check().await.unwrap();
        let key = d
            .send("manager4321", &Outgoing::markdown("**Hi** Ada"))
            .await
            .unwrap();
        assert_eq!(key, "pqk");
        let body = seen.lock().unwrap()[0].clone();
        assert_eq!(body["userIds"], json!(["manager4321"]));
        assert_eq!(body["msgKey"], "sampleMarkdown");
        let param: Value = serde_json::from_str(body["msgParam"].as_str().unwrap()).unwrap();
        assert_eq!(param["text"], "**Hi** Ada");
        assert_eq!(
            d.send("gone1", &Outgoing::text("x")).await.unwrap_err().kind,
            ErrorKind::Forbidden
        );
    }

    #[tokio::test]
    async fn the_stream_opens_with_a_ticket_and_every_push_is_answered() {
        use bragnan_net::ws::Message;
        use futures_util::{SinkExt, StreamExt};

        let ws_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let endpoint = format!("ws://{}/connect", ws_listener.local_addr().unwrap());
        let answers: Seen = Arc::default();
        let kept = answers.clone();
        tokio::spawn(async move {
            let (tcp, _) = ws_listener.accept().await.unwrap();
            let check =
                |req: &tokio_tungstenite::tungstenite::handshake::server::Request,
                 res: tokio_tungstenite::tungstenite::handshake::server::Response| {
                    assert_eq!(req.uri().query(), Some("ticket=t%2B1"));
                    Ok(res)
                };
            let mut ws = tokio_tungstenite::accept_hdr_async(tcp, check).await.unwrap();
            let ping = json!({ "specVersion": "1.0", "type": "SYSTEM",
                               "headers": { "topic": "ping", "messageId": "p1", "contentType": "application/json" },
                               "data": "{\"opaque\":\"o-1\"}" });
            ws.send(Message::text(ping.to_string())).await.unwrap();
            ws.send(Message::text(robot("1").to_string())).await.unwrap();
            while let Some(Ok(Message::Text(t))) = ws.next().await {
                kept.lock()
                    .unwrap()
                    .push(serde_json::from_str(t.as_str()).unwrap());
            }
        });
        let app = Router::new().route(
            "/v1.0/gateway/connections/open",
            post(move |axum::Json(body): axum::Json<Value>| {
                let endpoint = endpoint.clone();
                async move {
                    assert_eq!(body["subscriptions"][0]["topic"], ROBOT_TOPIC);
                    axum::Json(json!({ "endpoint": endpoint, "ticket": "t+1" }))
                }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let d = Dingtalk::new(&DingtalkConfig {
            client_id: "dingabc".into(),
            client_secret: bragnan_core::redact::Secret::new("ds".into()),
            robot_code: "dingabc".into(),
            api_url: url,
        })
        .unwrap();
        let (got, _) = d.poll("").await.unwrap();
        assert_eq!(got[0].from, "manager4321");
        // The answers reach the server before the next poll reads anything.
        let _ = tokio::time::timeout(Duration::from_secs(1), d.poll("")).await;
        let answers = answers.lock().unwrap().clone();
        assert_eq!(answers[0]["headers"]["messageId"], "p1");
        assert_eq!(answers[0]["data"], "{\"opaque\":\"o-1\"}");
        assert_eq!(answers[1]["headers"]["messageId"], "m1");
        assert_eq!(answers[1]["data"], "{\"response\":{}}");
    }
}
