//! Requests to GitHub through the egress guard: its website and its API only, no redirects,
//! answers size-limited, credentials never logged.

use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use bragnan_net::reqwest::Method;
use bragnan_net::{NetError, Policy, Url};
use futures_util::StreamExt;
use serde_json::Value;
use zeroize::Zeroizing;

use crate::{API_VERSION, Failure, Settings};

const TIMEOUT: Duration = Duration::from_secs(30);
/// Largest answer read: a recursive tree can reach 7 MB.
const MAX_BODY: usize = 8 * 1024 * 1024;

pub(crate) enum Auth<'a> {
    None,
    Bearer(&'a str),
    /// The app's client id and secret (token revocation).
    Basic(&'a str, &'a str),
}

pub(crate) struct Reply {
    pub status: u16,
    pub body: Value,
}

impl Reply {
    pub fn ok(&self) -> bool {
        (200..300).contains(&self.status)
    }

    /// The reply as a result: GitHub's statuses mapped to stable failures.
    pub fn checked(self) -> Result<Value, Failure> {
        match self.status {
            200..=299 => Ok(self.body),
            401 => Err(Failure::NeedsReconnect),
            403 | 429 => Err(Failure::Forbidden),
            404 => Err(Failure::NotFound),
            409 | 422 => Err(Failure::Rejected(message(&self.body))),
            _ => Err(Failure::Unreachable),
        }
    }
}

/// GitHub's own words about a refusal, short, for the person (never a credential: GitHub's
/// validation messages name fields and values of the request).
pub(crate) fn message(body: &Value) -> String {
    let main = body["message"].as_str().unwrap_or("refused");
    let detail = body["errors"]
        .as_array()
        .and_then(|e| e.first())
        .and_then(|e| e["message"].as_str().or_else(|| e["code"].as_str()));
    let text = match detail {
        Some(d) => format!("{main} ({d})"),
        None => main.to_owned(),
    };
    text.chars().take(200).collect()
}

fn checked(settings: &Settings, raw: &str) -> Result<(Url, Policy), Failure> {
    let url = bragnan_net::validate_url(raw).map_err(|_| Failure::NotAllowed)?;
    let origin = url.origin().ascii_serialization();
    let policy = if settings.private_origins.contains(&origin) {
        Policy::AllowPrivate
    } else {
        Policy::PublicOnly
    };
    if policy == Policy::PublicOnly && url.scheme() != "https" {
        return Err(Failure::NotAllowed);
    }
    Ok((url, policy))
}

async fn send(
    settings: &Settings,
    method: Method,
    raw: &str,
    auth: Auth<'_>,
    body: Option<(&'static str, Vec<u8>)>,
) -> Result<Reply, Failure> {
    let (url, policy) = checked(settings, raw)?;
    let client = bragnan_net::client_for(&url, policy, TIMEOUT)
        .await
        .map_err(|e| match e {
            NetError::Unresolvable | NetError::Client => Failure::Unreachable,
            _ => Failure::NotAllowed,
        })?;
    let mut b = client
        .request(method, url)
        .header("accept", "application/vnd.github+json")
        .header("user-agent", "Bragnan")
        .header("x-github-api-version", API_VERSION);
    match auth {
        Auth::None => {}
        Auth::Bearer(t) => {
            let value = Zeroizing::new(format!("Bearer {t}"));
            b = b.header("authorization", value.as_str());
        }
        Auth::Basic(id, secret) => {
            let value = Zeroizing::new(format!(
                "Basic {}",
                STANDARD.encode(Zeroizing::new(format!("{id}:{secret}")).as_bytes())
            ));
            b = b.header("authorization", value.as_str());
        }
    }
    if let Some((content_type, bytes)) = body {
        b = b.header("content-type", content_type).body(bytes);
    }
    let res = b.send().await.map_err(|_| Failure::Unreachable)?;
    let status = res.status().as_u16();
    if res.content_length().is_some_and(|n| n as usize > MAX_BODY) {
        return Err(Failure::TooLarge);
    }
    let mut buf = Vec::new();
    let mut stream = res.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|_| Failure::Unreachable)?;
        if buf.len() + chunk.len() > MAX_BODY {
            return Err(Failure::TooLarge);
        }
        buf.extend_from_slice(&chunk);
    }
    let body = if buf.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&buf).unwrap_or(Value::Null)
    };
    Ok(Reply { status, body })
}

/// A request to the REST API; `path` starts with `/`.
pub(crate) async fn api(
    settings: &Settings,
    method: Method,
    path: &str,
    auth: Auth<'_>,
    body: Option<&Value>,
) -> Result<Reply, Failure> {
    let url = format!("{}{path}", settings.api_url);
    let body = body.map(|b| ("application/json", b.to_string().into_bytes()));
    send(settings, method, &url, auth, body).await
}

/// A form posted to the website (the OAuth token endpoint), answered in JSON.
pub(crate) async fn web_form(
    settings: &Settings,
    path: &str,
    params: &[(&str, &str)],
) -> Result<Reply, Failure> {
    let url = format!("{}{path}", settings.web_url);
    let body = Zeroizing::new({
        let mut form = url::form_urlencoded::Serializer::new(String::new());
        for (k, v) in params {
            form.append_pair(k, v);
        }
        form.finish()
    });
    // The token endpoint answers JSON when asked for it.
    let (url, policy) = checked(settings, &url)?;
    let client = bragnan_net::client_for(&url, policy, TIMEOUT)
        .await
        .map_err(|_| Failure::Unreachable)?;
    let res = client
        .request(Method::POST, url)
        .header("accept", "application/json")
        .header("user-agent", "Bragnan")
        .header("content-type", "application/x-www-form-urlencoded")
        .body(body.as_bytes().to_vec())
        .send()
        .await
        .map_err(|_| Failure::Unreachable)?;
    let status = res.status().as_u16();
    let bytes = res.bytes().await.map_err(|_| Failure::Unreachable)?;
    if bytes.len() > 64 * 1024 {
        return Err(Failure::TooLarge);
    }
    Ok(Reply {
        status,
        body: serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    })
}

pub(crate) fn get() -> Method {
    Method::GET
}

pub(crate) fn post() -> Method {
    Method::POST
}

pub(crate) fn patch() -> Method {
    Method::PATCH
}

pub(crate) fn put() -> Method {
    Method::PUT
}

pub(crate) fn delete() -> Method {
    Method::DELETE
}

/// A path segment or query value, percent-encoded.
pub(crate) fn enc(s: &str) -> String {
    url::form_urlencoded::byte_serialize(s.as_bytes())
        .collect::<String>()
        .replace('+', "%20")
}

/// A file path in a repository, each segment encoded, slashes kept.
pub(crate) fn enc_path(p: &str) -> String {
    p.split('/').map(enc).collect::<Vec<_>>().join("/")
}
