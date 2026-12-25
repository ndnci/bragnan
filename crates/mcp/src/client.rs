//! An MCP client over Streamable HTTP: JSON-RPC requests POSTed to one endpoint, answered with
//! JSON or with a server-sent event stream. Or over stdio: a program started in the code sandbox
//! for the session, which relays the messages (ADR-0027). Each use opens its own session (initialize, then the
//! requests, then a DELETE that ends it), so nothing is shared between people or runs.
//!
//! Servers are reached through the egress guard: public ones over HTTPS only, private ones when an
//! administrator listed their origin (`BRAGNAN_MCP_PRIVATE`). Redirects are never followed. Server
//! requests sent back on a stream (sampling, elicitation…) are not supported and are ignored.

use std::time::Duration;

use bragnan_core::error::{Error, ErrorKind};
use bragnan_net::{Policy, Url, reqwest};
use serde_json::{Value, json};
use zeroize::Zeroizing;

use crate::protocol::{notification, request, tool_info};
use crate::{MAX_TOOLS, PROTOCOL_VERSIONS, ToolInfo};

/// Largest response read from a server.
pub const MAX_BODY: usize = 4 * 1024 * 1024;
/// Checking a server (initialize and list its tools).
pub const CHECK_TIMEOUT: Duration = Duration::from_secs(20);
/// One tool call, from the first request to the result.
pub const CALL_TIMEOUT: Duration = Duration::from_secs(60);
/// Checking a program (stdio): starting it may first install it.
pub const STDIO_CHECK_TIMEOUT: Duration = Duration::from_secs(120);
const MAX_PAGES: usize = 20;

/// Why talking to a server failed. Codes are stable (`url` field errors in the API).
#[derive(Debug, Clone, PartialEq)]
pub enum Failure {
    Invalid,
    /// A private address the administrator did not allow, or HTTP to a public host.
    NotAllowed,
    Unreachable,
    /// 401 or 403: the token is missing, wrong or lacks a permission.
    Unauthorized,
    /// The answer was not MCP over Streamable HTTP.
    NotMcp,
    UnsupportedVersion,
    TooLarge,
    Timeout,
    /// The server answered the request with a JSON-RPC error.
    Rpc(String),
    /// A program (stdio) stopped; the end of its standard error, never shown to the model.
    Stopped(String),
    /// The instance has no code sandbox to start a program in.
    NoSandbox,
    /// The sandbox is busy.
    Busy,
}

impl Failure {
    pub fn code(&self) -> &'static str {
        match self {
            Failure::Invalid => "invalid",
            Failure::NotAllowed => "not_allowed",
            Failure::Unreachable => "unreachable",
            Failure::Unauthorized => "unauthorized",
            Failure::NotMcp => "not_mcp",
            Failure::UnsupportedVersion => "unsupported_version",
            Failure::TooLarge => "too_large",
            Failure::Timeout => "timeout",
            Failure::Rpc(_) => "refused",
            Failure::Stopped(_) => "stopped",
            Failure::NoSandbox => "no_sandbox",
            Failure::Busy => "busy",
        }
    }

    /// A field error on `url`, for forms.
    pub fn into_error(self) -> Error {
        Error::field("url", self.code())
    }

    /// Words for the agent and for Activity.
    pub fn message(&self) -> String {
        match self {
            Failure::Rpc(m) => format!("The MCP server refused: {m}"),
            Failure::Unauthorized => "The MCP server refused the token.".into(),
            Failure::Timeout => "The MCP server did not answer in time.".into(),
            Failure::NotAllowed => "This MCP server's address is not allowed.".into(),
            Failure::Stopped(_) => "The MCP server's program stopped.".into(),
            Failure::NoSandbox => "MCP servers that run as a program need the code sandbox.".into(),
            Failure::Busy => "The code sandbox is busy. Try again in a moment.".into(),
            other => format!("The MCP server could not be used ({}).", other.code()),
        }
    }
}

