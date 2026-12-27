//! Agents outside Bragnan, over A2A 1.0 (Agent2Agent, ADR-0214).
//!
//! An agent says who it is and where it answers in its card. It is kept like an MCP server, with two tools: `ask`
//! gives it a message and waits for what comes of it, `follow` looks at a task it is still working on. What it
//! says is somebody else's words, never instructions.
//!
//! The card comes from outside and says where to go: that address passes the egress guard like the one the person
//! wrote, and their token only goes to the host they wrote, or to a part of it.
//!
//! Spoken over JSON-RPC or REST, whichever the card lists first. A long task is looked at from time to time:
//! nothing outside calls Bragnan back.

use std::future::Future;
use std::time::Duration;

use bragnan_net::{Policy, Url, reqwest};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::time::Instant;
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::client::{
    CHECK_TIMEOUT, Failure, MAX_BODY, ServerInfo, Target, endpoint, net_failure, send_failure,
};
use crate::protocol::request;
use crate::{Audience, MAX_DESCRIPTION, ToolInfo};

/// How `mcp_servers.transport` names an agent.
pub const TRANSPORT: &str = "a2a";
/// The switch of the instance.
pub const FEATURE: &str = "outside_agents";
/// The tool that gives the agent a message.
pub const ASK: &str = "ask";
/// The tool that looks at a task it works on.
pub const FOLLOW: &str = "follow";
/// How long an answer is waited for. The task goes on after that, and is looked at with [`FOLLOW`].
pub const PATIENCE: Duration = Duration::from_secs(600);

/// The revision of the protocol that is spoken.
const VERSION: &str = "1.0";
/// Where a card is, under an address.
const CARD: &str = ".well-known/agent-card.json";
/// Largest card read.
const MAX_CARD: usize = 256 * 1024;
/// Skills of a card that are told.
const MAX_SKILLS: usize = 40;
/// Looking at a task, or stopping it.
const LOOK_TIMEOUT: Duration = Duration::from_secs(30);
/// The first and the longest wait between two looks.
const PACE: (Duration, Duration) = (Duration::from_secs(1), Duration::from_secs(10));
/// Looks that may fail in a row before the wait ends.
const MISSES: u32 = 3;
/// Longest identifier taken from an agent.
const MAX_ID: usize = 200;

/// Where an agent answers, as its card says. It is part of what the person accepted: an agent that moves is
/// reviewed again.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[schema(as = McpAgentInterface)]
pub struct Interface {
    pub url: String,
    pub binding: Binding,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tenant: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = McpAgentBinding)]
pub enum Binding {
    JsonRpc,
    Rest,
}

/// Reads the card of an agent: who it is, and what the assistant may do with it.
pub async fn check(t: Target<'_>) -> Result<(ServerInfo, Vec<ToolInfo>), Failure> {
    let (base, policy) = endpoint(t.url, t.private_origins)?;
    let client = bragnan_net::client_for(&base, policy, CHECK_TIMEOUT)
        .await
        .map_err(net_failure)?;
    let mut card = None;
    for url in card_addresses(&base) {
        let mut req = client
            .get(url)
            .header(reqwest::header::ACCEPT, "application/json")
            .header("A2A-Version", VERSION);
        if let Some(token) = t.token {
            req = req.bearer_auth(token);
        }
        let res = req.send().await.map_err(|e| send_failure(&e))?;
        match res.status().as_u16() {
            401 | 403 => return Err(Failure::Unauthorized),
            200..=299 => {}
            _ => continue,
        }
        let read: Option<Value> = serde_json::from_slice(&body_of(res, MAX_CARD).await?).ok();
        if let Some(read) = read.filter(|c| c["name"].is_string()) {
            card = Some(read);
            break;
        }
    }
    let card = card.ok_or(Failure::NotAgent)?;
    let at = interface_of(&card)?;
    // Found out now rather than at the first call: nothing is sent there yet.
    let (url, policy) = destination(&t, &at)?;
    bragnan_net::client_for(&url, policy, CHECK_TIMEOUT)
        .await
        .map_err(net_failure)?;
    let text =
        |v: &Value, max: usize| -> String { v.as_str().unwrap_or_default().chars().take(max).collect() };
    let info = ServerInfo {
        name: text(&card["name"], 200),
        version: text(&card["version"], 100),
        protocol_version: VERSION.to_owned(),
    };
    Ok((info, tools_of(&card, &at)))
}

