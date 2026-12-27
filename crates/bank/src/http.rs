//! Requests to the services of banks, through the egress guard: public HTTPS, or a stand-in of the tests. Redirects are never
//! followed.

use std::time::Duration;

use bragnan_net::reqwest::{Method, RequestBuilder};
use bragnan_net::{NetError, Policy};
use futures_util::StreamExt;

use crate::{Failure, Settings};

/// Some banks take their time to answer the first question.
const TIMEOUT: Duration = Duration::from_secs(90);
const LARGEST: usize = 20 * 1024 * 1024;

pub(crate) struct Response {
    pub status: u16,
    pub body: Vec<u8>,
}

impl Response {
    pub fn ok(&self) -> bool {
        (200..300).contains(&self.status)
    }

    pub fn json(&self) -> Result<serde_json::Value, Failure> {
        serde_json::from_slice(&self.body).map_err(|_| Failure::Protocol)
    }
}

pub(crate) async fn send(
    settings: &Settings,
    method: Method,
    url: &str,
    with: impl FnOnce(RequestBuilder) -> RequestBuilder,
) -> Result<Response, Failure> {
    let url = bragnan_net::validate_url(url).map_err(|_| Failure::NotAllowed)?;
    let policy = if settings
        .private_origins
        .contains(&url.origin().ascii_serialization())
    {
        Policy::AllowPrivate
    } else if url.scheme() == "https" {
        Policy::PublicOnly
    } else {
        return Err(Failure::NotAllowed);
    };
    let client = bragnan_net::client_for(&url, policy, TIMEOUT)
        .await
        .map_err(|e| match e {
            NetError::Unresolvable | NetError::Client => Failure::Unreachable,
            _ => Failure::NotAllowed,
        })?;
    let res = with(client.request(method, url))
        .send()
        .await
        .map_err(|_| Failure::Unreachable)?;
    let status = res.status().as_u16();
    let mut body = Vec::new();
    let mut stream = res.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|_| Failure::Unreachable)?;
        if body.len() + chunk.len() > LARGEST {
            return Err(Failure::TooLarge);
        }
        body.extend_from_slice(&chunk);
    }
    Ok(Response { status, body })
}