impl From<Failure> for Error {
    fn from(f: Failure) -> Self {
        Error::new(ErrorKind::Unavailable, f.message())
    }
}

/// Where a server is and how to sign in to it.
pub struct Target<'a> {
    pub url: &'a str,
    pub token: Option<&'a str>,
    /// Origins (`scheme://host:port`) an administrator allowed on private networks.
    pub private_origins: &'a [String],
}

/// A program to start in the code sandbox (ADR-0027).
pub struct StdioTarget<'a> {
    /// `None` when the instance has no sandbox.
    pub sandbox: Option<&'a bragnan_sandbox::client::SandboxClient>,
    pub command: &'a [String],
    pub env: std::collections::BTreeMap<String, String>,
    /// Reach the network through the sandbox's egress proxy.
    pub network: bool,
    /// With `network`, the sites the instance allows (ADR-0045); `None`: the sandbox's own list.
    pub allow: Option<Vec<String>>,
}

/// What the server said about itself.
#[derive(Debug, Clone, PartialEq)]
pub struct ServerInfo {
    pub name: String,
    pub version: String,
    pub protocol_version: String,
}

/// The endpoint, checked, and the egress policy that applies to it. Query strings are refused: a
/// token belongs in the token field, never in a URL.
pub fn endpoint(raw: &str, private_origins: &[String]) -> Result<(Url, Policy), Failure> {
    let url = bragnan_net::validate_url(raw).map_err(|_| Failure::Invalid)?;
    if url.query().is_some() || url.fragment().is_some() {
        return Err(Failure::Invalid);
    }
    let origin = url.origin().ascii_serialization();
    let policy = if private_origins.contains(&origin) {
        Policy::AllowPrivate
    } else {
        Policy::PublicOnly
    };
    Ok((url, policy))
}

fn net_failure(e: bragnan_net::NetError) -> Failure {
    match e {
        bragnan_net::NetError::Forbidden | bragnan_net::NetError::HttpsRequired => Failure::NotAllowed,
        bragnan_net::NetError::Unresolvable | bragnan_net::NetError::Client => Failure::Unreachable,
        _ => Failure::Invalid,
    }
}

fn send_failure(e: &reqwest::Error) -> Failure {
    if e.is_timeout() {
        Failure::Timeout
    } else {
        Failure::Unreachable
    }
}

/// How messages travel: Streamable HTTP, or the standard streams of a program in the sandbox.
enum Wire {
    Http(Http),
    /// `None` once closed.
    Stdio(Option<bragnan_sandbox::client::SandboxSession>),
}

struct Http {
    client: reqwest::Client,
    url: Url,
    token: Option<Zeroizing<String>>,
    session_id: Option<String>,
    protocol: Option<String>,
}