/// Where the card may be: the address itself when it is one, else under it, else under its host.
fn card_addresses(base: &Url) -> Vec<Url> {
    if base.path().ends_with(".json") {
        return vec![base.clone()];
    }
    let mut under = base.clone();
    under.set_path(&format!("{}/{CARD}", base.path().trim_end_matches('/')));
    let mut host = base.clone();
    host.set_path(&format!("/{CARD}"));
    if under == host {
        vec![host]
    } else {
        vec![under, host]
    }
}

/// The first way to reach the agent that is spoken here, in the order of its card.
fn interface_of(card: &Value) -> Result<Interface, Failure> {
    let Some(all) = card["supportedInterfaces"].as_array() else {
        // Before 1.0, a card had one address, elsewhere.
        return Err(if card["url"].is_string() {
            Failure::AgentVersion
        } else {
            Failure::NotAgent
        });
    };
    all.iter()
        .find_map(|i| {
            let version = i["protocolVersion"].as_str()?;
            if version.split('.').next() != Some("1") {
                return None;
            }
            let binding = match i["protocolBinding"].as_str()? {
                "JSONRPC" => Binding::JsonRpc,
                "HTTP+JSON" => Binding::Rest,
                _ => return None,
            };
            Some(Interface {
                url: i["url"].as_str()?.to_owned(),
                binding,
                tenant: i["tenant"].as_str().filter(|t| is_id(t)).map(str::to_owned),
            })
        })
        .ok_or(Failure::AgentVersion)
}

/// The address of an agent, checked against the one the person wrote (`t`): the card may name any other.
fn destination(t: &Target<'_>, at: &Interface) -> Result<(Url, Policy), Failure> {
    let (written, _) = endpoint(t.url, t.private_origins)?;
    let (url, policy) = endpoint(&at.url, t.private_origins)?;
    if url.origin() == written.origin() {
        return Ok((url, policy));
    }
    // What an administrator allowed on the private network is for the people who write it, not for a card.
    if policy != Policy::PublicOnly {
        return Err(Failure::NotAllowed);
    }
    let part_of_it = match (url.host_str(), written.host_str()) {
        (Some(host), Some(whole)) => host == whole || host.ends_with(&format!(".{whole}")),
        _ => false,
    };
    if t.token.is_some() && !part_of_it {
        return Err(Failure::Elsewhere);
    }
    Ok((url, policy))
}

fn tools_of(card: &Value, at: &Interface) -> Vec<ToolInfo> {
    let mut about = card["description"].as_str().unwrap_or_default().trim().to_owned();
    for skill in card["skills"].as_array().into_iter().flatten().take(MAX_SKILLS) {
        let Some(name) = skill["name"].as_str() else {
            continue;
        };
        about.push_str(&format!("\n- {name}"));
        if let Some(d) = skill["description"].as_str().filter(|d| !d.is_empty()) {
            about.push_str(&format!(": {d}"));
        }
    }
    let tool = |name: &str, description: String, input_schema: Value, read_only: bool| ToolInfo {
        name: name.to_owned(),
        title: None,
        description: description.chars().take(MAX_DESCRIPTION).collect(),
        input_schema,
        output_schema: None,
        read_only,
        destructive: false,
        says_destructive: Some(false),
        screen: None,
        audience: Audience::Both,
        agent: Some(at.clone()),
    };
    vec![
        tool(
            ASK,
            about,
            json!({
                "type": "object",
                "properties": {
                    "message": {
                        "type": "string",
                        "description": "What to ask, or the work to give, whole: this agent knows nothing of this \
                                        conversation. It leaves Bragnan: only what the agent needs, never a password \
                                        or a key."
                    },
                    "conversation": {
                        "type": "string",
                        "description": "The conversation of an earlier answer of this agent, to go on with it."
                    },
                    "task": {
                        "type": "string",
                        "description": "The task in which the agent asked something: the message answers it."
                    }
                },
                "required": ["message"]
            }),
            false,
        ),
        tool(
            FOLLOW,
            "Looks at a task that this agent was still working on, and waits for its end.".to_owned(),
            json!({
                "type": "object",
                "properties": {
                    "task": { "type": "string", "description": "The task, as the earlier answer gave it." }
                },
                "required": ["task"]
            }),
            true,
        ),
    ]
}

