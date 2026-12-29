//! The MCP servers a person connected, seen from the conversation (ADR-0185).
//!
//! - `list_mcp_servers` says which there are and whether each works;
//! - `connect_mcp_server` proposes one that has an address: nothing is sent to it before the person
//!   connects it from the card under the answer, where they sign in or type its token;
//! - `update_mcp_server` renames one or turns it off or on, `check_mcp_server` reaches it again, and
//!   `remove_mcp_server` forgets it, after asking.
//!
//! The tools of the servers themselves are in [`super::mcp`]. These names never begin with `mcp_`: that
//! is how a server's own tools are told apart.

use std::sync::{Arc, LazyLock};
use std::time::Duration;

use bragnan_core::error::Error;
use bragnan_db::{Tx, db_err, sqlx};
use bragnan_mcp::servers::{self, Proposal, Server, Update};
use bragnan_providers::BoxFuture;
use serde_json::{Value, json};

use super::mcp::McpAccess;
use super::{Effect, Risk, Subject, Tool, ToolCtx, ToolDef, ToolError, ToolOutput};

pub const LIST: &str = "list_mcp_servers";
pub const CONNECT: &str = "connect_mcp_server";
pub const UPDATE: &str = "update_mcp_server";
pub const CHECK: &str = "check_mcp_server";
pub const REMOVE: &str = "remove_mcp_server";

pub fn all(access: McpAccess) -> Vec<Arc<dyn Tool>> {
    let access = Arc::new(access);
    vec![
        Arc::new(ListTool),
        Arc::new(ConnectTool(access.clone())),
        Arc::new(UpdateTool),
        Arc::new(CheckTool(access.clone())),
        Arc::new(RemoveTool(access)),
    ]
}

fn text<'a>(args: &'a Value, key: &str) -> Option<&'a str> {
    args.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

fn subject(s: &Server) -> Option<Subject> {
    Subject::new("mcp", s.id)
}

fn screen() -> &'static str {
    bragnan_core::app_links::section("mcp").unwrap_or("/account")
}

/// A refused field, in words the model can act on.
fn explain(e: Error) -> ToolError {
    let Some(f) = e.fields.first() else {
        return e.into();
    };
    ToolError::Invalid(match (f.field.as_str(), f.code.as_str()) {
        ("url", "already_connected") => "This server is already connected: see list_mcp_servers.".into(),
        ("url", "too_many") => format!(
            "The person has {} servers, the most there can be: one has to be removed first.",
            servers::MAX_SERVERS
        ),
        ("url", _) => "url must be the server's Streamable HTTP address, https, without a query string or a \
                       key in it."
            .into(),
        (field, code) => format!("{field}: {}", code.replace('_', " ")),
    })
}

/// The server the assistant names, by its short name or the name the person sees.
async fn named(ctx: &ToolCtx, args: &Value) -> Result<Server, ToolError> {
    let name = text(args, "server").unwrap_or_default();
    let mut tx = ctx.db.scoped(ctx.scope).await?;
    let all = servers::list(&mut tx).await?;
    tx.commit().await.map_err(db_err)?;
    let names: Vec<String> = all.iter().map(|s| s.slug.clone()).collect();
    all.into_iter()
        .find(|s| s.slug.eq_ignore_ascii_case(name) || s.name.to_lowercase() == name.to_lowercase())
        .ok_or_else(|| {
            ToolError::Invalid(if names.is_empty() {
                "No MCP server is connected.".into()
            } else {
                format!(
                    "No MCP server is named {name}. The names are: {}.",
                    names.join(", ")
                )
            })
        })
}

/// A server that still waits for the person's decision is neither reached nor changed.
fn approved(s: &Server) -> Result<(), ToolError> {
    if s.proposal.is_none() {
        return Ok(());
    }
    Err(ToolError::Invalid(format!(
        "{} waits for the person: they connect it from the card under your answer or in [MCP servers]({}). \
         Tell them, and do not try again before.",
        s.name,
        screen()
    )))
}

