//! HTTP plumbing shared by the adapters: SSE streaming with a stateful decoder, JSON and binary
//! requests. Every client comes from [`bragnan_net::client_for`] (egress guard, pinned addresses).

use std::time::Duration;

use bragnan_net::reqwest::{self, header};
use futures_util::StreamExt;
use serde_json::Value;
use zeroize::Zeroizing;

use crate::sse::SseParser;
use crate::{ChatEvent, ChatStream, Endpoint, ErrorKind, ProviderError, network_error};

/// Short timeout for non-streaming calls (model lists, embeddings).
pub(crate) const SHORT_TIMEOUT: Duration = Duration::from_secs(60);

/// Turns SSE messages into chat events. Stateful so streamed tool-call fragments can be assembled.
pub(crate) trait Decoder: Send {
    fn feed(&mut self, event: Option<&str>, data: &str) -> Result<Vec<ChatEvent>, ProviderError>;

    /// Called when the stream ends; returns anything still buffered (e.g. unterminated tool calls).
    fn finish(&mut self) -> Vec<ChatEvent> {
        Vec::new()
    }

    /// When the stream ended, why it is not a complete answer (an API that marks completion).
    fn incomplete(&self) -> Option<ProviderError> {
        None
    }
}

fn key_str(key: &Option<Zeroizing<String>>) -> Option<&str> {
    key.as_deref().map(String::as_str)
}

async fn error_from(res: reqwest::Response, key: &Option<Zeroizing<String>>) -> ProviderError {
    let status = res.status().as_u16();
    let retry_after = retry_after(res.headers(), time::OffsetDateTime::now_utc());
    let text = res.text().await.unwrap_or_default();
    ProviderError {
        retry_after,
        ..ProviderError::from_status(status, &text, key_str(key))
    }
}

/// The wait a provider asks for: `retry-after-ms` (OpenAI and others), else `Retry-After`, in
/// seconds or as a date.
fn retry_after(headers: &header::HeaderMap, now: time::OffsetDateTime) -> Option<Duration> {
    let text = |name: &str| headers.get(name)?.to_str().ok().map(str::trim);
    let amount = |s: &str| s.parse::<f64>().ok().filter(|n| n.is_finite() && *n >= 0.0);
    // A wait nobody would make (or a number out of range) is capped at a day.
    let wait = |seconds: f64| Duration::from_secs_f64(seconds.min(86_400.0));
    if let Some(ms) = text("retry-after-ms").and_then(amount) {
        return Some(wait(ms / 1000.0));
    }
    let value = text("retry-after")?;
    if let Some(seconds) = amount(value) {
        return Some(wait(seconds));
    }
    let date = time::OffsetDateTime::parse(value, &time::format_description::well_known::Rfc2822).ok()?;
    Some(wait((date - now).as_seconds_f64().max(0.0)))
}

/// POSTs `body` and streams the SSE answer through `decoder`. Always ends with exactly one `Done`.
pub(crate) async fn stream_sse(
    endpoint: &Endpoint,
    url: bragnan_net::Url,
    headers: header::HeaderMap,
    body: Value,
    key: Option<Zeroizing<String>>,
    mut decoder: Box<dyn Decoder>,
) -> Result<ChatStream, ProviderError> {
    let client = bragnan_net::client_for(&url, endpoint.policy, crate::REQUEST_TIMEOUT).await?;
    let res = client
        .post(url)
        .headers(headers)
        .header(header::ACCEPT, "text/event-stream")
        .json(&body)
        .send()
        .await
        .map_err(|e| network_error(&e))?;
    if !res.status().is_success() {
        return Err(error_from(res, &key).await);
    }
    let mut bytes = res.bytes_stream();
    Ok(Box::pin(async_stream::stream! {
        let mut parser = SseParser::default();
        let mut done: Option<ChatEvent> = None;
        while let Some(chunk) = bytes.next().await {
            let chunk = match chunk {
                Ok(c) => c,
                Err(e) => { yield Err(network_error(&e)); return; }
            };
            let Ok(messages) = parser.push(&chunk) else {
                yield Err(ProviderError::new(ErrorKind::Protocol, "streaming line too long"));
                return;
            };
            for (event, data) in messages {
                match decoder.feed(event.as_deref(), &data) {
                    // `Done` is held back so buffered tool calls and late usage come before it.
                    Ok(events) => for e in events {
                        if matches!(e, ChatEvent::Done { .. }) { done = Some(e); } else { yield Ok(e); }
                    },
                    Err(e) => { yield Err(e); return; }
                }
            }
        }
        for e in decoder.finish() {
            yield Ok(e);
        }
        if let Some(e) = decoder.incomplete() {
            yield Err(e);
            return;
        }
        yield Ok(done.unwrap_or(ChatEvent::Done { finish_reason: None }));
    }))
}

