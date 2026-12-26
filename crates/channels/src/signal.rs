//! Signal, through a signal-cli daemon beside the server (<https://github.com/AsamK/signal-cli>,
//! `signal-cli-jsonrpc(5)`): its JSON-RPC API (`POST /api/v1/rpc`) sends, its event stream
//! (`GET /api/v1/events`, server-sent events) brings what people write. The daemon runs without an
//! account given (`daemon --http`), so each call names the account ([`SignalConfig::account`]).
//!
//! The daemon has no authentication: it is reached on the server's internal network only, never
//! published. It speaks as a Signal account of its own: a number registered for it, or a phone
//! the daemon is linked to as a device ([`start_link`], [`finish_link`]).
//!
//! People are known by their Signal account id (ACI), which stays when they change their number
//! or hide it. Signal has no buttons: answers are numbered ([`crate::ask`]). Its styles are ranges
//! beside the text ([`crate::format::Rich::signal`]).

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use bragnan_core::config::{Config, SignalConfig};
use bragnan_core::error::{Error, ErrorKind};
use serde_json::{Value, json};

use crate::channel::{About, Channel, ChatChannel, Fut};
use crate::{Api, Attached, Inbound, Kind, Outgoing, unavailable};

pub static ABOUT: About = About {
    id: "signal",
    title: "Signal",
    two_way: true,
    confirmed: false,
    setting: "signal",
    secret_field: "account",
    link: "link {code}",
    stop: "unlink",
    slash: "",
    files: true,
    groups: false,
    topics: "",
    window_hours: None,
    batches: false,
    buttons: false,
    callback: false,
    build,
};

fn build(cfg: &Config) -> Result<Option<Arc<dyn ChatChannel>>, Error> {
    Ok(match &cfg.signal {
        Some(s) => Some(Arc::new(Signal::new(s)?)),
        None => None,
    })
}

/// A request may wait this long; the event stream is read for less ([`WAIT`]).
const TIMEOUT: Duration = Duration::from_secs(60);

/// How long one poll reads the event stream.
const WAIT: Duration = Duration::from_secs(25);

/// Signal allows long messages; past this, the rest is in the app.
const MAX_TEXT: usize = 6000;

/// One event of the stream is a message's envelope: a few kilobytes.
const MAX_EVENT: usize = 1 << 20;

/// Linking waits this long for the phone to scan the code.
const LINK_WAIT: Duration = Duration::from_secs(90);

pub struct Signal {
    api: Api,
    account: String,
    ids: AtomicU64,
}

/// A JSON-RPC call to the daemon at `api`.
async fn call(api: &Api, id: u64, method: &str, params: Value) -> Result<Value, Error> {
    let client = api.client().await?;
    let body = json!({ "jsonrpc": "2.0", "method": method, "params": params, "id": id });
    let res = client
        .post(api.url("/api/v1/rpc"))
        .json(&body)
        .send()
        .await
        .map_err(|_| unavailable("The Signal service"))?;
    let v: Value = res.json().await.map_err(|_| unavailable("The Signal service"))?;
    if let Some(e) = v.get("error") {
        let code = e["code"].as_i64().unwrap_or_default();
        let message = e["message"].as_str().unwrap_or_default().to_ascii_lowercase();
        let kind = if message.contains("rate limit") {
            ErrorKind::RateLimited
        } else if message.contains("not registered") || message.contains("unregistered") {
            ErrorKind::Conflict
        } else if code == -32602 {
            ErrorKind::BadRequest
        } else {
            ErrorKind::Unavailable
        };
        return Err(Error::new(kind, format!("Signal refused the request ({code}).")));
    }
    Ok(v["result"].clone())
}

impl Signal {
    pub fn new(cfg: &SignalConfig) -> Result<Self, Error> {
        Ok(Self {
            api: Api::private(&cfg.url, TIMEOUT)?,
            account: cfg.account.clone(),
            ids: AtomicU64::new(1),
        })
    }

    async fn rpc(&self, method: &str, mut params: Value) -> Result<Value, Error> {
        params["account"] = json!(self.account);
        call(
            &self.api,
            self.ids.fetch_add(1, Ordering::Relaxed),
            method,
            params,
        )
        .await
    }

