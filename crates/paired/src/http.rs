//! Asking the instance: with this device's token, renewed when it is about to end.

use std::time::Duration;

use anyhow::{Context as _, Result, anyhow, bail};
use bragnan_core::blocks::Blocked;
use futures_util::StreamExt as _;
use reqwest::{Method, RequestBuilder, Response, StatusCode};
use serde_json::{Value, json};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

use crate::Program;
use crate::store::{Session, Store};
use crate::text::{clean, short};

/// What the instance refused, in its words.
#[derive(Debug)]
pub struct Refused {
    pub status: u16,
    /// `field: code`, for what does not fit.
    fields: Vec<(String, String)>,
    title: String,
    /// What is full, when that is why (ADR-0142).
    blocked: Option<Blocked>,
}

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if let Some(b) = &self.blocked {
            return write!(f, "{}", b.plainly());
        }
        write!(f, "{}", clean(&self.title))?;
        for (field, code) in &self.fields {
            write!(f, "\n  {}: {}", clean(field), clean(code))?;
        }
        Ok(())
    }
}

impl std::error::Error for Refused {}

pub fn plain_client(program: &Program) -> Result<reqwest::Client> {
    Ok(reqwest::Client::builder()
        .user_agent(program.agent)
        .connect_timeout(Duration::from_secs(15))
        // The token goes to the paired instance and nowhere else.
        .redirect(reqwest::redirect::Policy::none())
        .build()?)
}

pub struct Client {
    http: reqwest::Client,
    store: Store,
    session: Session,
    gone: bool,
}

fn about_to_end(session: &Session) -> bool {
    OffsetDateTime::parse(&session.expires_at, &Rfc3339).map_or(true, |end| {
        end - OffsetDateTime::now_utc() < time::Duration::minutes(1)
    })
}

impl Client {
    pub fn open(store: Store) -> Result<Self> {
        Ok(Self {
            http: plain_client(store.program())?,
            session: store.load()?,
            store,
            gone: false,
        })
    }

    pub fn site(&self) -> &str {
        &self.session.url
    }

    pub fn session(&self) -> &Session {
        &self.session
    }

    /// The instance closed this computer's session.
    pub fn gone(&self) -> bool {
        self.gone
    }

    /// Another program may have renewed the tokens meanwhile: they are read again under the lock.
    async fn fresh(&mut self) -> Result<()> {
        if !about_to_end(&self.session) {
            return Ok(());
        }
        let store = self.store.clone();
        let _held = tokio::task::spawn_blocking(move || store.lock()).await??;
        self.session = self.store.load()?;
        if !about_to_end(&self.session) {
            return Ok(());
        }
        // Asked at the same time as new tokens: rarely, and before they are sent anywhere.
        self.follow_the_instance().await?;
        let answer = self
            .http
            .post(format!("{}/api/v1/auth/refresh", self.session.url))
            .json(&json!({ "refresh_token": self.session.refresh_token }))
            .send()
            .await
            .with_context(|| format!("{} does not answer", self.session.url))?;
        if matches!(answer.status(), StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN) {
            self.gone = true;
            bail!(signed_out(self.store.program()));
        }
        let got = whole(self.checked(answer).await?, SHORT).await?;
        let got: Value = serde_json::from_slice(&got).context("the server's answer cannot be read")?;
        let part = |name: &str| {
            got[name]
                .as_str()
                .map(str::to_owned)
                .context("the server's answer cannot be read")
        };
        self.session.token = part("token")?;
        self.session.expires_at = part("expires_at")?;
        self.session.refresh_token = part("refresh_token")?;
        self.store.save(&self.session)
    }

    /// Another domain may have become the main one of the instance. The lock of the session is held.
    async fn follow_the_instance(&mut self) -> Result<bool> {
        let Some(url) = crate::pair::moved(&self.http, &self.session.url, &self.session.fingerprint).await
        else {
            return Ok(false);
        };
        eprintln!("Your Bragnan is now at {}.", clean(&url));
        self.session.url = url;
        self.store.save(&self.session)?;
        Ok(true)
    }

    /// The server in front of a former address sends everything to the new one.
    async fn sent_elsewhere(&mut self) -> Result<bool> {
        let store = self.store.clone();
        let _held = tokio::task::spawn_blocking(move || store.lock()).await??;
        let before = std::mem::replace(&mut self.session, self.store.load()?).url;
        Ok(self.session.url != before || self.follow_the_instance().await?)
    }

    pub async fn request(&mut self, method: Method, path: &str) -> Result<RequestBuilder> {
        self.fresh().await?;
        Ok(self
            .http
            .request(method, format!("{}{path}", self.session.url))
            .bearer_auth(&self.session.token))
    }

