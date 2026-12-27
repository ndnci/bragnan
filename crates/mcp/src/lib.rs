//! The Model Context Protocol (C-003, ADR-0023).
//!
//! - [`client`]: Bragnan as an MCP client over Streamable HTTP. A person connects their assistant
//!   to MCP servers; the tools they reviewed become agent tools (`bragnan_agent::tools::mcp`).
//! - [`servers`]: the servers a person added (row-level security), with the sealed token and the
//!   accepted tool definitions. A server that changes its tools needs a new review.
//! - [`modern`]: what the revision 2026-07-28 changed (ADR-0164). Both kinds of servers, and of clients, are
//!   served.
//! - [`screens`]: the pages a server shows its results in (MCP Apps, ADR-0165).
//! - [`a2a`]: agents outside Bragnan, spoken to over A2A and kept like servers (ADR-0214).
//! - [`protocol`]: the JSON-RPC messages both sides use. Bragnan's own MCP endpoint is served by
//!   the API (`/api/v1/mcp`).
//!
//! Every request goes through the egress guard; tokens only travel in the `Authorization` header.

pub mod a2a;
pub mod client;
pub mod events;
pub mod modern;
pub mod protocol;
pub mod screens;
pub mod servers;
#[cfg(feature = "testing")]
pub mod testing;
#[cfg(feature = "testing")]
pub mod testing_agent;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Protocol revisions with a handshake this implementation speaks, newest first. Those without one are
/// [`modern::MODERN`].
pub const PROTOCOL_VERSIONS: &[&str] = &["2025-11-25", "2025-06-18", "2025-03-26"];
/// Tools taken from one server.
pub const MAX_TOOLS: usize = 200;
/// Longest tool description kept (longer ones are cut).
pub const MAX_DESCRIPTION: usize = 2000;

/// A tool as a server described it, once checked. This is what the person reviews and what the
/// agent is given; a server cannot change it without a new review.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
#[schema(as = McpTool)]
pub struct ToolInfo {
    /// The name the server uses.
    pub name: String,
    pub title: Option<String>,
    pub description: String,
    #[schema(value_type = Object)]
    pub input_schema: serde_json::Value,
    #[schema(value_type = Option<Object>)]
    pub output_schema: Option<serde_json::Value>,
    /// The server says the tool only reads (a hint: shown to the person, who decides).
    pub read_only: bool,
    /// The tool may destroy data: the server says so, or says nothing.
    pub destructive: bool,
    /// What the server itself says of it; `None` when it was read before this was kept. It is no part of what the
    /// person reviews: [`tools_hash`] leaves it out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub says_destructive: Option<bool>,
    /// The page the server shows its result in (`ui://…`, ADR-0165).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub screen: Option<String>,
    /// Who the server made it for, when it is not for both.
    #[serde(default, skip_serializing_if = "Audience::is_both")]
    pub audience: Audience,
    /// Where it is called, for an agent outside: what its card said when the person accepted it (ADR-0214).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<a2a::Interface>,
}

/// Who may call a tool of a server that has screens.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = McpToolAudience)]
pub enum Audience {
    #[default]
    Both,
    /// The assistant alone.
    Assistant,
    /// The screens of its server alone: the assistant never sees it.
    Screens,
}

impl Audience {
    pub fn is_both(&self) -> bool {
        *self == Self::Both
    }
}

/// Stable fingerprint of a list of tools, to notice when a server changes them.
pub fn tools_hash(tools: &[ToolInfo]) -> String {
    let mut sorted: Vec<ToolInfo> = tools
        .iter()
        .map(|t| ToolInfo {
            says_destructive: None,
            ..t.clone()
        })
        .collect();
    sorted.sort_by(|a, b| a.name.cmp(&b.name));
    let bytes = serde_json::to_vec(&sorted).unwrap_or_default();
    Sha256::digest(&bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// `a-z0-9`, at most 16 characters, from a server's name (`"My Notes!"` → `mynotes`).
pub fn slug_of(name: &str) -> String {
    let s: String = name
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .take(16)
        .collect();
    if s.is_empty() { "server".into() } else { s }
}

/// The agent's name for a server's tool: `mcp_<slug>_<tool>`, `[a-z0-9_]`, at most 64 characters.
pub fn agent_tool_name(slug: &str, tool: &str) -> String {
    let mut out = format!("mcp_{slug}_");
    for c in tool.chars() {
        if out.len() >= 64 {
            break;
        }
        out.push(if c.is_ascii_alphanumeric() {
            c.to_ascii_lowercase()
        } else {
            '_'
        });
    }
    out
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn what_a_server_says_of_destroying_is_no_change_of_its_tools() {
        let list = |hint: serde_json::Value| {
            let tool = serde_json::json!({ "name": "wipe", "inputSchema": { "type": "object" }, "annotations": hint });
            protocol::tool_info(&tool).unwrap()
        };
        let silent = list(serde_json::json!({}));
        let says = list(serde_json::json!({ "destructiveHint": true }));
        assert!(silent.destructive && says.destructive);
        assert_eq!(
            (silent.says_destructive, says.says_destructive),
            (Some(false), Some(true))
        );
        // Read before it was kept: the same tool, with nothing to review.
        let before = ToolInfo {
            says_destructive: None,
            ..says.clone()
        };
        assert_eq!(tools_hash(&[before]), tools_hash(&[says]));
    }

    #[test]
    fn names_for_the_agent() {
        assert_eq!(slug_of("My Notes!"), "mynotes");
        assert_eq!(slug_of("élan"), "lan");
        assert_eq!(slug_of("!!!"), "server");
        assert_eq!(slug_of("a very long server name here"), "averylongservern");
        assert_eq!(
            agent_tool_name("notes", "Search.Notes-v2"),
            "mcp_notes_search_notes_v2"
        );
        assert_eq!(agent_tool_name("x", &"a".repeat(100)).len(), 64);
    }

    #[test]
    fn the_hash_ignores_order_but_not_content() {
        let t = |name: &str, d: &str| ToolInfo {
            name: name.into(),
            title: None,
            description: d.into(),
            input_schema: serde_json::json!({"type": "object"}),
            output_schema: None,
            read_only: true,
            destructive: false,
            says_destructive: None,
            screen: None,
            audience: Audience::Both,
            agent: None,
        };
        let a = vec![t("a", "x"), t("b", "y")];
        let b = vec![t("b", "y"), t("a", "x")];
        assert_eq!(tools_hash(&a), tools_hash(&b));
        assert_ne!(tools_hash(&a), tools_hash(&[t("a", "x"), t("b", "changed")]));
        // A tool without a screen is written as before there were any: nobody has to review it again.
        let written = serde_json::to_value(&a[0]).unwrap();
        assert!(written.get("screen").is_none() && written.get("audience").is_none());
        assert!(written.get("agent").is_none());
    }
}
