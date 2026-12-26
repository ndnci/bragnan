// Test values of the services' examples. cspell:ignore zhangsan
//! An intelligent robot of WeCom, on its long connection (ADR-0105,
//! <https://developer.work.weixin.qq.com/document/path/101463>). The worker opens a WebSocket to
//! WeCom, subscribes with the robot's BotID and Secret, and reads what people write to it. WeCom
//! keeps one connection per robot and sends through it too, so the connection is held by one
//! worker ([`ChatChannel::held`]): the others leave their messages in the outbox.
//!
//! Only one-to-one chats are read. The robot may write to a person for 24 hours after their last
//! message, at most 30 messages a minute. Answers are Markdown and numbered.

use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use aws_lc_rs::cipher::{AES_256, DecryptingKey, DecryptionContext, UnboundCipherKey};
use aws_lc_rs::iv::FixedLength;
use base64::engine::general_purpose::{GeneralPurpose, NO_PAD};
use base64::{Engine, alphabet};
use bragnan_core::config::{Config, WecomConfig};
use bragnan_core::error::{Error, ErrorKind};
use bragnan_net::Policy;
use bragnan_net::ws::WebSocket;
use serde_json::{Value, json};
use tokio::sync::Mutex;
use tokio::time::Instant;

use crate::channel::{About, Channel, ChatChannel, Fut};
use crate::socket::{self, Read};
use crate::{Attached, Inbound, Kind, Outgoing, unavailable};

pub static ABOUT: About = About {
    id: "wecom",
    title: "WeCom",
    two_way: true,
    confirmed: false,
    setting: "wecom",
    secret_field: "secret",
    link: "link {code}",
    stop: "unlink",
    slash: "",
    files: true,
    groups: false,
    topics: "",
    window_hours: Some(24),
    batches: false,
    buttons: false,
    callback: false,
    build,
};

fn build(cfg: &Config) -> Result<Option<Arc<dyn ChatChannel>>, Error> {
    Ok(match &cfg.wecom {
        Some(c) => Some(Arc::new(Wecom::new(c))),
        None => None,
    })
}

/// A Markdown message takes 20,480 bytes; a character takes up to 3.
const MAX_TEXT: usize = 6000;
/// How long one poll reads: short, as sending waits for the connection.
const READ: Duration = Duration::from_secs(2);
/// WeCom asks for a heartbeat every 30 seconds.
const BEAT: Duration = Duration::from_secs(30);
/// How long an answer to a command is awaited.
const ANSWER: Duration = Duration::from_secs(10);

#[derive(Default)]
struct Conn {
    ws: Option<WebSocket>,
    beat_at: Option<Instant>,
    /// Messages read while waiting for the answer to a command.
    waiting: VecDeque<Inbound>,
}

pub struct Wecom {
    url: String,
    policy: Policy,
    bot_id: String,
    secret: String,
    ids: AtomicU64,
    holding: AtomicBool,
    conn: Mutex<Conn>,
}

impl std::fmt::Debug for Wecom {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Wecom").finish_non_exhaustive()
    }
}