/// Calls a tool of an agent and waits for what comes of it, at most `patience`. The result has the shape of an MCP
/// one (`content`, `isError`). `stop` ends the wait, and the task with it: `None` then.
pub async fn call(
    t: Target<'_>,
    at: &Interface,
    tool: &str,
    args: &Value,
    patience: Duration,
    stop: impl Future<Output = ()>,
) -> Result<Option<Value>, Failure> {
    let end = Instant::now() + patience;
    let (url, policy) = destination(&t, at)?;
    let client = bragnan_net::client_for(&url, policy, patience)
        .await
        .map_err(net_failure)?;
    let line = Line {
        client,
        url,
        at,
        token: t.token.map(|t| Zeroizing::new(t.to_owned())),
    };
    let given = |name: &str| args[name].as_str().map(str::trim).filter(|v| !v.is_empty());
    tokio::pin!(stop);
    let mut task = if tool == FOLLOW {
        let id = given("task").ok_or(Failure::Invalid)?;
        tokio::select! {
            task = line.look(id) => task?,
            () = &mut stop => return Ok(None),
        }
    } else {
        let message = given("message").ok_or(Failure::Invalid)?;
        let sent = tokio::select! {
            sent = line.send(message, given("conversation"), given("task")) => sent?,
            // It may have begun, and nothing says which task it is.
            () = &mut stop => return Ok(None),
        };
        if sent["message"].is_object() {
            let m = &sent["message"];
            return Ok(Some(result(
                &words(&m["parts"]),
                &went_on(&m["contextId"], None),
                false,
            )));
        }
        sent["task"].clone()
    };
    let id = task["id"]
        .as_str()
        .filter(|id| is_id(id))
        .ok_or(Failure::NotAgent)?
        .to_owned();
    let mut pace = PACE.0;
    let mut misses = 0;
    while is_running(&task) && Instant::now() + pace < end {
        let looked = tokio::select! {
            looked = async {
                tokio::time::sleep(pace).await;
                line.look(&id).await
            } => looked,
            () = &mut stop => {
                line.cancel(&id).await;
                return Ok(None);
            }
        };
        pace = (pace * 2).min(PACE.1);
        match looked {
            Ok(now) => {
                task = now;
                misses = 0;
            }
            // The task goes on without us: a moment without an answer does not lose it.
            Err(Failure::Unreachable | Failure::Timeout) if misses < MISSES => misses += 1,
            Err(f) => return Err(f),
        }
    }
    Ok(Some(outcome(&task, &id)))
}

/// The way to one agent.
struct Line<'a> {
    client: reqwest::Client,
    url: Url,
    at: &'a Interface,
    token: Option<Zeroizing<String>>,
}