/// Where a server stands, for the model.
fn state(s: &Server) -> String {
    let status = match s.status.as_str() {
        _ if s.proposal.is_some() => "proposed: waits for the person to connect it",
        _ if !s.enabled => "off",
        "ok" if s.sign_in_offered => {
            "works without an account; some of its tools need the person to sign in, with the button on the screen"
        }
        "ok" => "works",
        "review" => {
            "works; it changed its tools, and the new ones wait for the person to accept them on the screen"
        }
        "sign_in" | "unauthorized" => "the person has to sign in again on the screen",
        "unreachable" | "timeout" => "could not be reached at the last check",
        _ => "had a problem at the last check; the screen says which",
    };
    let tools = s.usable_tools().count();
    let kind = if s.is_agent() {
        ", an agent outside Bragnan"
    } else {
        ""
    };
    format!(
        "- {} (server: {}{kind}): {status}; {tools} tools in use",
        s.name, s.slug
    )
}

// ── list_mcp_servers ─────────────────────────────────────────────────────────

struct ListTool;

static LIST_DEF: LazyLock<ToolDef> = LazyLock::new(|| ToolDef {
    name: LIST,
    title: "List MCP servers",
    description: "Lists the MCP servers the person connected: whether each one works, is off or waits for \
                  them, and how many of its tools you have. Contacts none of them.",
    parameters: json!({ "type": "object", "properties": {}, "additionalProperties": false }),
    effect: Effect::Read,
    risk: Risk::Low,
    timeout: Duration::from_secs(10),
    internal: false,
    core: false,
});

impl Tool for ListTool {
    fn def(&self) -> &ToolDef {
        &LIST_DEF
    }

    fn call(&self, ctx: ToolCtx, _args: Value) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let mut tx = ctx.db.scoped(ctx.scope).await?;
            let all = servers::list(&mut tx).await?;
            tx.commit().await.map_err(db_err)?;
            let content = if all.is_empty() {
                format!(
                    "No MCP server is connected. You can propose one with {CONNECT}; the screen is [MCP \
                     servers]({}).",
                    screen()
                )
            } else {
                let lines: Vec<String> = all.iter().map(state).collect();
                format!("{}\nThe screen is [MCP servers]({}).", lines.join("\n"), screen())
            };
            Ok(ToolOutput {
                content,
                summary: said!("{n} MCP servers.", n = all.len()),
                subject: None,
            })
        })
    }
}

// ── connect_mcp_server ───────────────────────────────────────────────────────

struct ConnectTool(Arc<McpAccess>);

static CONNECT_DEF: LazyLock<ToolDef> = LazyLock::new(|| ToolDef {
    name: CONNECT,
    title: "Propose an MCP server to connect",
    description: "Proposes to connect an MCP server, so that you get its tools. Take its Streamable HTTP \
                  address from the service's official documentation. Nothing is contacted: under your answer \
                  the person sees the address and why, connects it with one click and signs in there, or \
                  types its token. Never ask for a token in the conversation. A server that is a program to \
                  start, or an agent outside Bragnan (A2A), is added by the person on the screen.",
    parameters: json!({
        "type": "object",
        "properties": {
            "name": { "type": "string", "minLength": 1, "maxLength": 80, "description": "The service's name, as people write it" },
            "url": { "type": "string", "minLength": 8, "maxLength": 2000, "description": "The server's address, for example https://mcp.example.com/mcp" },
            "reason": { "type": "string", "minLength": 1, "maxLength": 500, "description": "One sentence for the person, in their language: what it brings them" }
        },
        "required": ["name", "url", "reason"],
        "additionalProperties": false
    }),
    effect: Effect::Write,
    risk: Risk::Low,
    timeout: Duration::from_secs(15),
    internal: false,
    core: false,
});

/// Tells the person that a server waits for them, in their language.
async fn notify_proposed(tx: &mut Tx, ctx: &ToolCtx, s: &Server) -> Result<(), Error> {
    let locale: String = sqlx::query_scalar("SELECT locale FROM users WHERE id = $1")
        .bind(ctx.scope.user_id)
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)?;
    let t = bragnan_notify::text::texts(&locale);
    bragnan_notify::notify(
        tx,
        bragnan_notify::New {
            user_id: ctx.scope.user_id,
            kind: "approval.mcp",
            title: bragnan_notify::text::fill(t.api_title, &[("name", &s.name)]),
            body: Some(t.mcp_body.into()),
            subject: json!({ "kind": "mcp", "id": s.id }),
            priority: bragnan_notify::Priority::High,
            group_key: Some(format!("mcp:{}", s.id)),
            dedup_key: Some(servers::told(s.id)),
        },
    )
    .await?;
    Ok(())
}

