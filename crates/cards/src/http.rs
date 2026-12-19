//! Requests to an issuer through the egress guard: its own address only, HTTPS unless a test's
//! stand-in, no redirects, answers size-limited, credentials never logged.

use std::sync::Arc;
use std::time::Duration;

use bragnan_net::reqwest::Method;
use bragnan_net::{NetError, Policy, Url};
use futures_util::StreamExt;
use serde_json::Value;
use zeroize::Zeroizing;

use crate::{Failure, Settings};

const TIMEOUT: Duration = Duration::from_secs(30);
/// Largest answer read: a card or a short list.
const MAX_BODY: usize = 1024 * 1024;

/// An issuer's API: its base address and what may be reached.
#[derive(Clone, Debug)]
pub(crate) struct Ctx {
    pub base: String,
    private_origins: Arc<Vec<String>>,
}

/// What a request carries besides its method and path.
#[derive(Default)]
pub(crate) struct Request<'a> {
    /// Header names in lower case. Values that hold credentials are wiped by their owner.
    pub headers: Vec<(&'static str, &'a str)>,
    /// The body and its content type.
    pub body: Option<(&'static str, Zeroizing<Vec<u8>>)>,
}

impl<'a> Request<'a> {
    pub fn header(mut self, name: &'static str, value: &'a str) -> Self {
        self.headers.push((name, value));
        self
    }

    pub fn json(mut self, body: &Value) -> Self {
        self.body = Some(("application/json", Zeroizing::new(body.to_string().into_bytes())));
        self
    }

    pub fn form(mut self, pairs: &[(&str, &str)]) -> Self {
        let mut form = url::form_urlencoded::Serializer::new(String::new());
        for (k, v) in pairs {
            form.append_pair(k, v);
        }
        let encoded = Zeroizing::new(form.finish());
        self.body = Some((
            "application/x-www-form-urlencoded",
            Zeroizing::new(encoded.as_bytes().to_vec()),
        ));
        self
    }

    /// The raw body bytes (bunq signs them).
    pub fn raw(mut self, content_type: &'static str, bytes: Vec<u8>) -> Self {
        self.body = Some((content_type, Zeroizing::new(bytes)));
        self
    }
}

/// An answer: its status, the headers a connector reads, and its body as JSON (`Null` when empty
/// or not JSON). `raw` is kept for the issuers that sign their answers.
pub(crate) struct Reply {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Value,
    pub raw: Zeroizing<Vec<u8>>,
}

impl Reply {
    pub fn ok(&self) -> bool {
        (200..300).contains(&self.status)
    }

    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }

    /// The common statuses as failures; `message` says what the issuer's refusal was.
    pub fn checked(self, message: fn(&Value) -> Option<String>) -> Result<Value, Failure> {
        match self.status {
            200..=299 => Ok(self.body),
            401 => Err(Failure::Unauthorized),
            403 => Err(Failure::Forbidden),
            404 => Err(Failure::NotFound),
            429 => Err(Failure::RateLimited),
            400 | 402 | 409 | 412 | 422 => Err(Failure::Rejected(short(
                message(&self.body).as_deref().unwrap_or("refused"),
            ))),
            _ => Err(Failure::Unreachable),
        }
    }
}

/// An issuer's words, short and on one line, for the person.
pub(crate) fn short(s: &str) -> String {
    s.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(200)
        .collect()
}

impl Ctx {
    pub fn new(settings: &Settings, base: String) -> Ctx {
        Ctx {
            base: base.trim_end_matches('/').to_owned(),
            private_origins: settings.private_origins.clone(),
        }
    }

    fn checked(&self, raw: &str) -> Result<(Url, Policy), Failure> {
        let url = bragnan_net::validate_url(raw).map_err(|_| Failure::NotAllowed)?;
        let origin = url.origin().ascii_serialization();
        let policy = if self.private_origins.contains(&origin) {
            Policy::AllowPrivate
        } else {
            Policy::PublicOnly
        };
        if policy == Policy::PublicOnly && url.scheme() != "https" {
            return Err(Failure::NotAllowed);
        }
        Ok((url, policy))
    }