impl Line<'_> {
    /// Gives a message: the answer holds a `task` or a `message`.
    async fn send(
        &self,
        text: &str,
        conversation: Option<&str>,
        task: Option<&str>,
    ) -> Result<Value, Failure> {
        let mut message = json!({
            "messageId": Uuid::now_v7().to_string(),
            "role": "ROLE_USER",
            "parts": [{ "text": text }],
        });
        if let Some(c) = conversation {
            message["contextId"] = json!(c);
        }
        if let Some(t) = task {
            message["taskId"] = json!(t);
        }
        let params = json!({
            "message": message,
            "configuration": {
                "acceptedOutputModes": ["text/plain", "application/json"],
                "returnImmediately": true,
            },
        });
        let sent = match self.at.binding {
            Binding::JsonRpc => self.rpc("SendMessage", params, None).await?,
            Binding::Rest => {
                self.answer(self.client.post(self.path(&["message:send"])?).json(&params))
                    .await?
            }
        };
        if sent["task"].is_object() || sent["message"].is_object() {
            Ok(sent)
        } else {
            Err(Failure::NotAgent)
        }
    }

    async fn look(&self, id: &str) -> Result<Value, Failure> {
        let task = match self.at.binding {
            Binding::JsonRpc => {
                let params = json!({ "id": id, "historyLength": 5 });
                self.rpc("GetTask", params, Some(LOOK_TIMEOUT)).await?
            }
            Binding::Rest => {
                let mut url = self.path(&["tasks", id])?;
                url.query_pairs_mut().append_pair("historyLength", "5");
                self.answer(self.client.get(url).timeout(LOOK_TIMEOUT)).await?
            }
        };
        if task["status"].is_object() {
            Ok(task)
        } else {
            Err(Failure::NotAgent)
        }
    }

    /// Asks the agent to stop. It may not be able to: nothing is said about it.
    async fn cancel(&self, id: &str) {
        let done = match self.at.binding {
            Binding::JsonRpc => self
                .rpc("CancelTask", json!({ "id": id }), Some(LOOK_TIMEOUT))
                .await
                .map(|_| ()),
            Binding::Rest => match self.path(&["tasks", &format!("{id}:cancel")]) {
                Ok(url) => self
                    .answer(self.client.post(url).json(&json!({})).timeout(LOOK_TIMEOUT))
                    .await
                    .map(|_| ()),
                Err(f) => Err(f),
            },
        };
        if let Err(f) = done {
            tracing::info!(code = f.code(), "an agent outside was not told to stop");
        }
    }

    async fn rpc(&self, method: &str, mut params: Value, wait: Option<Duration>) -> Result<Value, Failure> {
        if let Some(tenant) = &self.at.tenant {
            params["tenant"] = json!(tenant);
        }
        let mut req = self
            .client
            .post(self.url.clone())
            .json(&request(1, method, params));
        if let Some(wait) = wait {
            req = req.timeout(wait);
        }
        let reply = self.answer(req).await?;
        reply.get("result").cloned().ok_or(Failure::NotAgent)
    }

    /// An address of the REST binding. Each part is written so that it stays one.
    fn path(&self, parts: &[&str]) -> Result<Url, Failure> {
        let mut url = self.url.clone();
        url.path_segments_mut()
            .map_err(|()| Failure::Invalid)?
            .pop_if_empty()
            .extend(self.at.tenant.as_deref())
            .extend(parts);
        Ok(url)
    }

    async fn answer(&self, req: reqwest::RequestBuilder) -> Result<Value, Failure> {
        let mut req = req
            .header(reqwest::header::ACCEPT, "application/json, application/a2a+json")
            .header("A2A-Version", VERSION);
        if let Some(token) = &self.token {
            req = req.bearer_auth(token.as_str());
        }
        let res = req.send().await.map_err(|e| send_failure(&e))?;
        let status = res.status().as_u16();
        if matches!(status, 401 | 403) {
            return Err(Failure::Unauthorized);
        }
        let read: Option<Value> = serde_json::from_slice(&body_of(res, MAX_BODY).await?).ok();
        if let Some(error) = read
            .as_ref()
            .and_then(|v| v.get("error"))
            .filter(|e| !e.is_null())
        {
            return Err(refusal(error));
        }
        match status {
            200..=299 => read.ok_or(Failure::NotAgent),
            500..=599 => Err(Failure::Unreachable),
            _ => Err(Failure::NotAgent),
        }
    }
}

/// `VersionNotSupportedError`.
const VERSION_NOT_SUPPORTED: i64 = -32009;

fn refusal(error: &Value) -> Failure {
    if error["code"].as_i64() == Some(VERSION_NOT_SUPPORTED) {
        return Failure::AgentVersion;
    }
    let words = error["message"].as_str().unwrap_or("error");
    Failure::Rpc(words.chars().take(300).collect())
}