/// Sends a prepared request and parses a JSON answer.
pub(crate) async fn send_json(
    req: reqwest::RequestBuilder,
    key: &Option<Zeroizing<String>>,
) -> Result<Value, ProviderError> {
    let res = req.send().await.map_err(|e| network_error(&e))?;
    if !res.status().is_success() {
        return Err(error_from(res, key).await);
    }
    let text = res.text().await.map_err(|e| network_error(&e))?;
    serde_json::from_str(&text)
        .map_err(|_| ProviderError::new(ErrorKind::Protocol, "unexpected answer from the provider"))
}

pub(crate) async fn get_json(
    endpoint: &Endpoint,
    path: &str,
    headers: header::HeaderMap,
    key: &Option<Zeroizing<String>>,
) -> Result<Value, ProviderError> {
    let url = endpoint.join(path)?;
    let client = bragnan_net::client_for(&url, endpoint.policy, SHORT_TIMEOUT).await?;
    send_json(client.get(url).headers(headers), key).await
}

pub(crate) async fn post_json(
    endpoint: &Endpoint,
    path: &str,
    headers: header::HeaderMap,
    body: &Value,
    key: &Option<Zeroizing<String>>,
    timeout: Duration,
) -> Result<Value, ProviderError> {
    let url = endpoint.join(path)?;
    let client = bragnan_net::client_for(&url, endpoint.policy, timeout).await?;
    send_json(client.post(url).headers(headers).json(body), key).await
}

/// POSTs JSON and returns the binary body with its content type (speech synthesis).
pub(crate) async fn post_for_bytes(
    endpoint: &Endpoint,
    path: &str,
    headers: header::HeaderMap,
    body: &Value,
    key: &Option<Zeroizing<String>>,
    max_bytes: usize,
) -> Result<(String, Vec<u8>), ProviderError> {
    let url = endpoint.join(path)?;
    let client = bragnan_net::client_for(&url, endpoint.policy, crate::REQUEST_TIMEOUT).await?;
    let req = client.post(url).headers(headers).json(body);
    let (_, mime, out) = send_for_bytes(req, key, max_bytes).await?;
    Ok((mime, out))
}

/// Sends a prepared request and returns its status, the type of its body and the body.
pub(crate) async fn send_for_bytes(
    req: reqwest::RequestBuilder,
    key: &Option<Zeroizing<String>>,
    max_bytes: usize,
) -> Result<(u16, String, Vec<u8>), ProviderError> {
    let res = req.send().await.map_err(|e| network_error(&e))?;
    let status = res.status().as_u16();
    if !res.status().is_success() {
        return Err(error_from(res, key).await);
    }
    let mime = res
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("application/octet-stream")
        .split(';')
        .next()
        .unwrap_or("application/octet-stream")
        .trim()
        .to_string();
    let mut out = Vec::new();
    let mut stream = res.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|e| network_error(&e))?;
        if out.len() + chunk.len() > max_bytes {
            return Err(ProviderError::new(ErrorKind::Protocol, "the answer is too large"));
        }
        out.extend_from_slice(&chunk);
    }
    Ok((status, mime, out))
}

/// Extension for an audio MIME type (multipart file names need one).
pub(crate) fn audio_extension(mime: &str) -> &'static str {
    match mime {
        "audio/webm" | "video/webm" => "webm",
        "audio/ogg" | "audio/opus" => "ogg",
        "audio/wav" | "audio/x-wav" | "audio/wave" => "wav",
        "audio/mpeg" | "audio/mp3" => "mp3",
        "audio/mp4" | "audio/m4a" | "audio/x-m4a" => "m4a",
        "audio/flac" => "flac",
        _ => "bin",
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn the_wait_a_provider_asks_for_is_read_in_its_three_forms() {
        let now = time::macros::datetime!(2026-10-21 07:27:30 UTC);
        let asked = |pairs: &[(&'static str, &str)]| {
            let mut headers = header::HeaderMap::new();
            for (name, value) in pairs {
                headers.insert(*name, value.parse().unwrap());
            }
            retry_after(&headers, now)
        };
        let seconds = |s: f64| Some(Duration::from_secs_f64(s));
        assert_eq!(asked(&[("retry-after", "7")]), seconds(7.0));
        assert_eq!(
            asked(&[("retry-after", "7"), ("retry-after-ms", "250")]),
            seconds(0.25)
        );
        assert_eq!(
            asked(&[("retry-after", "Wed, 21 Oct 2026 07:28:00 GMT")]),
            seconds(30.0)
        );
        // A date gone by is no wait, a huge number is a day, and anything else is not a wait.
        assert_eq!(
            asked(&[("retry-after", "Wed, 21 Oct 2026 07:20:00 GMT")]),
            seconds(0.0)
        );
        assert_eq!(asked(&[("retry-after", "1e300")]), seconds(86_400.0));
        assert_eq!(asked(&[("retry-after", "soon")]), None);
        assert_eq!(asked(&[("retry-after", "-3")]), None);
        assert_eq!(asked(&[]), None);
    }
}
