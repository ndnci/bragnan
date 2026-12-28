//! An MCP client over Streamable HTTP: JSON-RPC requests POSTed to one endpoint, answered with
//! JSON or with a server-sent event stream. Or over stdio: a program started in the code sandbox
//! for the session, which relays the messages (ADR-0027). Nothing is shared between people or runs.
//!
//! A server of the revision 2026-07-28 is asked who it is (`server/discover`), then each request stands alone.
//! An older one gets a session for each use: initialize, then the requests, then a DELETE that ends it. Which of
//! the two it is was kept with the server when it was checked, and is asked again when that is no longer true.
//!
//! Servers are reached through the egress guard: public ones over HTTPS only, private ones when an
//! administrator listed their origin (`BRAGNAN_MCP_PRIVATE`). Redirects are never followed. What an older
//! server asks back on a stream (sampling, elicitation…) is ignored: it is told that nothing answers.

use std::time::Duration;

use bragnan_core::error::{Error, ErrorKind};
use bragnan_net::{Policy, Url, reqwest};
use serde_json::{Value, json};
use zeroize::Zeroizing;

use crate::events::{self, Batch, EventInfo};
use crate::modern::{self, Answers, Reply};
use crate::protocol::{notification, request, tool_info};
use crate::screens::{self, Page};
use crate::{MAX_TOOLS, PROTOCOL_VERSIONS, ToolInfo};