/// A person's userid, plain or encrypted: letters, digits and a few marks.
fn user_id(id: &str) -> Option<&str> {
    (!id.is_empty()
        && id.len() <= 128
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-.@=+/".contains(&b)))
    .then_some(id)
}

/// A message written to the robot in a one-to-one chat; `None` for anything else (groups,
/// events, answers to commands).
pub fn parse(frame: &Value) -> Option<Inbound> {
    if frame["cmd"].as_str() != Some("aibot_msg_callback") {
        return None;
    }
    let b = &frame["body"];
    // A call of the smart assistant or of a channel is not a person writing.
    if b["chattype"].as_str() != Some("single") || !b["compat_info"].is_null() {
        return None;
    }
    let from = user_id(b["from"]["userid"].as_str()?)?;
    let id = b["msgid"].as_str().filter(|id| id.len() <= 128)?;
    let kind = match (b["msgtype"].as_str(), b["text"]["content"].as_str()) {
        (Some("text"), Some(text)) => Kind::Text {
            name: String::new(),
            text: text.trim().to_owned(),
        },
        // A voice message comes as its text.
        (Some("voice"), _) => match b["voice"]["content"].as_str() {
            Some(text) => Kind::Text {
                name: String::new(),
                text: text.trim().to_owned(),
            },
            None => Kind::Other,
        },
        (Some(t @ ("image" | "file")), _) => {
            // The file is encrypted with a key of its own, given beside its address.
            let (url, key) = (b[t]["url"].as_str(), b[t]["aeskey"].as_str());
            let file = url
                .zip(key)
                .and_then(|(u, k)| Attached::new(Some(&format!("{k} {u}"))));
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

/// A file as it was before WeCom encrypted it: AES-256 in CBC mode, the start of the key as the first
/// block, filled up to a multiple of 32 bytes.
fn opened(key: &str, mut sealed: Vec<u8>) -> Option<Vec<u8>> {
    // 43 characters without their padding, whose last bits mean nothing.
    let lenient = GeneralPurpose::new(&alphabet::STANDARD, NO_PAD.with_decode_allow_trailing_bits(true));
    let key = lenient.decode(key.trim_end_matches('=')).ok()?;
    let iv: [u8; 16] = key.get(..16)?.try_into().ok()?;
    let cipher = DecryptingKey::cbc(UnboundCipherKey::new(&AES_256, &key).ok()?).ok()?;
    let context = DecryptionContext::Iv128(FixedLength::from(iv));
    let len = cipher.decrypt(&mut sealed, context).ok()?.len();
    let fill = usize::from(*sealed.get(len.checked_sub(1)?)?);
    if !(1..=32).contains(&fill) || fill > len {
        return None;
    }
    sealed.truncate(len - fill);
    Some(sealed)
}

async fn exchange(
    ws: &mut WebSocket,
    waiting: &mut VecDeque<Inbound>,
    frame: &Value,
    id: &str,
) -> Result<Value, Error> {
    let until = Instant::now() + ANSWER;
    socket::send(ws, frame, "WeCom").await?;
    loop {
        let Read::Json(v) = socket::read(ws, until, "WeCom").await? else {
            return Err(unavailable("WeCom"));
        };
        if v["headers"]["req_id"].as_str() == Some(id) && v["cmd"].is_null() {
            return Ok(v);
        }
        if let Some(inbound) = parse(&v) {
            waiting.push_back(inbound);
        }
    }
}

impl Wecom {
    pub fn new(cfg: &WecomConfig) -> Self {
        Self {
            policy: if cfg.url.starts_with("ws://") {
                Policy::AllowPrivate
            } else {
                Policy::PublicOnly
            },
            url: cfg.url.clone(),
            bot_id: cfg.bot_id.clone(),
            secret: cfg.secret.expose().clone(),
            ids: AtomicU64::new(1),
            holding: AtomicBool::new(false),
            conn: Mutex::new(Conn::default()),
        }
    }

    fn req_id(&self) -> String {
        format!("bragnan-{}", self.ids.fetch_add(1, Ordering::Relaxed))
    }

    /// Sends a command and waits for its answer, keeping the messages that come meanwhile.
    async fn command(&self, conn: &mut Conn, cmd: &str, body: Value) -> Result<(), Error> {
        let id = self.req_id();
        let mut frame = json!({ "cmd": cmd, "headers": { "req_id": id } });
        if !body.is_null() {
            frame["body"] = body;
        }
        let Some(ws) = conn.ws.as_mut() else {
            return Err(unavailable("WeCom"));
        };
        let v = match exchange(ws, &mut conn.waiting, &frame, &id).await {
            Ok(v) => v,
            Err(e) => {
                self.close(conn);
                return Err(e);
            }
        };
        match v["errcode"].as_i64() {
            Some(0) => Ok(()),
            code => Err(Error::new(
                ErrorKind::Forbidden,
                format!("WeCom refused the request ({}).", code.unwrap_or(-1)),
            )),
        }
    }

    fn close(&self, conn: &mut Conn) {
        conn.ws = None;
        self.holding.store(false, Ordering::Release);
    }

    async fn open(&self, conn: &mut Conn) -> Result<(), Error> {
        conn.ws = Some(socket::open(&self.url, self.policy, &[], "WeCom").await?);
        let subscribe = json!({ "bot_id": self.bot_id, "secret": self.secret });
        if let Err(e) = self.command(conn, "aibot_subscribe", subscribe).await {
            self.close(conn);
            return Err(if e.kind == ErrorKind::Forbidden {
                Error::new(ErrorKind::Forbidden, "WeCom refused the robot's BotID or Secret.")
            } else {
                e
            });
        }
        conn.beat_at = Some(Instant::now() + BEAT);
        self.holding.store(true, Ordering::Release);
        Ok(())
    }

    async fn listen(&self) -> Result<Vec<Inbound>, Error> {
        let mut conn = self.conn.lock().await;
        if let Some(i) = conn.waiting.pop_front() {
            return Ok(vec![i]);
        }
        if conn.ws.is_none() {
            self.open(&mut conn).await?;
        }
        if conn.beat_at.is_some_and(|at| Instant::now() >= at) {
            conn.beat_at = Some(Instant::now() + BEAT);
            self.command(&mut conn, "ping", Value::Null).await?;
        }
        let until = Instant::now() + READ;
        let mut out: Vec<Inbound> = conn.waiting.drain(..).collect();
        while out.is_empty() {
            let Some(ws) = conn.ws.as_mut() else { break };
            match socket::read(ws, until, "WeCom").await {
                Ok(Read::Json(v)) => out.extend(parse(&v)),
                Ok(Read::Quiet) => break,
                Err(e) => {
                    self.close(&mut conn);
                    return Err(e);
                }
            }
        }
        Ok(out)
    }
}

impl ChatChannel for Wecom {
    fn channel(&self) -> Channel {
        Channel::WECOM
    }

    fn send<'a>(&'a self, to: &'a str, out: &'a Outgoing) -> Fut<'a, Result<String, Error>> {
        Box::pin(async move {
            let to = user_id(to).ok_or_else(|| Error::field("chat", "invalid"))?;
            let text = out.rich_headed().fit(MAX_TEXT, crate::format::Rich::markdown);
            let body = json!({ "chatid": to, "chat_type": 1, "msgtype": "markdown",
                               "markdown": { "content": text } });
            let mut conn = self.conn.lock().await;
            if conn.ws.is_none() {
                return Err(unavailable("WeCom"));
            }
            self.command(&mut conn, "aibot_send_msg", body).await?;
            Ok(String::new())
        })
    }

    /// Subscribing would take the connection from the worker that holds it: only the setup is
    /// checked here, and WeCom checks the BotID and Secret when the worker connects.
    fn fetch<'a>(
        &'a self,
        _from: &'a str,
        file: &'a Attached,
        max: usize,
    ) -> Fut<'a, Result<Vec<u8>, Error>> {
        Box::pin(async move {
            let (key, url) = file
                .id
                .split_once(' ')
                .ok_or_else(|| Error::field("file", "invalid"))?;
            let sealed = crate::media::at_address(url, Policy::PublicOnly, "WeCom", max + 32).await?;
            opened(key, sealed).ok_or_else(|| unavailable("WeCom"))
        })
    }

    fn check(&self) -> Fut<'_, Result<(), Error>> {
        Box::pin(async { Ok(()) })
    }

    fn polls(&self) -> bool {
        true
    }

    fn poll<'a>(&'a self, cursor: &'a str) -> Fut<'a, Result<(Vec<Inbound>, String), Error>> {
        Box::pin(async move { Ok((self.listen().await?, cursor.to_owned())) })
    }

    fn held(&self) -> bool {
        true
    }

    fn holding(&self) -> bool {
        self.holding.load(Ordering::Acquire)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use bragnan_net::ws::Message;
    use futures_util::{SinkExt, StreamExt};

    fn callback(chattype: &str) -> Value {
        json!({ "cmd": "aibot_msg_callback", "headers": { "req_id": "w1" },
                "body": { "msgid": "MSGID", "aibotid": "aib1", "chattype": chattype,
                          "from": { "userid": "zhangsan" }, "msgtype": "text",
                          "text": { "content": " link 123456 " } } })
    }

    #[test]
    fn a_file_is_opened_with_the_key_beside_it() {
        use aws_lc_rs::cipher::{EncryptingKey, EncryptionContext};
        let raw = [7u8; 32];
        let key = base64::engine::general_purpose::STANDARD_NO_PAD.encode(raw);
        let mut data = b"%PDF-1.7 a small file".to_vec();
        let fill = 32 - data.len() % 32;
        data.extend(std::iter::repeat_n(u8::try_from(fill).unwrap_or(0), fill));
        let iv: [u8; 16] = [7; 16];
        let cipher = UnboundCipherKey::new(&AES_256, &raw).and_then(EncryptingKey::cbc);
        let cipher = cipher.unwrap_or_else(|_| panic!("key"));
        let sealed = cipher.less_safe_encrypt(&mut data, EncryptionContext::Iv128(FixedLength::from(iv)));
        assert!(sealed.is_ok());
        assert_eq!(
            opened(&key, data.clone()).as_deref(),
            Some(&b"%PDF-1.7 a small file"[..])
        );
        assert_eq!(opened("short", data.clone()), None);
        assert_eq!(opened(&key, vec![1; 7]), None);
    }

    #[test]
    fn one_to_one_messages_are_read() {
        assert_eq!(
            parse(&callback("single")),
            Some(Inbound {
                at: crate::At::default(),
                update_id: "MSGID".into(),
                from: "zhangsan".into(),
                lang: None,
                kind: Kind::Text {
                    name: String::new(),
                    text: "link 123456".into()
                },
            })
        );
        assert!(parse(&callback("group")).is_none());
        let mut assistant = callback("single");
        assistant["body"]["compat_info"] = json!({ "source": "ai_assistant" });
        assert!(parse(&assistant).is_none());
        assert!(parse(&json!({ "headers": { "req_id": "x" }, "errcode": 0 })).is_none());
    }

    /// A WeCom that takes one subscription, pushes one message, and answers every command.
    async fn server(secret: &'static str) -> (String, Arc<std::sync::Mutex<Vec<Value>>>) {
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("ws://{}", listener.local_addr().unwrap());
        let kept = seen.clone();
        tokio::spawn(async move {
            let (tcp, _) = listener.accept().await.unwrap();
            let mut ws = tokio_tungstenite::accept_async(tcp).await.unwrap();
            while let Some(Ok(Message::Text(t))) = ws.next().await {
                let v: Value = serde_json::from_str(t.as_str()).unwrap();
                kept.lock().unwrap().push(v.clone());
                let ok = v["cmd"] != "aibot_subscribe" || v["body"]["secret"] == secret;
                let answer =
                    json!({ "headers": v["headers"], "errcode": if ok { 0 } else { 40_001 }, "errmsg": "x" });
                if v["cmd"] == "aibot_send_msg" {
                    // A message comes before the answer to the command.
                    let mut other = callback("single");
                    other["body"]["msgid"] = json!("MSGID2");
                    ws.send(Message::text(other.to_string())).await.unwrap();
                }
                ws.send(Message::text(answer.to_string())).await.unwrap();
                if v["cmd"] == "aibot_subscribe" && ok {
                    ws.send(Message::text(callback("single").to_string()))
                        .await
                        .unwrap();
                }
            }
        });
        (url, seen)
    }

    fn wecom(url: String) -> Wecom {
        Wecom::new(&WecomConfig {
            bot_id: "aib1".into(),
            secret: bragnan_core::redact::Secret::new("right".into()),
            url,
        })
    }

    #[tokio::test]
    async fn the_connection_reads_and_sends_and_keeps_what_comes_between() {
        let (url, seen) = server("right").await;
        let w = wecom(url);
        assert!(!w.holding());
        let (got, _) = w.poll("").await.unwrap();
        assert_eq!(got[0].update_id, "MSGID");
        assert!(w.holding());
        w.send("zhangsan", &Outgoing::markdown("**Hi**")).await.unwrap();
        let (got, _) = w.poll("").await.unwrap();
        assert_eq!(got[0].update_id, "MSGID2");
        let seen = seen.lock().unwrap().clone();
        assert_eq!(seen[0]["body"], json!({ "bot_id": "aib1", "secret": "right" }));
        assert_eq!(
            seen[1]["body"],
            json!({ "chatid": "zhangsan", "chat_type": 1, "msgtype": "markdown", "markdown": { "content": "**Hi**" } })
        );
    }

    #[tokio::test]
    async fn a_wrong_secret_is_refused() {
        let (url, _) = server("right").await;
        let w = Wecom::new(&WecomConfig {
            bot_id: "aib1".into(),
            secret: bragnan_core::redact::Secret::new("wrong".into()),
            url,
        });
        assert_eq!(w.poll("").await.unwrap_err().kind, ErrorKind::Forbidden);
        assert!(!w.holding());
    }
}