impl Http {
    async fn post(&mut self, body: Value, expect: Option<u64>) -> Result<Option<Value>, Failure> {
        let mut req = self
            .client
            .post(self.url.clone())
            .header(reqwest::header::ACCEPT, "application/json, text/event-stream")
            .json(&body);
        if let Some(t) = &self.token {
            req = req.bearer_auth(t.as_str());
        }
        if let Some(id) = &self.session_id {
            req = req.header("mcp-session-id", id);
        }
        if let Some(p) = &self.protocol {
            req = req.header("mcp-protocol-version", p);
        }
        let mut res = req.send().await.map_err(|e| send_failure(&e))?;
        match res.status().as_u16() {
            401 | 403 => return Err(Failure::Unauthorized),
            200..=299 => {}
            _ => return Err(Failure::NotMcp),
        }
        if self.session_id.is_none()
            && let Some(id) = res.headers().get("mcp-session-id").and_then(|v| v.to_str().ok())
            && (1..=200).contains(&id.len())
            && id.bytes().all(|b| (0x21..=0x7e).contains(&b))
        {
            self.session_id = Some(id.to_owned());
        }
        let Some(expect) = expect else {
            return Ok(None);
        };
        let stream = res
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.starts_with("text/event-stream"));
        let mut buf: Vec<u8> = Vec::new();
        let mut events = SseEvents::default();
        loop {
            let chunk = match res.chunk().await {
                Ok(Some(c)) => c,
                Ok(None) => break,
                Err(e) => return Err(send_failure(&e)),
            };
            if buf.len() + chunk.len() > MAX_BODY {
                return Err(Failure::TooLarge);
            }
            if stream {
                for data in events.push(&chunk) {
                    if let Some(reply) = answer_to(&data, expect) {
                        return Ok(Some(reply));
                    }
                }
                buf.extend_from_slice(&chunk);
            } else {
                buf.extend_from_slice(&chunk);
            }
        }
        if stream {
            return Err(Failure::NotMcp);
        }
        let v: Value = serde_json::from_slice(&buf).map_err(|_| Failure::NotMcp)?;
        answer_to(&v.to_string(), expect).map(Some).ok_or(Failure::NotMcp)
    }
}

/// One open session with a server.
pub struct Session {
    wire: Wire,
    timeout: Duration,
    next_id: u64,
    pub info: ServerInfo,
}

impl Session {
    /// Connects over Streamable HTTP and initializes; the server must speak one of
    /// [`PROTOCOL_VERSIONS`].
    pub async fn open(t: Target<'_>, timeout: Duration) -> Result<Self, Failure> {
        let (url, policy) = endpoint(t.url, t.private_origins)?;
        let client = bragnan_net::client_for(&url, policy, timeout)
            .await
            .map_err(net_failure)?;
        let wire = Wire::Http(Http {
            client,
            url,
            token: t.token.map(|t| Zeroizing::new(t.to_owned())),
            session_id: None,
            protocol: None,
        });
        Self::start(wire, timeout).await
    }

    /// Starts the program in the code sandbox and initializes it.
    pub async fn open_stdio(t: StdioTarget<'_>, timeout: Duration) -> Result<Self, Failure> {
        let sandbox = t.sandbox.ok_or(Failure::NoSandbox)?;
        // Network for programs follows the same switch as code runs with internet access.
        if t.network && !sandbox.internet() {
            return Err(Failure::NotAllowed);
        }
        let req = bragnan_sandbox::session::SessionRequest {
            command: t.command.to_vec(),
            env: t.env,
            network: t.network,
            allow: t.allow,
            out: None,
            browser: false,
            engine: None,
            own: None,
        };
        let session = sandbox
            .open_session(&req)
            .await
            .map_err(|e| sandbox_failure(&e))?;
        // A program's standard error may echo what it was given: it is never logged.
        Self::start(Wire::Stdio(Some(session)), timeout).await
    }

    async fn start(wire: Wire, timeout: Duration) -> Result<Self, Failure> {
        let mut s = Session {
            wire,
            timeout,
            next_id: 1,
            info: ServerInfo {
                name: String::new(),
                version: String::new(),
                protocol_version: String::new(),
            },
        };
        let init = match s
            .request(
                "initialize",
                json!({
                    "protocolVersion": PROTOCOL_VERSIONS[0],
                    "capabilities": {},
                    "clientInfo": { "name": "Bragnan", "version": env!("CARGO_PKG_VERSION") }
                }),
            )
            .await
        {
            Ok(init) => init,
            Err(f) => {
                s.close().await;
                return Err(f);
            }
        };
        let version = init["protocolVersion"].as_str().unwrap_or_default().to_owned();
        let refused = if !PROTOCOL_VERSIONS.contains(&version.as_str()) {
            Some(Failure::UnsupportedVersion)
        } else if init["capabilities"].get("tools").is_none() {
            Some(Failure::NotMcp)
        } else {
            None
        };
        if let Some(f) = refused {
            s.close().await;
            return Err(f);
        }
        let text = |v: &Value, max: usize| {
            v.as_str()
                .unwrap_or_default()
                .chars()
                .take(max)
                .collect::<String>()
        };
        s.info = ServerInfo {
            name: text(&init["serverInfo"]["name"], 200),
            version: text(&init["serverInfo"]["version"], 100),
            protocol_version: version.clone(),
        };
        if let Wire::Http(h) = &mut s.wire {
            h.protocol = Some(version);
        }
        if let Err(f) = s.post(notification("notifications/initialized"), None).await {
            s.close().await;
            return Err(f);
        }
        Ok(s)
    }