    /// Reads the event stream after event `last`; returns the messages and the last event's id.
    async fn listen(&self, last: &str) -> Result<(Vec<Inbound>, String), Error> {
        let client = self.api.client().await?;
        let url = format!(
            "{}?account={}",
            self.api.url("/api/v1/events"),
            crate::segment(&self.account)
        );
        let mut request = client.get(url).header("accept", "text/event-stream");
        if !last.is_empty() {
            request = request.header("last-event-id", last);
        }
        let mut res = request
            .send()
            .await
            .map_err(|_| unavailable("The Signal service"))?;
        if !res.status().is_success() {
            return Err(unavailable("The Signal service"));
        }
        let until = tokio::time::Instant::now() + WAIT;
        let mut buf = String::new();
        let mut cursor = last.to_owned();
        let mut out = Vec::new();
        loop {
            let chunk = match tokio::time::timeout_at(until, res.chunk()).await {
                Err(_) => break,
                Ok(Ok(Some(c))) => c,
                Ok(Ok(None)) => break,
                Ok(Err(_)) => {
                    if out.is_empty() {
                        return Err(unavailable("The Signal service"));
                    }
                    break;
                }
            };
            buf.push_str(&String::from_utf8_lossy(&chunk).replace("\r\n", "\n"));
            while let Some(end) = buf.find("\n\n") {
                let event: String = buf.drain(..end + 2).collect();
                let (id, data) = sse_event(&event);
                if let Some(id) = id {
                    cursor = id;
                }
                if let Some(m) = data
                    .and_then(|d| serde_json::from_str::<Value>(&d).ok())
                    .and_then(|v| parse(&v, &self.account))
                {
                    out.push(m);
                }
            }
            if buf.len() > MAX_EVENT {
                return Err(unavailable("The Signal service"));
            }
            // What came is handled at once, the stream is opened again at the next poll.
            if !out.is_empty() {
                break;
            }
        }
        Ok((out, cursor))
    }
}

/// The id and the data of one server-sent event.
fn sse_event(event: &str) -> (Option<String>, Option<String>) {
    let mut id = None;
    let mut data: Option<String> = None;
    for line in event.lines() {
        let (field, value) = line.split_once(':').unwrap_or((line, ""));
        let value = value.strip_prefix(' ').unwrap_or(value);
        match field {
            "id" => id = Some(value.to_owned()),
            "data" => match &mut data {
                Some(d) => {
                    d.push('\n');
                    d.push_str(value);
                }
                None => data = Some(value.to_owned()),
            },
            _ => {}
        }
    }
    (id, data)
}

/// One event of the stream; `None` for what is not a person's message to the account (a group,
/// a receipt, what the account's own devices sent…).
pub fn parse(v: &Value, account: &str) -> Option<Inbound> {
    if v["account"].as_str().is_some_and(|a| a != account) {
        return None;
    }
    let envelope = &v["envelope"];
    let message = envelope.get("dataMessage")?;
    if message.get("groupInfo").is_some_and(|g| !g.is_null()) || message.get("reaction").is_some() {
        return None;
    }
    let from = envelope["sourceUuid"].as_str().filter(|u| !u.is_empty())?;
    let timestamp = envelope["timestamp"].as_i64()?;
    let text = message["message"].as_str().unwrap_or_default().trim();
    let files = message["attachments"].as_array().into_iter().flatten();
    let files = files.filter_map(|a| {
        Some(
            Attached::new(a["id"].as_str())?
                .named(a["filename"].as_str())
                .typed(a["contentType"].as_str())
                .sized(a["size"].as_u64())
                .spoken(a["isVoiceNote"].as_bool() == Some(true)),
        )
    });
    let name = envelope["sourceName"]
        .as_str()
        .filter(|n| !n.is_empty())
        .or_else(|| envelope["sourceNumber"].as_str())
        .unwrap_or("Signal");
    Some(Inbound {
        at: crate::At::default(),
        update_id: format!("{from}:{timestamp}"),
        from: from.to_owned(),
        lang: None,
        kind: Kind::said(name, text, files.collect()),
    })
}

/// Starts linking the daemon to a phone as one of its devices: the address to show as a QR code,
/// which Signal on the phone scans (Settings → Linked devices).
pub async fn start_link(cfg: &SignalConfig) -> Result<String, Error> {
    let api = Api::private(&cfg.url, TIMEOUT)?;
    let v = call(&api, 1, "startLink", json!({})).await?;
    v["deviceLinkUri"]
        .as_str()
        .filter(|u| u.starts_with("sgnl://linkdevice?"))
        .map(str::to_owned)
        .ok_or_else(|| unavailable("The Signal service"))
}