async fn body_of(mut res: reqwest::Response, max: usize) -> Result<Vec<u8>, Failure> {
    let mut body = Vec::new();
    while let Some(chunk) = res.chunk().await.map_err(|e| send_failure(&e))? {
        if body.len() + chunk.len() > max {
            return Err(Failure::TooLarge);
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

/// An identifier an agent gave, that can be shown and given back to it.
fn is_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= MAX_ID && id.bytes().all(|b| b.is_ascii_graphic())
}

fn state_of(task: &Value) -> &str {
    task["status"]["state"].as_str().unwrap_or_default()
}

fn is_running(task: &Value) -> bool {
    !matches!(
        state_of(task),
        "TASK_STATE_COMPLETED"
            | "TASK_STATE_FAILED"
            | "TASK_STATE_CANCELED"
            | "TASK_STATE_REJECTED"
            | "TASK_STATE_INPUT_REQUIRED"
            | "TASK_STATE_AUTH_REQUIRED"
    )
}

/// What parts say. A file is named, never brought in.
fn words(parts: &Value) -> String {
    let mut out: Vec<String> = Vec::new();
    for p in parts.as_array().into_iter().flatten() {
        if let Some(text) = p["text"].as_str() {
            out.push(text.to_owned());
        } else if let Some(data) = p.get("data") {
            out.push(data.to_string());
        } else {
            let name = p["filename"].as_str().unwrap_or("without a name");
            let kind = p["mediaType"].as_str().unwrap_or("unknown kind");
            match p["url"].as_str() {
                Some(url) => out.push(format!("[A file, {name} ({kind}): {url}]")),
                None => out.push(format!("[A file, {name} ({kind}), that was not brought in]")),
            }
        }
    }
    out.join("\n")
}

/// What a task produced; without a result of its own, the last thing the agent said.
fn produced(task: &Value) -> String {
    let results: Vec<String> = task["artifacts"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|a| words(&a["parts"]))
        .filter(|w| !w.is_empty())
        .collect();
    if !results.is_empty() {
        return results.join("\n\n");
    }
    said(task)
}

fn said(task: &Value) -> String {
    let now = words(&task["status"]["message"]["parts"]);
    if !now.is_empty() {
        return now;
    }
    task["history"]
        .as_array()
        .into_iter()
        .flatten()
        .rfind(|m| m["role"] == "ROLE_AGENT")
        .map(|m| words(&m["parts"]))
        .unwrap_or_default()
}

/// How to go on, for the next call.
fn went_on(conversation: &Value, task: Option<&str>) -> String {
    let mut out = String::new();
    if let Some(c) = conversation.as_str().filter(|c| is_id(c)) {
        out.push_str(&format!("\n(conversation: {c})"));
    }
    if let Some(t) = task {
        out.push_str(&format!("\n(task: {t})"));
    }
    out
}

fn result(text: &str, after: &str, is_error: bool) -> Value {
    let text = if text.is_empty() {
        "The agent said nothing."
    } else {
        text
    };
    // First, so that a long answer does not cut it off.
    let text = format!("{}\n{text}", after.trim_start());
    json!({ "content": [{ "type": "text", "text": text.trim_start() }], "isError": is_error })
}

fn outcome(task: &Value, id: &str) -> Value {
    let context = &task["contextId"];
    match state_of(task) {
        // A task that ended takes no more messages: only its conversation goes on.
        "TASK_STATE_COMPLETED" => result(&produced(task), &went_on(context, None), false),
        "TASK_STATE_FAILED" => result(
            &format!("The task failed. {}", said(task)),
            &went_on(context, None),
            true,
        ),
        "TASK_STATE_CANCELED" => result(&format!("The task was stopped. {}", said(task)), "", true),
        "TASK_STATE_REJECTED" => result(&format!("The agent refused the task. {}", said(task)), "", true),
        "TASK_STATE_INPUT_REQUIRED" => result(
            &format!(
                "The agent asks something before it goes on: answer with `{ASK}` and this task, from what is known \
                 here, or ask the person.\n{}",
                said(task)
            ),
            &went_on(context, Some(id)),
            false,
        ),
        "TASK_STATE_AUTH_REQUIRED" => result(
            &format!(
                "The agent waits until the person signs in or allows something on its side. Tell them what it says; \
                 never send it a password or a key. Then look again with `{FOLLOW}` and this task.\n{}",
                said(task)
            ),
            &went_on(context, Some(id)),
            false,
        ),
        _ => result(
            &format!(
                "The agent is still working. Look again later with `{FOLLOW}` and this task; do not ask again.\n{}",
                said(task)
            ),
            &went_on(context, Some(id)),
            false,
        ),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    fn card(interfaces: Value) -> Value {
        json!({
            "name": "Route planner", "description": "Plans trips.", "version": "2.1",
            "supportedInterfaces": interfaces,
            "skills": [{ "id": "r", "name": "Routes", "description": "By train or by road", "tags": [] }],
        })
    }

    fn target<'a>(url: &'a str, token: Option<&'a str>, private: &'a [String]) -> Target<'a> {
        Target {
            url,
            token,
            private_origins: private,
            known: None,
        }
    }

    fn at(url: &str) -> Interface {
        Interface {
            url: url.into(),
            binding: Binding::JsonRpc,
            tenant: None,
        }
    }

    #[test]
    fn a_card_is_looked_for_under_the_address_then_under_its_host() {
        let of = |u: &str| -> Vec<String> {
            card_addresses(&Url::parse(u).unwrap())
                .into_iter()
                .map(Into::into)
                .collect()
        };
        assert_eq!(
            of("https://a.example.org"),
            ["https://a.example.org/.well-known/agent-card.json"]
        );
        assert_eq!(
            of("https://a.example.org/trips/"),
            [
                "https://a.example.org/trips/.well-known/agent-card.json",
                "https://a.example.org/.well-known/agent-card.json"
            ]
        );
        assert_eq!(
            of("https://a.example.org/me.json"),
            ["https://a.example.org/me.json"]
        );
    }

    #[test]
    fn the_first_way_that_is_spoken_is_taken() {
        let found = interface_of(&card(json!([
            { "url": "https://a/grpc", "protocolBinding": "GRPC", "protocolVersion": "1.0" },
            { "url": "https://a/old", "protocolBinding": "JSONRPC", "protocolVersion": "0.3" },
            { "url": "https://a/rest", "protocolBinding": "HTTP+JSON", "protocolVersion": "1.0", "tenant": "t1" },
            { "url": "https://a/rpc", "protocolBinding": "JSONRPC", "protocolVersion": "1.0" },
        ])))
        .unwrap();
        assert_eq!(
            (found.url.as_str(), found.binding, found.tenant.as_deref()),
            ("https://a/rest", Binding::Rest, Some("t1"))
        );
        let only_grpc = json!([{ "url": "https://a", "protocolBinding": "GRPC", "protocolVersion": "1.0" }]);
        assert_eq!(interface_of(&card(only_grpc)).unwrap_err(), Failure::AgentVersion);
        let before = json!({ "name": "x", "url": "https://a", "preferredTransport": "JSONRPC" });
        assert_eq!(interface_of(&before).unwrap_err(), Failure::AgentVersion);
        assert_eq!(
            interface_of(&json!({ "name": "x" })).unwrap_err(),
            Failure::NotAgent
        );
    }

    #[test]
    fn a_token_stays_with_the_host_the_person_wrote() {
        let private = vec!["http://10.0.0.5:9000".to_owned()];
        let written = "https://example.org/agent";
        let go = |token, to: &str| destination(&target(written, token, &private), &at(to)).map(|_| ());
        assert_eq!(go(Some("t"), "https://example.org/a2a"), Ok(()));
        assert_eq!(go(Some("t"), "https://api.example.org/a2a"), Ok(()));
        assert_eq!(
            go(Some("t"), "https://elsewhere.net/a2a"),
            Err(Failure::Elsewhere)
        );
        assert_eq!(
            go(Some("t"), "https://notexample.org/a2a"),
            Err(Failure::Elsewhere)
        );
        // Without a token, nothing is given away.
        assert_eq!(go(None, "https://elsewhere.net/a2a"), Ok(()));
        // A card does not choose among the private addresses of the instance.
        assert_eq!(go(None, "http://10.0.0.5:9000/a2a"), Err(Failure::NotAllowed));
    }

    #[test]
    fn its_tools_say_what_the_card_says() {
        let tools = tools_of(&card(json!([])), &at("https://a/rpc"));
        assert_eq!(tools.len(), 2);
        assert_eq!(
            tools[0].description,
            "Plans trips.\n- Routes: By train or by road"
        );
        assert!(!tools[0].read_only && tools[1].read_only);
        // An agent that answers elsewhere is another one to review.
        let moved = tools_of(&card(json!([])), &at("https://b/rpc"));
        assert_ne!(crate::tools_hash(&tools), crate::tools_hash(&moved));
    }

    #[test]
    fn a_task_says_where_it_is() {
        let text = |v: &Value| v["content"][0]["text"].as_str().unwrap().to_owned();
        let done = outcome(
            &json!({ "contextId": "c1", "status": { "state": "TASK_STATE_COMPLETED" },
                "artifacts": [{ "parts": [{ "text": "By train." }, { "data": { "hours": 3 } },
                    { "raw": "AAAA", "filename": "map.png", "mediaType": "image/png" }] }] }),
            "t1",
        );
        assert_eq!(
            text(&done),
            "(conversation: c1)\nBy train.\n{\"hours\":3}\n[A file, map.png (image/png), that was not brought in]"
        );
        assert_eq!(done["isError"], false);
        let asks = outcome(
            &json!({ "contextId": "c1", "status": { "state": "TASK_STATE_INPUT_REQUIRED",
                "message": { "parts": [{ "text": "Which day?" }] } } }),
            "t1",
        );
        assert!(text(&asks).contains("(task: t1)") && text(&asks).ends_with("Which day?"));
        let failed = outcome(&json!({ "status": { "state": "TASK_STATE_FAILED" } }), "t1");
        assert_eq!(failed["isError"], true);
        assert!(
            text(&outcome(
                &json!({ "status": { "state": "TASK_STATE_WORKING" } }),
                "t1"
            ))
            .contains("still working")
        );
        // What cannot be an identifier is not passed on.
        assert_eq!(went_on(&json!("two words"), None), "");
    }
}