    /// Another part of this program renewed the tokens just before: what was refused is asked once more.
    fn renewed(&mut self) -> bool {
        match self.store.load() {
            Ok(session) if session.token != self.session.token => {
                self.session = session;
                self.gone = false;
                true
            }
            _ => false,
        }
    }

    /// What the instance answered. After an error, [`Client::gone`] says whether it closed the session.
    pub async fn send(&mut self, method: Method, path: &str, body: Option<&Value>) -> Result<Response> {
        let mut again = true;
        loop {
            let mut request = self.request(method.clone(), path).await?;
            if let Some(body) = body {
                request = request.json(body);
            }
            let answer = request
                .timeout(Duration::from_secs(120))
                .send()
                .await
                .with_context(|| format!("{} does not answer", self.session.url))?;
            self.gone = answer.status() == StatusCode::UNAUTHORIZED;
            if self.gone && std::mem::take(&mut again) && self.renewed() {
                continue;
            }
            if answer.status().is_redirection() && std::mem::take(&mut again) && self.sent_elsewhere().await?
            {
                continue;
            }
            return self.checked(answer).await;
        }
    }

    /// The answer as JSON; null when there is none.
    pub async fn call(&mut self, method: Method, path: &str, body: Option<&Value>) -> Result<Value> {
        let bytes = whole(self.send(method, path, body).await?, LONG).await?;
        if bytes.is_empty() {
            return Ok(Value::Null);
        }
        serde_json::from_slice(&bytes).context("the server's answer cannot be read")
    }

    pub async fn get(&mut self, path: &str) -> Result<Value> {
        self.call(Method::GET, path, None).await
    }

    pub async fn post(&mut self, path: &str, body: &Value) -> Result<Value> {
        self.call(Method::POST, path, Some(body)).await
    }

    /// Gives bytes of a `kind`, such as `audio/wav`, for an answer in JSON.
    pub async fn give(&mut self, path: &str, kind: &str, bytes: Vec<u8>) -> Result<Value> {
        let answer = self
            .request(Method::POST, path)
            .await?
            .header(reqwest::header::CONTENT_TYPE, kind)
            .body(bytes)
            .timeout(Duration::from_secs(120))
            .send()
            .await
            .with_context(|| format!("{} does not answer", self.session.url))?;
        self.gone = answer.status() == StatusCode::UNAUTHORIZED;
        let answer = whole(self.checked(answer).await?, LONG).await?;
        serde_json::from_slice(&answer).context("the server's answer cannot be read")
    }

    pub async fn put(&mut self, path: &str, body: &Value) -> Result<Value> {
        self.call(Method::PUT, path, Some(body)).await
    }

    pub async fn delete(&mut self, path: &str) -> Result<Value> {
        self.call(Method::DELETE, path, None).await
    }

    /// What the instance answered, or why it refused.
    pub async fn checked(&self, answer: Response) -> Result<Response> {
        checked(self.store.program(), answer).await
    }

    /// Follows the events of a request from `after`, and gives each one to `each`, until it says to stop.
    /// A connection that breaks is opened again from the last event.
    pub async fn follow(
        &mut self,
        path: &str,
        after: &mut Option<String>,
        mut each: impl FnMut(&str, &Value) -> bool,
    ) -> Result<()> {
        let mut pause = Duration::from_millis(500);
        loop {
            let mut request = self.request(Method::GET, path).await?;
            if let Some(last) = after.as_deref() {
                request = request.header("last-event-id", last);
            }
            match request.header("accept", "text/event-stream").send().await {
                Ok(answer) if answer.status().is_client_error() => {
                    self.gone = answer.status() == StatusCode::UNAUTHORIZED;
                    if self.gone && self.renewed() {
                        continue;
                    }
                    self.checked(answer).await?;
                }
                Ok(answer) if answer.status().is_success() => {
                    let mut events = Events::default();
                    let mut body = answer.bytes_stream();
                    while let Some(Ok(piece)) = body.next().await {
                        pause = Duration::from_millis(500);
                        if events.too_long(piece.len()) {
                            break;
                        }
                        for event in events.feed(&piece) {
                            if event.id.is_some() {
                                after.clone_from(&event.id);
                            }
                            let data = serde_json::from_str(&event.data).unwrap_or(Value::Null);
                            if each(&event.name, &data) {
                                return Ok(());
                            }
                        }
                    }
                }
                _ => {}
            }
            tokio::time::sleep(pause).await;
            pause = (pause * 2).min(Duration::from_secs(15));
        }
    }
}

/// A refusal that is not one of the instance's own: a body it cannot read says what is wrong with it,
/// in plain text. The page of a proxy says nothing useful here.
fn said(status: StatusCode, body: &str) -> String {
    match short(body, 300) {
        why if why.is_empty() || why.starts_with(['<', '{', '[']) => format!("the server answered {status}"),
        why => format!("the server answered {status}: {why}"),
    }
}