impl Tool for ConnectTool {
    fn def(&self) -> &ToolDef {
        &CONNECT_DEF
    }

    fn call(&self, ctx: ToolCtx, args: Value) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let proposal = Proposal {
                reason: text(&args, "reason").unwrap_or_default().to_owned(),
                outside: ctx.outside,
            };
            let (name, url) = (
                text(&args, "name").unwrap_or_default(),
                text(&args, "url").unwrap_or_default(),
            );
            let mut tx = ctx.db.scoped(ctx.scope).await?;
            let (s, new) =
                servers::propose(&mut tx, ctx.scope, name, url, &proposal, &self.0.private_origins)
                    .await
                    .map_err(explain)?;
            if new {
                notify_proposed(&mut tx, &ctx, &s).await?;
            }
            tx.commit().await.map_err(db_err)?;
            Ok(ToolOutput {
                content: format!(
                    "Proposed to connect {} ({}). Under your answer, the person sees a card where they connect \
                     it or decline; the same is in [MCP servers]({}). Tell them so, with that link. Its tools \
                     are yours from their next message after that, not in this request.",
                    s.name,
                    s.url.as_deref().unwrap_or_default(),
                    screen()
                ),
                summary: said!("Proposed to connect {name}.", name = s.name),
                subject: subject(&s),
            })
        })
    }
}

// ── update_mcp_server ────────────────────────────────────────────────────────

struct UpdateTool;

fn server_property() -> Value {
    json!({ "type": "string", "minLength": 1, "maxLength": 80, "description": "Its name in list_mcp_servers" })
}

static UPDATE_DEF: LazyLock<ToolDef> = LazyLock::new(|| ToolDef {
    name: UPDATE,
    title: "Change an MCP server",
    description: "Renames an MCP server the person connected, or turns it off or on again. Its address does \
                  not change: propose the other one and remove this one. Its token, its sign-in and which of \
                  its tools are used are changed by the person on the screen.",
    parameters: json!({
        "type": "object",
        "properties": {
            "server": server_property(),
            "name": { "type": "string", "minLength": 1, "maxLength": 80, "description": "Its new name" },
            "enabled": { "type": "boolean", "description": "Turn it off, or on again" }
        },
        "required": ["server"],
        "additionalProperties": false
    }),
    effect: Effect::Write,
    risk: Risk::Low,
    timeout: Duration::from_secs(10),
    internal: false,
    core: false,
});

impl Tool for UpdateTool {
    fn def(&self) -> &ToolDef {
        &UPDATE_DEF
    }

    fn call(&self, ctx: ToolCtx, args: Value) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let (name, enabled) = (text(&args, "name"), args["enabled"].as_bool());
            if name.is_none() && enabled.is_none() {
                return Err(ToolError::Invalid("Nothing to change was given.".into()));
            }
            let s = named(&ctx, &args).await?;
            approved(&s)?;
            let change = Update {
                name: name.map(str::to_owned),
                enabled,
                ..Update::default()
            };
            let mut tx = ctx.db.scoped(ctx.scope).await?;
            let s = servers::update(&mut tx, &ctx.envelope, ctx.scope, "agent", s.id, change)
                .await
                .map_err(explain)?;
            tx.commit().await.map_err(db_err)?;
            Ok(ToolOutput {
                content: format!("Changed.\n{}", state(&s)),
                summary: said!("Changed the MCP server {name}.", name = s.name),
                subject: subject(&s),
            })
        })
    }
}

// ── check_mcp_server ─────────────────────────────────────────────────────────

struct CheckTool(Arc<McpAccess>);

