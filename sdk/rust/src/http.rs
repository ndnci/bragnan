//! HTTPS requests to the hosts in the manifest's `network` permission. Redirects are not followed;
//! private and local addresses are refused.
//!
//! Secrets the user gave the app are never visible to it: write [`secret`] where the value goes in
//! a header, and the host fills it in.

use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Value, json};

use crate::{HostError, host};

pub struct Request {
    method: &'static str,
    url: String,
    headers: Vec<(String, String)>,
    body: Option<String>,
}

pub fn get(url: impl Into<String>) -> Request {
    Request::new("GET", url)
}

pub fn post(url: impl Into<String>) -> Request {
    Request::new("POST", url)
}

pub fn put(url: impl Into<String>) -> Request {
    Request::new("PUT", url)
}

pub fn delete(url: impl Into<String>) -> Request {
    Request::new("DELETE", url)
}

/// A placeholder for a secret declared in the manifest, e.g.
/// `.header("authorization", format!("Bearer {}", secret("token")))`.
pub fn secret(name: &str) -> String {
    format!("{{{{secret.{name}}}}}")
}

/// Percent-encodes a query parameter value.
pub fn encode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for b in value.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

impl Request {
    fn new(method: &'static str, url: impl Into<String>) -> Self {
        Self {
            method,
            url: url.into(),
            headers: Vec::new(),
            body: None,
        }
    }

    pub fn header(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.headers.push((name.into(), value.into()));
        self
    }

    pub fn body(mut self, text: impl Into<String>) -> Self {
        self.body = Some(text.into());
        self
    }

    pub fn json(self, value: &impl Serialize) -> Self {
        let body = serde_json::to_string(value).unwrap_or_default();
        self.header("content-type", "application/json").body(body)
    }

    pub fn send(self) -> Result<Response, HostError> {
        let mut req = json!({"op": "http", "method": self.method, "url": self.url, "headers": self.headers});
        if let Some(b) = self.body {
            req["body"] = Value::String(b);
        }
        let v = host(&req)?;
        Ok(Response {
            status: v.get("status").and_then(Value::as_u64).unwrap_or(0) as u16,
            headers: serde_json::from_value(v.get("headers").cloned().unwrap_or_default())
                .unwrap_or_default(),
            body: v
                .get("body")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
        })
    }
}

#[derive(Debug, Clone)]
pub struct Response {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    /// The body as text (binary bodies are not decoded by this helper).
    pub body: String,
}

impl Response {
    pub fn ok(&self) -> bool {
        (200..300).contains(&self.status)
    }

    /// Decodes a JSON body; fails on non-2xx statuses.
    pub fn json<T: DeserializeOwned>(&self) -> Result<T, HostError> {
        if !self.ok() {
            return Err(HostError(format!("the service answered {}", self.status)));
        }
        serde_json::from_str(&self.body).map_err(|_| HostError("the service did not answer JSON".into()))
    }
}