fn signed_out(program: &Program) -> String {
    format!("this computer was signed out: {}", program.pair_again)
}

async fn checked(program: &Program, answer: Response) -> Result<Response> {
    let status = answer.status();
    if status.is_success() {
        return Ok(answer);
    }
    let html = answer
        .headers()
        .get("content-type")
        .is_some_and(|t| t.as_bytes().starts_with(b"text/html"));
    let body = whole(answer, SHORT).await.unwrap_or_default();
    let body = String::from_utf8_lossy(&body);
    let problem: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
    let text = |v: &Value| v.as_str().unwrap_or_default().to_owned();
    if status == StatusCode::UNAUTHORIZED && text(&problem["code"]) == "unauthorized" {
        return Err(anyhow!(signed_out(program)));
    }
    Err(Refused {
        status: status.as_u16(),
        fields: problem["fields"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|f| (text(&f["field"]), text(&f["code"])))
            .collect(),
        blocked: serde_json::from_value(problem["blocked"].clone()).ok(),
        title: problem["title"]
            .as_str()
            .map_or_else(|| said(status, if html { "" } else { &body }), str::to_owned),
    }
    .into())
}

/// The longest answer that is kept in memory, and the longest one of a few words.
const LONG: usize = 64 * 1024 * 1024;
pub(crate) const SHORT: usize = 1024 * 1024;
/// The longest event: an order that writes the largest file.
const EVENT: usize = 16 * 1024 * 1024;

/// A whole answer: a server that never ends does not fill the memory of this computer.
pub async fn whole(mut answer: Response, most: usize) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    while let Some(piece) = answer.chunk().await? {
        if bytes.len() + piece.len() > most {
            bail!("the server's answer is too long");
        }
        bytes.extend_from_slice(&piece);
    }
    Ok(bytes)
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Event {
    pub name: String,
    pub data: String,
    pub id: Option<String>,
}

/// `text/event-stream`, piece by piece as it comes.
#[derive(Default)]
struct Events {
    line: Vec<u8>,
    event: Event,
}

impl Events {
    /// With `more`, it is not an event any more.
    fn too_long(&self, more: usize) -> bool {
        self.line.len() + self.event.data.len() + more > EVENT
    }

    fn feed(&mut self, piece: &[u8]) -> Vec<Event> {
        let mut out = Vec::new();
        for &byte in piece {
            if byte != b'\n' {
                self.line.push(byte);
                continue;
            }
            let line = String::from_utf8_lossy(&std::mem::take(&mut self.line)).into_owned();
            let line = line.trim_end_matches('\r');
            if line.is_empty() {
                let event = std::mem::take(&mut self.event);
                if !event.data.is_empty() {
                    out.push(event);
                }
                continue;
            }
            let (field, value) = line.split_once(':').unwrap_or((line, ""));
            let value = value.strip_prefix(' ').unwrap_or(value);
            match field {
                "event" => value.clone_into(&mut self.event.name),
                "id" => self.event.id = Some(value.to_owned()),
                "data" => {
                    if !self.event.data.is_empty() {
                        self.event.data.push('\n');
                    }
                    self.event.data.push_str(value);
                }
                _ => {}
            }
        }
        out
    }
}

/// One part of an address or of a query, written so that it stays one.
pub fn part(text: &str) -> String {
    url::form_urlencoded::byte_serialize(text.as_bytes())
        .collect::<String>()
        .replace('+', "%20")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn events_are_read_however_they_are_cut() {
        let text = ": hello\nid: 7\nevent: message.delta\r\ndata: {\"text\":\r\ndata: \"é\"}\n\nevent: empty\n\ndata: x\n\n";
        for size in [1, 5, 500] {
            let mut events = Events::default();
            let read: Vec<Event> = text
                .as_bytes()
                .chunks(size)
                .flat_map(|c| events.feed(c))
                .collect();
            assert_eq!(read.len(), 2, "{size}");
            assert_eq!(
                (read[0].name.as_str(), read[0].id.as_deref()),
                ("message.delta", Some("7"))
            );
            assert_eq!(read[0].data, "{\"text\":\n\"é\"}");
            assert_eq!(read[1].data, "x");
        }
    }

    #[test]
    fn a_refusal_in_plain_text_says_why() {
        let status = StatusCode::UNPROCESSABLE_ENTITY;
        assert_eq!(
            said(status, "missing field `values`\n at line 1"),
            "the server answered 422 Unprocessable Entity: missing field `values` at line 1"
        );
        for nothing in ["", " \n", "<html><body>Bad gateway</body></html>"] {
            assert_eq!(
                said(status, nothing),
                "the server answered 422 Unprocessable Entity"
            );
        }
    }

    #[test]
    fn a_part_of_an_address_stays_one() {
        assert_eq!(part("a/b c&d?é"), "a%2Fb%20c%26d%3F%C3%A9");
    }
}