/// Largest response read from a server.
pub const MAX_BODY: usize = 4 * 1024 * 1024;
/// Checking a server (initialize and list its tools).
pub const CHECK_TIMEOUT: Duration = Duration::from_secs(20);
/// One tool call, from the first request to the result.
pub const CALL_TIMEOUT: Duration = Duration::from_secs(60);
/// Checking a program (stdio): starting it may first install it.
pub const STDIO_CHECK_TIMEOUT: Duration = Duration::from_secs(120);
/// Asking a program who it is: an older one may say nothing at all.
const PROBE_TIMEOUT: Duration = Duration::from_secs(15);
const MAX_PAGES: usize = 20;
/// A server may only ask to be called again (`requestState` alone) this many times in a row.
const MAX_TURNS: usize = 3;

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
    /// It asks for something Bragnan does not do, such as using the person's model.
    AsksTooMuch,
    /// A program (stdio) stopped; the end of its standard error, never shown to the model.
    Stopped(String),
    /// The instance has no code sandbox to start a program in.
    NoSandbox,
    /// The sandbox is busy.
    Busy,
    /// There is no card of an agent at this address, or its answers are not those of one (A2A).
    NotAgent,
    /// The agent speaks another revision of A2A, or only a way of it that is not spoken here.
    AgentVersion,
    /// The agent answers at a host that is not the one the person wrote: their token does not go there.
    Elsewhere,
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
            Failure::AsksTooMuch => "asks_too_much",
            Failure::Stopped(_) => "stopped",
            Failure::NoSandbox => "no_sandbox",
            Failure::Busy => "busy",
            Failure::NotAgent => "not_agent",
            Failure::AgentVersion => "agent_version",
            Failure::Elsewhere => "elsewhere",
        }
    }

    /// A field error on `url`, for forms.
    pub fn into_error(self) -> Error {
        Error::field("url", self.code())
    }

    /// Words for the agent and for Activity.
    pub fn message(&self) -> String {
        self.words("The MCP server")
    }

    /// The same about `who`, which begins the sentence.
    pub fn words(&self, who: &str) -> String {
        match self {
            Failure::Rpc(m) => format!("{who} refused: {m}"),
            Failure::Unauthorized => format!("{who} refused the token."),
            Failure::AsksTooMuch => format!("{who} asked for something Bragnan does not give."),
            Failure::Timeout => format!("{who} did not answer in time."),
            Failure::NotAllowed => format!("{who} is at an address that is not allowed."),
            Failure::Stopped(_) => format!("{who} stopped."),
            Failure::NoSandbox => "MCP servers that run as a program need the code sandbox.".into(),
            Failure::Busy => "The code sandbox is busy. Try again in a moment.".into(),
            other => format!("{who} could not be used ({}).", other.code()),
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
    /// The revision it spoke when it was last checked, so that it is not asked again.
    pub known: Option<&'a str>,
}

/// A program to start in the code sandbox (ADR-0027).
#[derive(Clone)]
pub struct StdioTarget<'a> {
    /// `None` when the instance has no sandbox.
    pub sandbox: Option<&'a bragnan_sandbox::client::SandboxClient>,
    pub command: &'a [String],
    pub env: std::collections::BTreeMap<String, String>,
    /// Reach the network through the sandbox's egress proxy.
    pub network: bool,
    /// With `network`, the sites the instance allows (ADR-0045); `None`: the sandbox's own list.
    pub allow: Option<Vec<String>>,
    /// The revision it spoke when it was last checked.
    pub known: Option<String>,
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

pub(crate) fn net_failure(e: bragnan_net::NetError) -> Failure {
    match e {
        bragnan_net::NetError::Forbidden | bragnan_net::NetError::HttpsRequired => Failure::NotAllowed,
        bragnan_net::NetError::Unresolvable | bragnan_net::NetError::Client => Failure::Unreachable,
        _ => Failure::Invalid,
    }
}

pub(crate) fn send_failure(e: &reqwest::Error) -> Failure {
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
    /// The last answer was an error of the server, sent with the status of a request it could not read.
    unsure: bool,
}

/// An error only a server of the newer revisions gives.
fn is_modern_error(v: &Value) -> bool {
    matches!(
        v["error"]["code"].as_i64(),
        Some(modern::UNSUPPORTED_VERSION | modern::HEADER_MISMATCH | modern::MISSING_CAPABILITY)
    )
}

impl Http {
    async fn post(
        &mut self,
        body: Value,
        expect: Option<u64>,
        headers: &[(String, String)],
    ) -> Result<Option<Value>, Failure> {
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
        for (name, value) in headers {
            req = req.header(name, value);
        }
        self.unsure = false;
        let mut res = req.send().await.map_err(|e| send_failure(&e))?;
        match res.status().as_u16() {
            401 | 403 => return Err(Failure::Unauthorized),
            200..=299 => {}
            // A newer server says what is wrong in the body of its refusal.
            400 | 404 if expect.is_some() => {
                let mut said: Vec<u8> = Vec::new();
                while let Ok(Some(chunk)) = res.chunk().await {
                    if said.len() + chunk.len() > MAX_BODY {
                        return Err(Failure::TooLarge);
                    }
                    said.extend_from_slice(&chunk);
                }
                let v: Value = serde_json::from_slice(&said).map_err(|_| Failure::NotMcp)?;
                if is_modern_error(&v) {
                    return Ok(Some(v));
                }
                self.unsure = true;
                return expect
                    .and_then(|id| answer_to(&v.to_string(), id))
                    .filter(|v| v.get("error").is_some())
                    .map(Some)
                    .ok_or(Failure::NotMcp);
            }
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

/// Talking to one server.
pub struct Session {
    wire: Wire,
    timeout: Duration,
    next_id: u64,
    /// The revision comes from the last check of the server: nothing said yet that it is still right.
    assumed: bool,
    /// It said that it tells what happens (ADR-0166).
    tells: bool,
    pub info: ServerInfo,
}

/// What asking a server who it is gave.
enum Era {
    /// It speaks this revision, without a handshake.
    Modern(String),
    /// It is older: it wants a handshake.
    Legacy,
}

impl Session {
    /// Connects over Streamable HTTP. The server must speak one of [`modern::MODERN`] or
    /// [`PROTOCOL_VERSIONS`].
    pub async fn open(t: Target<'_>, timeout: Duration) -> Result<Self, Failure> {
        let (url, policy) = endpoint(t.url, t.private_origins)?;
        let client = bragnan_net::client_for(&url, policy, timeout)
            .await
            .map_err(net_failure)?;
        let mut s = Self::over(
            Wire::Http(Http {
                client,
                url,
                token: t.token.map(|t| Zeroizing::new(t.to_owned())),
                session_id: None,
                protocol: None,
                unsure: false,
            }),
            timeout,
        );
        s.greet(t.known, timeout).await?;
        Ok(s)
    }

    /// Starts the program in the code sandbox.
    pub async fn open_stdio(t: StdioTarget<'_>, timeout: Duration) -> Result<Self, Failure> {
        let known = t.known.clone();
        let mut s = Self::over(Self::program(&t).await?, timeout);
        match s.greet(known.as_deref(), PROBE_TIMEOUT.min(timeout)).await {
            // Some older programs stop at a request that comes before the handshake.
            Err(Failure::Stopped(_)) if known.is_none() => {
                let mut again = Self::over(Self::program(&t).await?, timeout);
                again.greet(Some(PROTOCOL_VERSIONS[0]), timeout).await?;
                Ok(again)
            }
            Err(f) => Err(f),
            Ok(()) => Ok(s),
        }
    }

    async fn program(t: &StdioTarget<'_>) -> Result<Wire, Failure> {
        let sandbox = t.sandbox.ok_or(Failure::NoSandbox)?;
        // Network for programs follows the same switch as code runs with internet access.
        if t.network && !sandbox.internet() {
            return Err(Failure::NotAllowed);
        }
        let req = bragnan_sandbox::session::SessionRequest {
            command: t.command.to_vec(),
            env: t.env.clone(),
            network: t.network,
            allow: t.allow.clone(),
            out: None,
            browser: false,
            engine: None,
            own: None,
            call: false,
        };
        // A program's standard error may echo what it was given: it is never logged.
        sandbox
            .open_session(&req)
            .await
            .map(|session| Wire::Stdio(Some(session)))
            .map_err(|e| sandbox_failure(&e))
    }

    fn over(wire: Wire, timeout: Duration) -> Self {
        Session {
            wire,
            timeout,
            next_id: 1,
            assumed: false,
            tells: false,
            info: ServerInfo {
                name: String::new(),
                version: String::new(),
                protocol_version: String::new(),
            },
        }
    }

    /// Finds out what the server speaks, unless it is `known`, and does the handshake of an older one. Closed
    /// when it fails.
    async fn greet(&mut self, known: Option<&str>, probe: Duration) -> Result<(), Failure> {
        let done = async {
            // A program answers at once when it speaks a newer revision: only the silence of an older one is
            // worth sparing.
            let http = matches!(self.wire, Wire::Http(_));
            match known {
                Some(v) if http && modern::is_modern(v) => {
                    self.speaks(v.to_owned());
                    self.assumed = true;
                    Ok(())
                }
                Some(v) if PROTOCOL_VERSIONS.contains(&v) => match self.initialize().await {
                    // It may have left the handshake behind since.
                    Err(f @ (Failure::NotMcp | Failure::UnsupportedVersion | Failure::Rpc(_))) => {
                        match self.discover(probe).await {
                            Ok(Era::Modern(version)) => {
                                self.speaks(version);
                                Ok(())
                            }
                            _ => Err(f),
                        }
                    }
                    done => done,
                },
                _ => match self.discover(probe).await? {
                    Era::Modern(version) => {
                        self.speaks(version);
                        Ok(())
                    }
                    Era::Legacy => self.initialize().await,
                },
            }
        }
        .await;
        if done.is_err() {
            self.end().await;
        }
        done
    }

    fn speaks(&mut self, version: String) {
        if let Wire::Http(h) = &mut self.wire {
            h.protocol = Some(version.clone());
        }
        self.info.protocol_version = version;
    }

    /// Asks the server who it is, as the newer revisions do. An older one refuses, or says nothing.
    async fn discover(&mut self, wait: Duration) -> Result<Era, Failure> {
        self.speaks(modern::MODERN[0].to_owned());
        let patience = std::mem::replace(&mut self.timeout, wait);
        let reply = self.exchange("server/discover", json!({}), &[]).await;
        self.timeout = patience;
        let reply = match reply {
            Ok(reply) => reply,
            // Not an answer to such a question: it is older. A refused token, an address that is not reached or
            // a program that stopped say nothing about it.
            Err(Failure::NotMcp) => json!({}),
            Err(Failure::Timeout) if matches!(self.wire, Wire::Stdio(_)) => json!({}),
            Err(f) => return Err(f),
        };
        let spoken = match reply["error"]["code"].as_i64() {
            Some(modern::UNSUPPORTED_VERSION) => &reply["error"]["data"]["supported"],
            Some(modern::HEADER_MISMATCH | modern::MISSING_CAPABILITY) => return Err(refusal(&reply)),
            _ => &reply["result"]["supportedVersions"],
        };
        if let Wire::Http(h) = &mut self.wire {
            h.protocol = None;
            h.session_id = None;
        }
        let Some(spoken) = spoken.as_array() else {
            return Ok(Era::Legacy);
        };
        let speaks = |v: &&&str| spoken.iter().any(|x| x.as_str() == Some(**v));
        let Some(version) = modern::MODERN.iter().find(speaks) else {
            return if PROTOCOL_VERSIONS.iter().any(|v| speaks(&v)) {
                Ok(Era::Legacy)
            } else {
                Err(Failure::UnsupportedVersion)
            };
        };
        let result = &reply["result"];
        if result.is_object() {
            if result["capabilities"].get("tools").is_none() {
                return Err(Failure::NotMcp);
            }
            self.tells = events::announced(&result["capabilities"]);
            self.named(&result["_meta"][modern::SERVER]);
        }
        Ok(Era::Modern((*version).to_owned()))
    }

    fn named(&mut self, info: &Value) {
        let text = |v: &Value, max: usize| v.as_str().unwrap_or_default().chars().take(max).collect();
        self.info.name = text(&info["name"], 200);
        self.info.version = text(&info["version"], 100);
    }

    /// The handshake of the older revisions.
    async fn initialize(&mut self) -> Result<(), Failure> {
        self.info.protocol_version.clear();
        let hello = json!({
            "protocolVersion": PROTOCOL_VERSIONS[0],
            "capabilities": { "extensions": { screens::EXTENSION: screens::capability() } },
            "clientInfo": { "name": "Bragnan", "version": env!("CARGO_PKG_VERSION") }
        });
        let init = result_of(self.exchange("initialize", hello, &[]).await?)?;
        let version = init["protocolVersion"].as_str().unwrap_or_default().to_owned();
        if !PROTOCOL_VERSIONS.contains(&version.as_str()) {
            return Err(Failure::UnsupportedVersion);
        }
        if init["capabilities"].get("tools").is_none() {
            return Err(Failure::NotMcp);
        }
        self.named(&init["serverInfo"]);
        self.speaks(version);
        self.post(notification("notifications/initialized"), None, &[])
            .await
            .map(|_| ())
    }

    async fn request(&mut self, method: &str, params: Value) -> Result<Value, Failure> {
        self.request_with(method, params, &[]).await
    }

    async fn request_with(
        &mut self,
        method: &str,
        params: Value,
        headers: &[(String, String)],
    ) -> Result<Value, Failure> {
        let first = self
            .exchange(method, params.clone(), headers)
            .await
            .and_then(result_of);
        let assumed = std::mem::take(&mut self.assumed);
        let unsure = matches!(&self.wire, Wire::Http(h) if h.unsure);
        let f = match first {
            Err(f @ (Failure::NotMcp | Failure::UnsupportedVersion)) if assumed => f,
            Err(f @ Failure::Rpc(_)) if assumed && unsure => f,
            done => return done,
        };
        // It did not understand the request: it may have changed since it was checked. Asked once, and the
        // request is sent again only if it speaks something else now.
        let before = self.info.protocol_version.clone();
        match self.discover(self.timeout).await? {
            Era::Modern(now) if now == before => return Err(f),
            Era::Modern(now) => self.speaks(now),
            Era::Legacy => self.initialize().await?,
        }
        self.exchange(method, params, headers).await.and_then(result_of)
    }

    /// One request and its answer, whichever it is.
    async fn exchange(
        &mut self,
        method: &str,
        params: Value,
        headers: &[(String, String)],
    ) -> Result<Value, Failure> {
        let id = self.next_id;
        self.next_id += 1;
        let version = self.info.protocol_version.clone();
        let (params, headers) = if modern::is_modern(&version) {
            let mut all = vec![("Mcp-Method".to_owned(), method.to_owned())];
            if let Some(name) = params["name"].as_str().or(params["uri"].as_str()) {
                all.push(("Mcp-Name".to_owned(), modern::header_value(name)));
            }
            all.extend_from_slice(headers);
            (modern::with_meta(params, &version), all)
        } else {
            (params, Vec::new())
        };
        self.post(request(id, method, params), Some(id), &headers)
            .await?
            .ok_or(Failure::NotMcp)
    }

    async fn post(
        &mut self,
        body: Value,
        expect: Option<u64>,
        headers: &[(String, String)],
    ) -> Result<Option<Value>, Failure> {
        match &mut self.wire {
            Wire::Http(h) => h.post(body, expect, headers).await,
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
                // A tool whose marks for headers are wrong is left out, over HTTP only.
                let fit = matches!(self.wire, Wire::Stdio(_))
                    || !modern::is_modern(&self.info.protocol_version)
                    || modern::marked(&t["inputSchema"]).is_some();
                match tool_info(t).filter(|_| fit) {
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

    /// Calls a tool; gives its result (`content`, `structuredContent`, `isError`), or what the server asks the
    /// person first. `schema`: its input schema, which may want some arguments in headers. `answers`: those of
    /// the person, when it is called again.
    pub async fn call_tool(
        &mut self,
        name: &str,
        arguments: Value,
        schema: &Value,
        answers: Option<Answers>,
    ) -> Result<Reply, Failure> {
        let headers = modern::param_headers(schema, &arguments);
        let mut params = json!({ "name": name, "arguments": arguments });
        if let Some(a) = answers {
            params["inputResponses"] = Value::Object(a.responses);
            if let Some(state) = a.state {
                params["requestState"] = Value::String(state);
            }
        }
        for _ in 0..MAX_TURNS {
            let result = self.request_with("tools/call", params.clone(), &headers).await?;
            match modern::reply_of(result).ok_or(Failure::AsksTooMuch)? {
                // It only wants to be called again.
                Reply::Asks(a) if a.questions.is_empty() => {
                    params["requestState"] = json!(a.state);
                }
                reply => return Ok(reply),
            }
        }
        Err(Failure::AsksTooMuch)
    }

    /// The page a tool shows its result in (`ui://…`). `None` when what the server has there cannot be shown.
    pub async fn read_page(&mut self, uri: &str) -> Result<Option<Page>, Failure> {
        let result = self.request("resources/read", json!({ "uri": uri })).await?;
        Ok(screens::page_of(&result, uri))
    }

    /// What can happen there. `None`: the server does not say.
    pub async fn list_events(&mut self) -> Result<Option<Vec<EventInfo>>, Failure> {
        // Its revision was known, not what it can do.
        if std::mem::take(&mut self.assumed) {
            match self.discover(self.timeout).await? {
                Era::Modern(now) => self.speaks(now),
                Era::Legacy => return Ok(None),
            }
        }
        if !self.tells {
            return Ok(None);
        }
        let mut out: Vec<EventInfo> = Vec::new();
        let mut cursor: Option<String> = None;
        for _ in 0..MAX_PAGES {
            let params = match &cursor {
                Some(c) => json!({ "cursor": c }),
                None => json!({}),
            };
            let page = self.request("events/list", params).await?;
            for e in page["events"].as_array().into_iter().flatten() {
                match events::event_of(e) {
                    Some(info) if !out.iter().any(|o| o.name == info.name) => out.push(info),
                    _ => tracing::debug!("an MCP event was left out"),
                }
                if out.len() >= events::MAX_EVENTS {
                    return Ok(Some(out));
                }
            }
            cursor = page["nextCursor"].as_str().map(str::to_owned);
            if cursor.is_none() {
                break;
            }
        }
        Ok(Some(out))
    }

    /// What happened since `cursor`; without one, nothing yet, and where to go on from. `schema`: what the event
    /// wants to know, which may be asked for in headers.
    pub async fn poll_events(
        &mut self,
        name: &str,
        arguments: &Value,
        schema: &Value,
        cursor: Option<&str>,
    ) -> Result<Batch, Failure> {
        let headers = modern::param_headers(schema, arguments);
        let params = json!({
            "name": name, "arguments": arguments, "cursor": cursor, "maxEvents": events::MAX_BATCH,
        });
        let result = self.request_with("events/poll", params, &headers).await?;
        events::batch_of(&result).ok_or(Failure::NotMcp)
    }

    /// Ends the session (HTTP servers may not support it; errors are ignored). A program is
    /// stopped and its container removed.
    pub async fn close(mut self) {
        self.end().await;
    }

    async fn end(&mut self) {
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

/// The result in a server's answer, or why there is none.
fn result_of(reply: Value) -> Result<Value, Failure> {
    if reply["error"]["code"].as_i64() == Some(modern::UNSUPPORTED_VERSION) {
        return Err(Failure::UnsupportedVersion);
    }
    if reply.get("error").is_some() {
        return Err(refusal(&reply));
    }
    reply.get("result").cloned().ok_or(Failure::NotMcp)
}

/// The words of an error a server answered with.
fn refusal(reply: &Value) -> Failure {
    let words = reply["error"]["message"].as_str().unwrap_or("error");
    Failure::Rpc(words.chars().take(300).collect())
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