/// Waits for the phone to scan the code of [`start_link`]; returns the number now linked.
pub async fn finish_link(cfg: &SignalConfig, uri: &str) -> Result<String, Error> {
    if !uri.starts_with("sgnl://linkdevice?") || uri.len() > 2000 {
        return Err(Error::field("uri", "invalid"));
    }
    let api = Api::private(&cfg.url, LINK_WAIT + Duration::from_secs(10))?;
    let params = json!({ "deviceLinkUri": uri, "deviceName": "Bragnan" });
    let v = tokio::time::timeout(LINK_WAIT, call(&api, 2, "finishLink", params))
        .await
        .map_err(|_| {
            Error::new(
                ErrorKind::Conflict,
                "The code was not scanned in time: show a new one.",
            )
        })??;
    v["number"]
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| unavailable("The Signal service"))
}

impl ChatChannel for Signal {
    fn channel(&self) -> Channel {
        Channel::SIGNAL
    }

    fn send<'a>(&'a self, to: &'a str, out: &'a Outgoing) -> Fut<'a, Result<String, Error>> {
        Box::pin(async move {
            let (text, styles) = out.rich_headed().bounded(MAX_TEXT).signal();
            let v = self
                .rpc(
                    "send",
                    json!({ "recipient": [to], "message": text, "textStyle": styles }),
                )
                .await?;
            Ok(v["timestamp"].as_i64().map(|t| t.to_string()).unwrap_or_default())
        })
    }

    fn send_picture<'a>(&'a self, to: &'a str, png: Vec<u8>, caption: String) -> Fut<'a, Result<(), Error>> {
        Box::pin(async move {
            let attachment = format!(
                "data:image/png;filename=answer.png;base64,{}",
                BASE64.encode(&png)
            );
            self.rpc(
                "send",
                json!({ "recipient": [to], "message": caption, "attachments": [attachment] }),
            )
            .await
            .map(|_| ())
        })
    }

    fn typing<'a>(&'a self, to: &'a str) -> Fut<'a, ()> {
        Box::pin(async move {
            let _ = self.rpc("sendTyping", json!({ "recipient": [to] })).await;
        })
    }

    /// Whether the daemon answers. The number may not be linked yet: that is done once the
    /// setting is saved ([`start_link`]).
    fn fetch<'a>(&'a self, from: &'a str, file: &'a Attached, max: usize) -> Fut<'a, Result<Vec<u8>, Error>> {
        Box::pin(async move {
            if file.size.is_some_and(|n| n > max as u64) {
                return Err(crate::media::too_large());
            }
            let v = self
                .rpc("getAttachment", json!({ "id": file.id, "recipient": from }))
                .await?;
            let data = v["data"].as_str().or(v.as_str());
            data.and_then(|d| BASE64.decode(d.trim()).ok())
                .filter(|b| b.len() <= max)
                .ok_or_else(|| unavailable("The Signal service"))
        })
    }

    fn check(&self) -> Fut<'_, Result<(), Error>> {
        Box::pin(async move {
            let id = self.ids.fetch_add(1, Ordering::Relaxed);
            call(&self.api, id, "listAccounts", json!({})).await.map(|_| ())
        })
    }

    fn address(&self) -> Fut<'_, Option<String>> {
        Box::pin(async move { Some(self.account.clone()) })
    }

    fn link_url<'a>(&'a self, _code: &'a str) -> Fut<'a, Option<String>> {
        Box::pin(async move { Some(format!("https://signal.me/#p/{}", self.account)) })
    }

    fn polls(&self) -> bool {
        true
    }

    fn poll<'a>(&'a self, cursor: &'a str) -> Fut<'a, Result<(Vec<Inbound>, String), Error>> {
        Box::pin(async move { self.listen(cursor).await })
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use axum::Router;
    use axum::extract::State;
    use axum::http::HeaderMap;
    use axum::routing::{get, post};
    use std::sync::Mutex;

    const ME: &str = "+15550001111";
    const ADA: &str = "0b8f7a54-1111-4222-8333-944455556666";
    const LINK: &str = "sgnl://linkdevice?uuid=AbCd&pub_key=EfGh";

    #[test]
    fn only_a_persons_own_messages_are_read() {
        let message = |extra: Value| {
            let mut v = json!({ "account": ME, "envelope": {
                "sourceUuid": ADA, "sourceNumber": null, "sourceName": "Ada",
                "timestamp": 1_700_000_000_000_i64,
                "dataMessage": { "timestamp": 1_700_000_000_000_i64, "message": " link 123456 " }
            }});
            if let Value::Object(m) = extra {
                for (k, x) in m {
                    v["envelope"]["dataMessage"][k] = x;
                }
            }
            v
        };
        assert_eq!(
            parse(&message(json!({})), ME),
            Some(Inbound {
                at: crate::At::default(),
                update_id: format!("{ADA}:1700000000000"),
                from: ADA.into(),
                lang: None,
                kind: Kind::Text {
                    name: "Ada".into(),
                    text: "link 123456".into()
                },
            })
        );
        assert!(parse(&message(json!({ "groupInfo": { "groupId": "g" } })), ME).is_none());
        assert!(parse(&message(json!({})), "+15550002222").is_none());
        let receipt =
            json!({ "account": ME, "envelope": { "sourceUuid": ADA, "timestamp": 1, "receiptMessage": {} } });
        assert!(parse(&receipt, ME).is_none());
        let sync = json!({ "account": ME, "envelope": { "sourceUuid": ADA, "timestamp": 1, "syncMessage": { "sentMessage": { "message": "x" } } } });
        assert!(parse(&sync, ME).is_none());
        assert_eq!(
            sse_event("id:7\nevent:receive\ndata:{\"a\":\ndata:1}\n\n"),
            (Some("7".into()), Some("{\"a\":\n1}".into()))
        );
    }

    type Seen = Arc<Mutex<Vec<Value>>>;

    async fn rpc(State(seen): State<Seen>, axum::Json(body): axum::Json<Value>) -> axum::Json<Value> {
        seen.lock().unwrap().push(body.clone());
        let result = match body["method"].as_str() {
            Some("listAccounts") => json!([{ "number": ME }]),
            Some("send") => json!({ "timestamp": 1_700_000_000_123_i64 }),
            Some("startLink") => json!({ "deviceLinkUri": LINK }),
            Some("finishLink") if body["params"]["deviceLinkUri"] == LINK => json!({ "number": ME }),
            _ => json!({}),
        };
        axum::Json(json!({ "jsonrpc": "2.0", "result": result, "id": body["id"] }))
    }

    async fn events(headers: HeaderMap) -> String {
        // After event 1, only event 2 is left.
        let after_one = headers.get("last-event-id").and_then(|v| v.to_str().ok()) == Some("1");
        let event = |id: u32, text: &str| {
            format!(
                "id:{id}\nevent:receive\ndata:{{\"account\":\"{ME}\",\"envelope\":{{\"sourceUuid\":\"{ADA}\",\"sourceName\":\"Ada\",\"timestamp\":{id},\"dataMessage\":{{\"message\":\"{text}\"}}}}}}\n\n"
            )
        };
        if after_one {
            event(2, "second")
        } else {
            format!("{}{}", event(1, "first"), event(2, "second"))
        }
    }

    #[tokio::test]
    async fn messages_come_from_the_stream_and_answers_go_by_rpc() {
        let seen: Seen = Arc::default();
        let app = Router::new()
            .route("/api/v1/rpc", post(rpc))
            .route("/api/v1/events", get(events))
            .with_state(seen.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let cfg = SignalConfig {
            url,
            account: ME.into(),
        };
        let signal = Signal::new(&cfg).unwrap();
        signal.check().await.unwrap();

        let (got, cursor) = signal.poll("1").await.unwrap();
        assert_eq!(cursor, "2");
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].from, ADA);

        let sent = signal.send(ADA, &Outgoing::markdown("**Hi** Ada")).await.unwrap();
        assert_eq!(sent, "1700000000123");
        let calls = seen.lock().unwrap().clone();
        let send = calls.iter().find(|c| c["method"] == "send").unwrap();
        assert_eq!(
            send["params"],
            json!({ "account": ME, "recipient": [ADA], "message": "Hi Ada", "textStyle": ["0:2:BOLD"] })
        );
        assert_eq!(
            signal.link_url("123456").await.as_deref(),
            Some("https://signal.me/#p/+15550001111")
        );

        // Linking to a phone: the code to show, then the number the phone linked.
        let uri = start_link(&cfg).await.unwrap();
        assert_eq!(uri, LINK);
        assert_eq!(finish_link(&cfg, &uri).await.unwrap(), ME);
        let finish = seen
            .lock()
            .unwrap()
            .iter()
            .rev()
            .find(|c| c["method"] == "finishLink")
            .cloned()
            .unwrap();
        assert_eq!(
            finish["params"],
            json!({ "deviceLinkUri": LINK, "deviceName": "Bragnan" })
        );
        assert!(
            finish_link(&cfg, "https://example.com/?sgnl://linkdevice?")
                .await
                .is_err()
        );
    }
}