static CHECK_DEF: LazyLock<ToolDef> = LazyLock::new(|| ToolDef {
    name: CHECK,
    title: "Check an MCP server",
    description: "Reaches an MCP server the person connected and says whether it works and whether its tools \
                  changed. For one that fails, or whose new tools are missing.",
    parameters: json!({
        "type": "object",
        "properties": { "server": server_property() },
        "required": ["server"],
        "additionalProperties": false
    }),
    effect: Effect::Read,
    risk: Risk::Low,
    // A sign-in renewed, then the check itself (20 s).
    timeout: Duration::from_secs(45),
    internal: false,
    core: false,
});

impl Tool for CheckTool {
    fn def(&self) -> &ToolDef {
        &CHECK_DEF
    }

    fn call(&self, ctx: ToolCtx, args: Value) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let s = named(&ctx, &args).await?;
            approved(&s)?;
            if s.url.is_none() {
                return Err(ToolError::Invalid(format!(
                    "{} is a program: the person checks it in [MCP servers]({}).",
                    s.name,
                    screen()
                )));
            }
            if s.is_agent() && !self.0.agents {
                return Err(ToolError::Invalid(format!(
                    "{} is an agent outside Bragnan, and this instance has them turned off.",
                    s.name
                )));
            }
            let (found, offered) = servers::check_address(
                &ctx.db,
                &ctx.envelope,
                &self.0.oauth,
                ctx.scope,
                &s,
                &self.0.private_origins,
            )
            .await?;
            let outcome = found.as_ref().map(|(info, tools)| (info, tools.as_slice()));
            let mut tx = ctx.db.scoped(ctx.scope).await?;
            if found.is_ok() {
                servers::offer_sign_in(&mut tx, s.id, offered).await?;
            }
            let s = servers::record_check(&mut tx, s.id, outcome).await?;
            tx.commit().await.map_err(db_err)?;
            Ok(ToolOutput {
                content: format!("{}\nThe screen is [MCP servers]({}).", state(&s), screen()),
                summary: said!("Checked the MCP server {name}.", name = s.name),
                subject: subject(&s),
            })
        })
    }
}

// ── remove_mcp_server ────────────────────────────────────────────────────────

struct RemoveTool(Arc<McpAccess>);

static REMOVE_DEF: LazyLock<ToolDef> = LazyLock::new(|| ToolDef {
    name: REMOVE,
    title: "Remove an MCP server",
    description: "Removes an MCP server the person connected, with its token. Only when they ask for it; to \
                  pause one, turn it off with update_mcp_server.",
    parameters: json!({
        "type": "object",
        "properties": { "server": server_property() },
        "required": ["server"],
        "additionalProperties": false
    }),
    effect: Effect::Write,
    risk: Risk::Sensitive,
    timeout: Duration::from_secs(10),
    internal: false,
    core: false,
});

impl Tool for RemoveTool {
    fn def(&self) -> &ToolDef {
        &REMOVE_DEF
    }

    fn approval_about<'a>(&'a self, ctx: &'a ToolCtx, args: &'a Value) -> BoxFuture<'a, Option<String>> {
        Box::pin(async move { named(ctx, args).await.ok().map(|s| s.name) })
    }

    fn call(&self, ctx: ToolCtx, args: Value) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let s = named(&ctx, &args).await?;
            let mut tx = ctx.db.scoped(ctx.scope).await?;
            servers::delete(&mut tx, ctx.scope, "agent", s.id).await?;
            bragnan_notify::follow::settled(&mut tx, &servers::told(s.id)).await?;
            tx.commit().await.map_err(db_err)?;
            // Its sign-in is of no use any more: revoked at the service when it can, as from the screen.
            if let Some(c) = s.oauth_connection_id
                && let Err(e) =
                    bragnan_oauth::connections::remove(&ctx.db, &ctx.envelope, &self.0.oauth, ctx.scope, c)
                        .await
            {
                tracing::warn!(error = %e.message, "the sign-in of a removed MCP server was not removed");
            }
            Ok(ToolOutput {
                content: format!("Removed {}.", s.name),
                summary: said!("Removed the MCP server {name}.", name = s.name),
                subject: None,
            })
        })
    }
}