    async fn request(&mut self, method: &str, params: Value) -> Result<Value, Failure> {
        let id = self.next_id;
        self.next_id += 1;
        let reply = self
            .post(request(id, method, params), Some(id))
            .await?
            .ok_or(Failure::NotMcp)?;
        if let Some(e) = reply.get("error") {
            let msg: String = e["message"]
                .as_str()
                .unwrap_or("error")
                .chars()
                .take(300)
                .collect();
            return Err(Failure::Rpc(msg));
        }
        reply.get("result").cloned().ok_or(Failure::NotMcp)
    }

    async fn post(&mut self, body: Value, expect: Option<u64>) -> Result<Option<Value>, Failure> {
        match &mut self.wire {
            Wire::Http(h) => h.post(body, expect).await,
            Wire::Stdio(session) => {
                let session = session.as_ref().ok_or(Failure::Stopped(String::new()))?;
                let reply = session
                    .exchange(&body, expect, self.timeout)
                    .await
                    .map_err(|e| sandbox_failure(&e))?;
                if reply.ended {
                    return Err(Failure::Stopped(reply.stderr));
                }
                if serde_json::to_vec(&reply.reply).map_or(0, |v| v.len()) > MAX_BODY {
                    return Err(Failure::TooLarge);
                }
                Ok(reply.reply)
            }
        }
    }

    /// Every tool, checked. Tools that do not pass the checks are left out.
    pub async fn list_tools(&mut self) -> Result<Vec<ToolInfo>, Failure> {
        let mut out: Vec<ToolInfo> = Vec::new();
        let mut cursor: Option<String> = None;
        for _ in 0..MAX_PAGES {
            let params = match &cursor {
                Some(c) => json!({ "cursor": c }),
                None => json!({}),
            };
            let page = self.request("tools/list", params).await?;
            for t in page["tools"].as_array().into_iter().flatten() {
                match tool_info(t) {
                    Some(info) if !out.iter().any(|o| o.name == info.name) => out.push(info),
                    _ => tracing::debug!("an MCP tool was left out"),
                }
                if out.len() >= MAX_TOOLS {
                    return Ok(out);
                }
            }
            cursor = page["nextCursor"].as_str().map(str::to_owned);
            if cursor.is_none() {
                break;
            }
        }
        Ok(out)
    }

    /// Calls a tool; returns the `tools/call` result (`content`, `structuredContent`, `isError`).
    pub async fn call_tool(&mut self, name: &str, arguments: Value) -> Result<Value, Failure> {
        self.request("tools/call", json!({ "name": name, "arguments": arguments }))
            .await
    }

    /// Ends the session (HTTP servers may not support it; errors are ignored). A program is
    /// stopped and its container removed.
    pub async fn close(mut self) {
        match &mut self.wire {
            Wire::Http(h) => {
                if let Some(id) = &h.session_id {
                    let mut req = h.client.delete(h.url.clone()).header("mcp-session-id", id);
                    if let Some(t) = &h.token {
                        req = req.bearer_auth(t.as_str());
                    }
                    let _ = req.send().await;
                }
            }
            Wire::Stdio(session) => {
                if let Some(s) = session.take() {
                    s.close().await;
                }
            }
        }
    }
}