    /// A request to `{base}{path}`; `path` starts with `/`.
    pub async fn send(&self, method: Method, path: &str, req: Request<'_>) -> Result<Reply, Failure> {
        self.send_to(method, &format!("{}{path}", self.base), req).await
    }

    /// A request to a full address (a sign-in host next to the API).
    pub async fn send_to(&self, method: Method, raw: &str, req: Request<'_>) -> Result<Reply, Failure> {
        let (url, policy) = self.checked(raw)?;
        let client = bragnan_net::client_for(&url, policy, TIMEOUT)
            .await
            .map_err(|e| match e {
                NetError::Unresolvable | NetError::Client => Failure::Unreachable,
                _ => Failure::NotAllowed,
            })?;
        let mut b = client.request(method, url).header("accept", "application/json");
        for (k, v) in &req.headers {
            b = b.header(*k, *v);
        }
        if let Some((content_type, bytes)) = &req.body {
            b = b.header("content-type", *content_type).body(bytes.to_vec());
        }
        let res = b.send().await.map_err(|_| Failure::Unreachable)?;
        let status = res.status().as_u16();
        let headers = res
            .headers()
            .iter()
            .filter_map(|(k, v)| v.to_str().ok().map(|v| (k.as_str().to_owned(), v.to_owned())))
            .collect();
        if res.content_length().is_some_and(|n| n as usize > MAX_BODY) {
            return Err(Failure::InvalidResponse);
        }
        let mut buf = Zeroizing::new(Vec::new());
        let mut stream = res.bytes_stream();
        while let Some(chunk) = stream.next().await {
            let chunk = chunk.map_err(|_| Failure::Unreachable)?;
            if buf.len() + chunk.len() > MAX_BODY {
                return Err(Failure::InvalidResponse);
            }
            buf.extend_from_slice(&chunk);
        }
        let body = if buf.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&buf).unwrap_or(Value::Null)
        };
        Ok(Reply {
            status,
            headers,
            body,
            raw: buf,
        })
    }
}

pub(crate) fn get() -> Method {
    Method::GET
}

pub(crate) fn post() -> Method {
    Method::POST
}

pub(crate) fn put() -> Method {
    Method::PUT
}

pub(crate) fn delete() -> Method {
    Method::DELETE
}

pub(crate) fn patch() -> Method {
    Method::PATCH
}

/// A string field, or a number written as one.
pub(crate) fn text(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

/// A month (1-12) from a string or a number.
pub(crate) fn month(v: &Value) -> Option<u8> {
    text(v)?
        .trim()
        .parse::<u8>()
        .ok()
        .filter(|m| (1..=12).contains(m))
}

/// A four-digit year (two digits are read as 20xx) from a string or a number.
pub(crate) fn year(v: &Value) -> Option<u16> {
    let y = text(v)?.trim().parse::<u16>().ok()?;
    match y {
        0..=99 => Some(2000 + y),
        2000..=2199 => Some(y),
        _ => None,
    }
}

/// Wipes every string of a JSON value (an answer that held a card number).
pub(crate) fn wipe(v: &mut Value) {
    use zeroize::Zeroize;
    match v {
        Value::String(s) => s.zeroize(),
        Value::Array(a) => a.iter_mut().for_each(wipe),
        Value::Object(m) => m.values_mut().for_each(wipe),
        _ => {}
    }
}

/// A digit string of a card number's length, as the issuer gave it (spaces dropped).
pub(crate) fn card_number(v: &Value) -> Option<Zeroizing<String>> {
    let s = v.as_str()?;
    let digits: Zeroizing<String> = Zeroizing::new(s.chars().filter(char::is_ascii_digit).collect());
    (12..=19).contains(&digits.len()).then_some(digits)
}

/// A card code: three or four digits.
pub(crate) fn cvc(v: &Value) -> Option<Zeroizing<String>> {
    let s = Zeroizing::new(text(v)?);
    let ok = (3..=4).contains(&s.len()) && s.chars().all(|c| c.is_ascii_digit());
    ok.then(|| Zeroizing::new(s.to_string()))
}

/// An id put in a path: the characters issuers use for ids only.
pub(crate) fn segment(id: &str) -> Result<&str, Failure> {
    let ok = !id.is_empty()
        && id.len() <= 100
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    ok.then_some(id).ok_or(Failure::NotFound)
}