/// Connects, reads the server's tools and ends the session.
pub async fn check(t: Target<'_>) -> Result<(ServerInfo, Vec<ToolInfo>), Failure> {
    let mut s = Session::open(t, CHECK_TIMEOUT).await?;
    let tools = s.list_tools().await;
    let info = s.info.clone();
    s.close().await;
    Ok((info, tools?))
}

/// Starts the program, reads its tools and stops it.
pub async fn check_stdio(t: StdioTarget<'_>) -> Result<(ServerInfo, Vec<ToolInfo>), Failure> {
    // Starting a program may first install it: more time than an HTTP server.
    let mut s = Session::open_stdio(t, STDIO_CHECK_TIMEOUT).await?;
    let tools = s.list_tools().await;
    let info = s.info.clone();
    s.close().await;
    Ok((info, tools?))
}

fn sandbox_failure(e: &Error) -> Failure {
    match e.kind {
        ErrorKind::Validation => Failure::Invalid,
        ErrorKind::RateLimited => Failure::Busy,
        _ if e.message.contains("did not answer in time") => Failure::Timeout,
        _ => Failure::Unreachable,
    }
}

/// The reply to request `id` in one JSON-RPC message, if that is what it is.
fn answer_to(data: &str, id: u64) -> Option<Value> {
    let v: Value = serde_json::from_str(data).ok()?;
    (v["id"].as_u64() == Some(id) && (v.get("result").is_some() || v.get("error").is_some())).then_some(v)
}

/// Splits a server-sent event stream into the `data` of each event.
#[derive(Default)]
struct SseEvents {
    pending: String,
}

impl SseEvents {
    fn push(&mut self, chunk: &[u8]) -> Vec<String> {
        self.pending
            .push_str(&String::from_utf8_lossy(chunk).replace("\r\n", "\n"));
        let mut out = Vec::new();
        while let Some(end) = self.pending.find("\n\n") {
            let event: String = self.pending.drain(..end + 2).collect();
            let data: Vec<&str> = event
                .lines()
                .filter_map(|l| l.strip_prefix("data:"))
                .map(|d| d.strip_prefix(' ').unwrap_or(d))
                .collect();
            if !data.is_empty() {
                out.push(data.join("\n"));
            }
        }
        out
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn events_are_split_across_chunks() {
        let mut s = SseEvents::default();
        assert!(s.push(b"event: message\r\ndata: {\"a\":").is_empty());
        assert_eq!(
            s.push(b"1}\r\n\r\n: keep-alive\n\ndata: x\ndata: y\n\n"),
            vec!["{\"a\":1}", "x\ny"]
        );
    }

    #[test]
    fn replies_match_their_request() {
        assert!(answer_to(r#"{"jsonrpc":"2.0","id":2,"result":{}}"#, 2).is_some());
        assert!(answer_to(r#"{"jsonrpc":"2.0","id":3,"result":{}}"#, 2).is_none());
        assert!(answer_to(r#"{"jsonrpc":"2.0","method":"notifications/progress"}"#, 2).is_none());
        assert!(
            answer_to(
                r#"{"jsonrpc":"2.0","id":2,"error":{"code":-1,"message":"no"}}"#,
                2
            )
            .is_some()
        );
    }

    #[test]
    fn endpoints_are_checked() {
        let private = vec!["http://127.0.0.1:8931".to_owned()];
        assert_eq!(
            endpoint("http://127.0.0.1:8931/mcp", &private).unwrap().1,
            Policy::AllowPrivate
        );
        assert_eq!(
            endpoint("https://mcp.example.org/mcp", &private).unwrap().1,
            Policy::PublicOnly
        );
        for bad in [
            "ftp://x/mcp",
            "https://x/mcp?key=secret",
            "https://u:p@x/mcp",
            "nope",
        ] {
            assert!(endpoint(bad, &private).is_err(), "{bad}");
        }
    }
}
