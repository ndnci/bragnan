//! Agent tools (ADR-0009).
//!
//! A [`Tool`] declares what it does ([`Effect`]), how risky it is ([`Risk`]), its JSON Schema
//! arguments and a timeout. The executor validates arguments against the schema, asks the policy
//! engine ([`crate::policy`]) before every call, runs the tool with a timeout and cancellation, and
//! records the result on the tool step so a crash never replays a finished call.
//!
//! Calls with an external effect receive an idempotency key (`run_id:call_id`) that they must pass
//! to the outside system when it supports one; [`Tool::reconcile`] lets a tool find out after a
//! crash whether an interrupted call took effect. When it cannot tell, the call is `uncertain` and
//! is never retried automatically.

pub mod about;
pub mod addresses;
pub mod apis;
pub mod app_catalog;
pub mod app_drafts;
pub mod app_pages;
pub mod apps;
pub mod automation_changes;
pub mod automation_scripts;
pub mod automations;
mod away;
pub mod bank;
pub mod browser;
pub mod builtin;
pub mod calendar;
pub mod code;
pub mod computer;
pub mod contacts;
pub mod copies;
pub mod credentials;
pub mod documents;
pub mod drives;
pub mod features;
pub mod files;
pub mod finish_later;
pub mod github;
pub mod goals;
pub mod health_data;
pub mod homes;
pub mod import_work;
pub mod instance_settings;
pub mod mail;
pub mod mcp;
pub mod mcp_servers;
pub mod media;
pub mod meetings;
pub mod memory;
pub mod my_browser;
pub mod my_phone;
pub mod needs;
pub mod notes;
pub mod office;
pub mod old_server;
pub mod packs;
pub mod pages;
pub mod papers;
pub mod phone;
pub mod places;
pub mod propose;
pub mod reminders;
pub mod research;
pub mod robots;
pub mod service_events;
pub mod settings;
pub mod show;
pub mod skill_catalog;
pub mod skill_scripts;
pub mod skills;
pub mod spaces;
pub mod tables;
pub mod tasks;
pub mod teaching;
pub mod things;
pub mod tidy_files;
pub mod training;
pub mod views;
pub mod virtual_cards;
pub mod web;
pub mod workshop;
pub mod write_file;

use crate::said::Said;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use bragnan_core::access::Capabilities;
use bragnan_core::blocks::Blocked;
use bragnan_core::config::{Filing, Learning, LearningRule};
use bragnan_core::error::Error;
use bragnan_db::{Db, Scope};
use bragnan_providers::{BoxFuture, ToolSpec};
use serde::Serialize;
use serde_json::Value;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::missing::Missing;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Effect {
    /// Reads data; can be re-run safely.
    Read,
    /// Changes data inside Bragnan (transactional).
    Write,
    /// Acts outside Bragnan (sends, books, pays...): needs idempotency or reconciliation.
    External,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Risk {
    /// Allowed by default.
    Low,
    /// Asks the user by default; the user may grant it for a day or permanently.
    Sensitive,
    /// Asks the user every time; no lasting grant is possible.
    Critical,
}

impl Risk {
    pub fn as_str(self) -> &'static str {
        match self {
            Risk::Low => "low",
            Risk::Sensitive => "sensitive",
            Risk::Critical => "critical",
        }
    }
}

#[derive(Debug, Clone)]
pub struct ToolDef {
    /// `[a-z0-9_]{1,64}`, unique.
    pub name: &'static str,
    /// Shown to the model.
    pub description: &'static str,
    /// Short label for people (Activity, approvals).
    pub title: &'static str,
    /// JSON Schema of the arguments (an object schema).
    pub parameters: Value,
    pub effect: Effect,
    pub risk: Risk,
    pub timeout: Duration,
    /// Executed by the loop itself (plan, delegation): always available, never asks.
    pub internal: bool,
    /// Always offered to the model; other tools are offered when relevant to the request, or
    /// found with `find_tools` (see [`crate::toolset`]).
    pub core: bool,
}

impl ToolDef {
    pub fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: self.name.into(),
            description: self.description.into(),
            parameters: self.parameters.clone(),
        }
    }
}

/// What a call found, as data, for who asked for it: the program of an automation reads fields, not sentences (ADR-0290).
#[derive(Clone, Default)]
pub struct Plain(Option<Arc<std::sync::Mutex<Option<Value>>>>);

impl Plain {
    /// For a caller that wants it.
    pub fn wanted() -> Self {
        Self(Some(Arc::default()))
    }

    /// Given by the tool. Nothing is made when nobody wants it.
    pub fn give(&self, data: impl FnOnce() -> Value) {
        if let Some(place) = &self.0 {
            *place.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(data());
        }
    }

    pub fn take(&self) -> Option<Value> {
        let place = self.0.as_ref()?;
        place
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take()
    }
}

/// Everything a tool may use. The database handle is always used inside the user's scope (RLS).
#[derive(Clone)]
pub struct ToolCtx {
    pub db: Db,
    pub scope: Scope,
    pub run_id: Uuid,
    pub step_id: Uuid,
    /// Stable across retries of the same call: `run_id:call_id`.
    pub idempotency_key: String,
    pub cancel: CancellationToken,
    /// The instance's embedder for memory search, when vectors are available.
    pub embedder: Option<bragnan_memory::embed::SharedEmbedder>,
    /// Opens vault items for the secret broker (never given to the model).
    pub envelope: bragnan_vault::Envelope,
    /// Whether the request has read outside content. Only looked up for the tools that say they mind
    /// it ([`Tool::minds_outside_content`]).
    pub outside: bool,
    /// Where the call puts what it found, as data.
    pub plain: Plain,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ToolOutput {
    /// Given back to the model (bounded by the executor).
    pub content: String,
    /// Public, factual one-liner for Activity, said in the language of the person.
    pub summary: Said,
    /// What the call created or changed, so the person can open it from the result.
    pub subject: Option<Subject>,
}

/// Something in Bragnan a tool call is about: `task`, `automation`, `file`, `person`, `app`,
/// `skill`… with its id, as notifications name what they are about.
#[derive(Debug, Clone, PartialEq, Serialize, serde::Deserialize)]
pub struct Subject {
    pub kind: String,
    pub id: String,
}

impl Subject {
    pub fn new(kind: &str, id: impl ToString) -> Option<Self> {
        Some(Self {
            kind: kind.to_owned(),
            id: id.to_string(),
        })
    }
}

/// One thing that a request for approval shows: the name of an argument, which the app translates when it
/// knows it (`run.approval.fields`), and its value.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, serde::Deserialize)]
pub struct Shown {
    pub name: String,
    pub text: String,
    /// The language of a text that is code: shown as such, whole.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
}

impl Shown {
    pub fn text(name: &str, text: impl Into<String>) -> Self {
        Self {
            name: name.to_owned(),
            text: text.into(),
            code: None,
        }
    }

    /// JSON written over several lines.
    pub fn json(name: &str, value: &Value) -> Self {
        Self {
            name: name.to_owned(),
            text: serde_json::to_string_pretty(value).unwrap_or_default(),
            code: Some("json".into()),
        }
    }

    /// A value as a person reads it: a list of words on one line, an object or a text that holds one as
    /// JSON, a text as it is.
    pub fn value(name: &str, value: &Value) -> Self {
        let plain = |v: &Value| !v.is_object() && !v.is_array();
        match value {
            Value::String(s) => match serde_json::from_str::<Value>(s) {
                Ok(inside) if !plain(&inside) => Self::json(name, &inside),
                _ => Self::text(name, s.clone()),
            },
            Value::Array(all) if all.iter().all(plain) => {
                let words = all.iter().map(|v| Self::value(name, v).text).collect::<Vec<_>>();
                Self::text(name, words.join(", "))
            }
            v if plain(v) => Self::text(name, v.to_string()),
            v => Self::json(name, v),
        }
    }
}

/// A call refused before it is put to anyone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refusal {
    /// Shown with the step.
    pub summary: &'static str,
    /// What the model is told.
    pub told: String,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ToolError {
    /// The arguments or the request are wrong: the model may correct itself.
    Invalid(String),
    /// The tool failed; the message is safe to show and to give to the model.
    Failed(String),
    /// Something the person can act on is in the way: the same, and what it is, for a card under the answer.
    Blocked(String, Subject),
    /// What it needs is off, not set up or not connected: the model is told how to get it (ADR-0141).
    Missing(Missing),
    /// Something is full: the model is told what can be done, and the step shows it (ADR-0142).
    Full(String, Blocked),
    /// The service asks the person something first: the call is made again with the answer (ADR-0164).
    Asks(Box<ServerAsks>),
}

/// What a service asks during a call.
#[derive(Debug, Clone, PartialEq)]
pub struct ServerAsks {
    pub asks: crate::asks::Asks,
    /// The service's own, given back with the answer.
    pub state: Option<String>,
}

impl ToolError {
    /// What is shown with the step.
    pub fn shown(&self) -> &str {
        match self {
            Self::Invalid(m) | Self::Failed(m) | Self::Blocked(m, _) | Self::Full(m, _) => m,
            Self::Missing(m) => m.why(),
            Self::Asks(a) if a.asks.phone.is_some() => "It asks you on your phone first.",
            Self::Asks(_) => "The service asks you something first.",
        }
    }

    /// What it is about, for the card under the answer.
    pub fn into_subject(self) -> Option<Subject> {
        match self {
            Self::Blocked(_, subject) => Some(subject),
            _ => None,
        }
    }

    /// What the model is told.
    pub fn told(&self) -> String {
        match self {
            Self::Invalid(m) | Self::Failed(m) | Self::Blocked(m, _) => m.clone(),
            Self::Missing(m) => m.told(),
            Self::Asks(a) if a.asks.phone.is_some() => {
                "Only the person can answer this, on their phone, and nobody can be asked from here.".into()
            }
            Self::Asks(_) => {
                "The service asks the user something first, which cannot be answered from here. \
                              Nothing was done."
                    .into()
            }
            Self::Full(m, b) => format!("{m} {}", b.told()),
        }
    }

    /// What is full, when that is why.
    pub fn blocked(&self) -> Option<Blocked> {
        match self {
            Self::Full(_, b) => Some(b.clone()),
            _ => None,
        }
    }
}

impl From<Error> for ToolError {
    fn from(e: Error) -> Self {
        match e.blocked {
            Some(b) => Self::Full(e.message, *b),
            None => Self::Failed(e.message),
        }
    }
}

/// A service the person connected, for the card that asks about one of its tools (ADR-0225).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Service {
    pub id: Uuid,
    pub name: String,
    /// The service itself says that this tool destroys something, or it is not known whether it does: "always,
    /// everything of this service" does not cover it.
    pub destroys: bool,
}

pub trait Tool: Send + Sync {
    fn def(&self) -> &ToolDef;

    /// The service the person connected that this tool belongs to: they may allow its calls for longer, even those
    /// that ask every time (ADR-0225). Default: none, a tool of Bragnan.
    fn service(&self) -> Option<Service> {
        None
    }

    fn call(&self, ctx: ToolCtx, args: Value) -> BoxFuture<'_, Result<ToolOutput, ToolError>>;

    /// The same call, for a tool that uses others: those the person has (ADR-0290). Default: it uses none.
    fn call_among<'a>(
        &'a self,
        ctx: ToolCtx,
        args: Value,
        _tools: &'a Registry,
    ) -> BoxFuture<'a, Result<ToolOutput, ToolError>> {
        self.call(ctx, args)
    }

    /// The same call once the person answered what the service asked ([`ToolError::Asks`]).
    fn call_answered(
        &self,
        ctx: ToolCtx,
        args: Value,
        _answers: bragnan_mcp::modern::Answers,
    ) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        self.call(ctx, args)
    }

    /// After a crash during an External call: `Some(output)` if the effect is known to have
    /// happened (e.g. found by idempotency key), `None` if unknown. Default: unknown.
    fn reconcile(&self, _ctx: ToolCtx, _args: Value) -> BoxFuture<'_, Result<Option<ToolOutput>, ToolError>> {
        Box::pin(async { Ok(None) })
    }

    /// The program this call runs, shown with its step in Activity. Default: none.
    fn shown_code(&self, _args: &Value) -> Option<crate::steps::StepCode> {
        None
    }

    /// Whether what the tool returns comes from outside the person's control (a web page, an
    /// email, another service's answer). Once a request has read such content, its outgoing
    /// actions ask the person first, whatever their rules say (ADR-0039). Default: no.
    fn outside_content(&self) -> bool {
        false
    }

    /// Whether the tool acts differently once the request has read outside content: what it keeps then
    /// waits for the person (ADR-0095). Default: no.
    fn minds_outside_content(&self) -> bool {
        false
    }

    /// The tools whose answers this one acts on by nature: having read them is no reason for an outgoing call of it to ask
    /// (ADR-0310), as any other outside content is (ADR-0039). Default: none.
    fn reads_first(&self) -> &'static [&'static str] {
        &[]
    }

    /// For a request that has read outside content: whether this outgoing call stays on a site
    /// the request already opened (acting on that page, opening it again), so it needs no new
    /// approval (ADR-0039). Default: no.
    fn stays_on_site<'a>(&'a self, _ctx: &'a ToolCtx, _args: &'a Value) -> BoxFuture<'a, bool> {
        Box::pin(async { false })
    }

    /// The address this call opens, when opening it is all it does: a page to read, not something sent
    /// or changed there. Once the request has read outside content, only an address that nobody gave it
    /// asks first (ADR-0109). Default: none.
    fn opens<'a>(&self, _args: &'a Value) -> Option<&'a str> {
        None
    }

    /// The risk of this call, when its arguments make it riskier than the tool's own (sending a
    /// file out of Files, ADR-0052). Never lower than [`ToolDef::risk`]: see [`for_call`].
    /// Default: the tool's risk.
    fn risk_for(&self, _args: &Value) -> Risk {
        self.def().risk
    }

    /// What the person should know to answer an approval for this call, read at the moment it is
    /// asked (the file and the site of an upload). Default: nothing beyond the arguments.
    fn approval_note<'a>(&'a self, _ctx: &'a ToolCtx, _args: &'a Value) -> BoxFuture<'a, Option<String>> {
        Box::pin(async { None })
    }

    /// What the call is about, by the name the person knows it by, for a tool whose arguments are
    /// identifiers (the title of the task to delete): shown instead of them. Default: none.
    fn approval_about<'a>(&'a self, _ctx: &'a ToolCtx, _args: &'a Value) -> BoxFuture<'a, Option<String>> {
        Box::pin(async { None })
    }

    /// What the call does, one thing after the other, for a tool whose arguments a person would not
    /// recognize (the handle of a key): shown instead of them. `args` has its secrets removed. Default:
    /// none, the arguments themselves.
    fn approval_shown<'a>(
        &'a self,
        _ctx: &'a ToolCtx,
        _args: &'a Value,
    ) -> BoxFuture<'a, Option<Vec<Shown>>> {
        Box::pin(async { None })
    }

    /// The whole request in the person's language, for a tool whose arguments are code words and
    /// not something to read: shown instead of its title, its arguments and its note. It says
    /// everything the arguments do. Default: none, the arguments are shown as they are.
    fn approval_words<'a>(&'a self, _ctx: &'a ToolCtx, _args: &'a Value) -> BoxFuture<'a, Option<String>> {
        Box::pin(async { None })
    }

    /// What refuses this very call, whatever the policy and whoever would approve it: a limit the
    /// person wrote on screen (a card's spending limit, ADR-0054), or nothing connected that could
    /// do it. It is asked before anything else, so a refused call is never put to the person. It
    /// may record the call. Default: none.
    fn refusal<'a>(&'a self, _ctx: &'a ToolCtx, _args: &'a Value) -> BoxFuture<'a, Option<Refusal>> {
        Box::pin(async { None })
    }

    /// Whether a standing approval the person wrote on screen covers this very call, when the
    /// policy would ask: a purchase rule for a payment (ADR-0054). It may record the call. It is
    /// asked only when the answer would be "ask", so a blocked tool stays blocked; only rules the
    /// person wrote may say yes, never something a tool wrote. Default: no.
    fn standing_approval<'a>(&'a self, _ctx: &'a ToolCtx, _args: &'a Value) -> BoxFuture<'a, bool> {
        Box::pin(async { false })
    }

    /// Whether this very call changes and sends nothing, for a tool that otherwise always asks: all it does
    /// is put a card under the answer, and the person's click there is the decision. Asking first would ask
    /// twice. It is read only when the answer would be "ask". Default: no.
    fn only_shows_a_card<'a>(&'a self, _ctx: &'a ToolCtx, _args: &'a Value) -> BoxFuture<'a, bool> {
        Box::pin(async { false })
    }
}

/// The definition the policy decides on for one call: the tool's, with the risk the arguments
/// raise it to (never lowered).
pub fn for_call(tool: &dyn Tool, args: &Value) -> ToolDef {
    let mut def = tool.def().clone();
    def.risk = def.risk.max(tool.risk_for(args));
    def
}

/// Said of arguments that are not whole JSON, kept as they came. Repeating them would only cut them again.
const NOT_WHOLE: &str = "invalid arguments: they are not complete JSON, most often because the reply reached its longest \
length in the middle of them. Do not send the same again: make the action shorter, or do it in several smaller ones.";

/// Validates `args` against the tool's schema; the error lists what is wrong, for the model.
pub fn validate(def: &ToolDef, args: &Value) -> Result<(), String> {
    if args.is_string() {
        return Err(NOT_WHOLE.to_owned());
    }
    let validator = jsonschema::validator_for(&def.parameters)
        .map_err(|e| format!("the tool's schema is invalid: {e}"))?;
    let errors: Vec<String> = validator
        .iter_errors(args)
        .take(5)
        .map(|e| e.to_string())
        .collect();
    if errors.is_empty() {
        Ok(())
    } else {
        Err(format!("invalid arguments: {}", errors.join("; ")))
    }
}

fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

/// Tools available to agents. Construction refuses invalid or duplicate names, invalid schemas,
/// and any tool that could change permissions (the model can never widen its own scope).
#[derive(Clone, Default)]
pub struct Registry {
    tools: BTreeMap<&'static str, Arc<dyn Tool>>,
    vectors: crate::toolset::VectorCache,
    /// The sandbox features on until an administrator chooses (ADR-0045).
    sandbox_initial: crate::sandbox_features::Features,
    /// The code sandbox, when the instance has one.
    sandbox: Option<bragnan_sandbox::client::SandboxClient>,
    /// Where the browsers of requests run, when there is a browser (ADR-0028).
    browsers: Option<bragnan_sandbox::client::SandboxClient>,
    /// The tunnels of the ways out, when the instance has the service (ADR-0137).
    tunnels: Option<bragnan_ways_out::Tunnels>,
    /// What the instance does with what is learned (ADR-0095).
    learning: Option<LearningRule>,
    filing: Filing,
    /// What the instance has besides the sandbox (ADR-0111).
    setup: crate::feature_requests::Setup,
    /// The addresses on private networks allowed for the APIs people connect (ADR-0089).
    apis_private: Arc<Vec<String>>,
    /// What runs the checks people write (ADR-0212).
    checks: Option<Arc<bragnan_apps::runtime::Runtime>>,
}

impl Registry {
    pub fn register(&mut self, tool: Arc<dyn Tool>) -> Result<(), String> {
        let def = tool.def();
        if !valid_name(def.name) {
            return Err(format!("invalid tool name: {}", def.name));
        }
        if ["policy", "permission", "approval", "grant", "halt", "own_check"]
            .iter()
            .any(|w| def.name.contains(w))
        {
            return Err(format!(
                "tool {} would let the agent change its own permissions",
                def.name
            ));
        }
        if !def.parameters.is_object() || jsonschema::validator_for(&def.parameters).is_err() {
            return Err(format!("tool {} has an invalid argument schema", def.name));
        }
        if self.tools.contains_key(def.name) {
            return Err(format!("duplicate tool: {}", def.name));
        }
        self.tools.insert(def.name, tool);
        Ok(())
    }

    pub fn get(&self, name: &str) -> Option<&Arc<dyn Tool>> {
        self.tools.get(name)
    }

    /// Tool description vectors, shared by every run using this registry.
    pub fn vectors(&self) -> &crate::toolset::VectorCache {
        &self.vectors
    }

    pub fn defs(&self) -> impl Iterator<Item = &ToolDef> {
        self.tools.values().map(|t| t.def())
    }

    /// The sandbox features on until an administrator chooses: the environment's values.
    pub fn sandbox_initial(&self) -> crate::sandbox_features::Features {
        self.sandbox_initial
    }

    /// This registry without the named tools: a request's tools once switched-off sandbox
    /// features are taken away (ADR-0045).
    pub fn without(&self, names: &[&str]) -> Self {
        let mut r = self.clone();
        r.tools.retain(|name, _| !names.contains(name));
        r
    }

    /// With what the models of this request may read of the person's health (ADR-0217).
    pub fn for_health(&self, offer: crate::health_data::Offer) -> Self {
        use crate::health_data::Offer;
        let mut r = self.clone();
        match offer {
            Offer::All => {}
            Offer::Nothing => {
                r.tools.remove(health_data::READ);
            }
            Offer::NotApple => {
                if let Some(tool) = r.tools.get_mut(health_data::READ) {
                    *tool = Arc::new(health_data::ReadHealth { online: true });
                }
            }
        }
        r
    }

    /// The tools of a private request (ADR-0118).
    pub fn for_private(&self, private: crate::private::Private, attached: bool) -> Self {
        let mut r = self.clone();
        r.tools.retain(|name, _| private.offers(name, attached));
        r
    }

    /// With what runs the checks people write (ADR-0212).
    pub fn with_own_checks(mut self, runtime: Arc<bragnan_apps::runtime::Runtime>) -> Self {
        self.checks = Some(runtime);
        self
    }

    /// What runs them, unless the instance turned them off.
    pub(crate) fn own_checks(&self) -> Option<&bragnan_apps::runtime::Runtime> {
        self.checks
            .as_deref()
            .filter(|_| self.setup.switches.has(crate::own_checks::FEATURE))
    }

    /// What the switches of the instance say (ADR-0157).
    pub(crate) fn switches(&self) -> &bragnan_core::features::On {
        &self.setup.switches
    }

    /// These tools alone: those of a request made for one thing, such as finding a past one (ADR-0119).
    pub fn only(&self, names: &[&str]) -> Self {
        let mut r = self.clone();
        r.tools.retain(|name, _| names.contains(name));
        r
    }

    /// The tools that look at something without asking the person: those of an answer that is compared with others
    /// (ADR-0200).
    pub fn only_reading(&self) -> Self {
        let mut r = self.clone();
        r.tools.retain(|_, t| {
            let def = t.def();
            def.effect == Effect::Read && def.risk == Risk::Low
        });
        r
    }

    /// This registry without what saves something about the person: the first request of a first
    /// conversation (`crate::introduction`).
    pub fn without_saving(&self) -> Self {
        let mut r = self.clone();
        r.tools
            .retain(|name, _| !crate::introduction::SAVING.contains(name));
        r
    }

    /// This registry without the tools the person's role does not allow (ADR-0096).
    pub fn for_role(&self, has: Capabilities) -> Self {
        let mut r = self.clone();
        r.tools.retain(|name, _| needs::missing(name, has).is_none());
        r
    }

    /// Whether the assistant may ask for what is off (ADR-0091).
    pub fn asks_for_features(&self) -> bool {
        self.tools.contains_key(features::REQUEST)
    }

    /// The name of every tool.
    pub fn names(&self) -> Vec<&'static str> {
        self.tools.keys().copied().collect()
    }

    /// What is on for the instance while the features `on` of its sandbox are.
    pub fn here(&self, on: crate::sandbox_features::Features) -> crate::feature_requests::Here {
        crate::feature_requests::Here {
            features: on,
            sandbox: self.sandbox.is_some(),
            setup: self.setup.clone(),
        }
    }

    /// A request's tools while the features `on` are on: those of the others are taken away
    /// (ADR-0045), like those of a feature whose own switch is off (ADR-0157), and asking for one is offered at once only when something is off.
    pub fn for_features(&self, on: crate::sandbox_features::Features) -> Self {
        let mut off = on.off_tools();
        off.extend(self.setup.switches.off_tools());
        let mut r = self.without(&off);
        if self.asks_for_features() && crate::feature_requests::off(&self.here(on)).is_empty() {
            r.tools.insert(features::REQUEST, r.asking(false));
        }
        r
    }

    fn asking(&self, needed: bool) -> Arc<dyn Tool> {
        features::tool(
            self.sandbox.clone(),
            self.sandbox_initial,
            self.setup.clone(),
            needed,
        )
    }

    /// The tools whose results are outside content (ADR-0039).
    pub fn outside_content_tools(&self) -> Vec<String> {
        self.tools
            .iter()
            .filter(|(_, t)| t.outside_content())
            .map(|(name, _)| (*name).to_owned())
            .collect()
    }

    /// Adds the email tools, which need the instance's mail settings.
    pub fn with_mail(mut self, settings: bragnan_mail::Settings) -> Self {
        for t in mail::all(settings) {
            if let Err(e) = self.register(t) {
                tracing::error!(error = %e, "email tool rejected");
            }
        }
        self
    }

    /// Adds the tools for a person's old server (ADR-0181), offered in the conversation that moves them in only.
    pub fn with_old_server(mut self, access: &crate::imports::remote::Access) -> Self {
        for t in old_server::all(access)
            .into_iter()
            .chain(import_work::all(access))
        {
            if let Err(e) = self.register(t) {
                tracing::error!(error = %e, "tool of an old server rejected");
            }
        }
        self
    }

    /// Adds the calendar tools (ADR-0071), which need the instance's calendar settings.
    pub fn with_calendar(mut self, settings: bragnan_calendar::Settings) -> Self {
        for t in calendar::all(settings) {
            if let Err(e) = self.register(t) {
                tracing::error!(error = %e, "calendar tool rejected");
            }
        }
        self
    }

    /// Lets the invitations to shared spaces leave by email (ADR-0292).
    pub fn with_invitations(mut self, mail: spaces::Mail) -> Self {
        self.tools.insert(spaces::PEOPLE, spaces::with_mail(mail));
        self
    }

    /// Adds the tools for the web APIs people connect (ADR-0089). `private`: the addresses on
    /// private networks an administrator allowed.
    pub fn with_apis(mut self, private: Arc<Vec<String>>) -> Self {
        self.apis_private = private.clone();
        let copies = copies::all(private.clone(), self.tunnels.clone());
        let homes = homes::all(private.clone(), self.tunnels.clone());
        for t in apis::all(private, self.tunnels.clone())
            .into_iter()
            .chain(copies)
            .chain(homes)
        {
            if let Err(e) = self.register(t) {
                tracing::error!(error = %e, "API tool rejected");
            }
        }
        self
    }

    /// Adds the tool that says what can happen in the connected services (ADR-0166).
    pub fn with_service_events(mut self, access: mcp::McpAccess) -> Self {
        for t in service_events::all(access) {
            if let Err(e) = self.register(t) {
                tracing::error!(error = %e, "event tool rejected");
            }
        }
        self
    }

    /// Adds the tools about the MCP servers people connect (ADR-0185). The tools of those servers are
    /// added to each request by [`mcp::registry_for`].
    pub fn with_mcp_servers(mut self, access: mcp::McpAccess) -> Self {
        for t in mcp_servers::all(access) {
            if let Err(e) = self.register(t) {
                tracing::error!(error = %e, "MCP server tool rejected");
            }
        }
        self
    }

    pub(crate) fn apis_private(&self) -> &[String] {
        &self.apis_private
    }

    pub(crate) fn tunnels(&self) -> Option<&bragnan_ways_out::Tunnels> {
        self.tunnels.as_ref()
    }

    /// Adds the phone calls (ADR-0205), when the instance has a number that can call.
    pub fn with_phone(mut self, twilio: Option<crate::calls::Twilio>) -> Self {
        for t in twilio.into_iter().flat_map(phone::all) {
            if let Err(e) = self.register(t) {
                tracing::error!(error = %e, "phone tool rejected");
            }
        }
        self
    }

    /// Adds what joins calls (ADR-0222), where the instance has a browser and something that writes down speech.
    pub fn with_calls(mut self, access: Option<meetings::Access>) -> Self {
        for t in access.into_iter().flat_map(meetings::all) {
            if let Err(e) = self.register(t) {
                tracing::error!(error = %e, "call tool rejected");
            }
        }
        self
    }

    /// Adds the GitHub tools (ADR-0078). They work once an administrator set up the GitHub App and
    /// the person connected; until then they say so.
    pub fn with_github(mut self, settings: bragnan_github::Settings) -> Self {
        for t in github::all(settings) {
            if let Err(e) = self.register(t) {
                tracing::error!(error = %e, "GitHub tool rejected");
            }
        }
        self
    }

    /// Adds the tools for the person's addresses on the instance's own domain (ADR-0074), when
    /// Relaynest is installed.
    pub fn with_addresses(mut self, addresses: bragnan_addresses::Addresses) -> Self {
        if addresses.relaynest.is_none() {
            return self;
        }
        for t in addresses::all(addresses) {
            if let Err(e) = self.register(t) {
                tracing::error!(error = %e, "address tool rejected");
            }
        }
        self
    }

    /// Adds the code tools, which run programs in the sandbox controller (X-003). The one with
    /// internet access is there too; whether it is offered is the instance's choice (ADR-0045),
    /// initially the client's.
    pub fn with_sandbox(mut self, client: Option<bragnan_sandbox::client::SandboxClient>) -> Self {
        if let Some(c) = &client {
            self.sandbox_initial.internet = c.internet();
        }
        self.sandbox = client.clone();
        let tunnels = self.tunnels.clone();
        let all = client.map(|c| {
            let mut tools = code::all(c.clone().with_internet(true), tunnels.clone());
            // Script automations run their programs in the same sandbox (ADR-0066).
            tools.extend(automation_scripts::all(c.clone(), tunnels));
            tools.extend(skill_scripts::all(c));
            tools
        });
        for t in all.into_iter().flatten() {
            if let Err(e) = self.register(t) {
                tracing::error!(error = %e, "code tool rejected");
            }
        }
        self
    }

    /// Where the browsers of requests run, when there is a browser.
    pub fn browsers(&self) -> Option<&bragnan_sandbox::client::SandboxClient> {
        self.browsers.as_ref()
    }

    /// Adds the browser tools, when the sandbox is set up (BR-001). Whether they are offered is
    /// the instance's choice (ADR-0045), initially the client's.
    pub fn with_browser(mut self, access: Option<browser::BrowserAccess>) -> Self {
        if let Some(a) = &access {
            // The browser goes out through the sandbox's internet access.
            self.sandbox_initial.browser = a.client.browser();
            self.browsers = Some(a.client.clone());
            self.sandbox_initial.internet |= a.client.internet();
        }
        let tunnels = self.tunnels.clone();
        for t in access.into_iter().flat_map(|a| browser::all(a, tunnels.clone())) {
            if let Err(e) = self.register(t) {
                tracing::error!(error = %e, "browser tool rejected");
            }
        }
        self
    }

    /// Adds the workshop's tools, when the sandbox is set up (ADR-0090). Whether they are offered is
    /// the instance's choice (ADR-0045), initially the client's.
    pub fn with_workshop(mut self, access: Option<workshop::WorkshopAccess>) -> Self {
        if let Some(a) = &access {
            self.sandbox_initial.workshop = a.client.workshop();
        }
        let tunnels = self.tunnels.clone();
        let tools = access.into_iter().flat_map(|a| {
            [
                training::all(&a),
                robots::all(&a),
                workshop::all(a, tunnels.clone()),
            ]
            .concat()
        });
        for t in tools {
            if let Err(e) = self.register(t) {
                tracing::error!(error = %e, "workshop tool rejected");
            }
        }
        self
    }

    /// Adds the app writing tools, when the sandbox is set up (PL-007, ADR-0032). Whether they
    /// are offered is the instance's choice (ADR-0045), initially the client's.
    pub fn with_app_authoring(mut self, access: Option<app_drafts::AppAuthoring>) -> Self {
        if let Some(a) = &access {
            self.sandbox_initial.app_builds = a.builder.rust_builds();
        }
        for t in access.into_iter().flat_map(app_drafts::all) {
            if let Err(e) = self.register(t) {
                tracing::error!(error = %e, "app writing tool rejected");
            }
        }
        self
    }

    /// Adds the tool that prepares a small model taught one task (ADR-0114), when a service can train it.
    pub fn with_teaching(mut self, services: &bragnan_core::config::TeachingConfig) -> Self {
        if !services.any() {
            return self;
        }
        for t in teaching::all() {
            if let Err(e) = self.register(t) {
                tracing::error!(error = %e, "teaching tool rejected");
            }
        }
        self
    }

    /// Adds the tool that asks for a feature of the sandbox that is off (ADR-0091): last, once the
    /// registry knows the sandbox and what the environment turns on.
    pub fn with_feature_requests(mut self) -> Self {
        if let Err(e) = self.register(self.asking(true)) {
            tracing::error!(error = %e, "feature tool rejected");
        }
        self
    }

    /// What the instance has besides the sandbox, and the tool that says what Bragnan does and where
    /// each thing stands (ADR-0111): last, once every other tool is there.
    pub fn with_setup(mut self, setup: crate::feature_requests::Setup) -> Self {
        self.setup = setup;
        if self.asks_for_features() {
            self.tools.insert(features::REQUEST, self.asking(true));
        }
        let kept_texts = self.setup.switches.has(bragnan_automations::kept::FEATURE);
        self.tools
            .insert(automations::CREATE_AUTOMATION, automations::create(kept_texts));
        let about = about::tool(
            self.sandbox_initial,
            self.here(self.sandbox_initial),
            self.names(),
        );
        if let Err(e) = self.register(about) {
            tracing::error!(error = %e, "tool about Bragnan rejected");
        }
        self
    }

    /// Adds the settings of the instance to those the assistant knows (ADR-0111). `environment`: what
    /// whoever runs the server set.
    pub fn with_instance_settings(mut self, environment: bragnan_settings::Environment) -> Self {
        for t in settings::of_the_instance(environment) {
            self.tools.insert(t.def().name, t);
        }
        self
    }

    /// What the instance does with what its assistants learn (ADR-0095).
    pub fn with_learning(mut self, mode: impl Into<LearningRule>) -> Self {
        let mode = mode.into();
        self.learning = Some(mode);
        for t in skills::all(mode) {
            self.tools.insert(t.def().name, t);
        }
        self
    }

    /// What the instance does with what is learned; `Off` for a registry never told.
    /// Whether requests are filed under topics by themselves, for who chose nothing (ADR-0116).
    pub fn with_filing(mut self, filing: Filing) -> Self {
        self.filing = filing;
        self
    }

    pub fn filing(&self) -> Filing {
        self.filing
    }

    pub fn learning(&self) -> LearningRule {
        self.learning.unwrap_or(Learning::Off.into())
    }

    /// Adds the tools that read the content of files, which need the stores; with `documents`,
    /// PDF and office documents are read too (ADR-0099).
    pub fn with_files(
        mut self,
        stores: Arc<bragnan_files::Stores>,
        documents: Option<Arc<documents::Documents>>,
    ) -> Self {
        if let Some(tool) = self.tools.get_mut(pages::CHANGE) {
            *tool = pages::with_pictures(stores.clone());
        }
        for t in files::reading(stores, documents) {
            if let Err(e) = self.register(t) {
                tracing::error!(error = %e, "file tool rejected");
            }
        }
        self
    }

    /// Adds the tools that write in Files: text files (ADR-0110), those of Office (ADR-0162), and the one that tidies (ADR-0276).
    pub fn with_file_writing(
        mut self,
        stores: Arc<bragnan_files::Stores>,
        limits: bragnan_files::Limits,
    ) -> Self {
        let text = write_file::WriteFile {
            stores: stores.clone(),
            limits,
        };
        let tidy = tidy_files::ArrangeFiles {
            stores: stores.clone(),
            limits,
        };
        let office = office::WriteOffice { stores, limits };
        for t in [Arc::new(text) as Arc<dyn Tool>, Arc::new(office), Arc::new(tidy)] {
            if let Err(e) = self.register(t) {
                tracing::error!(error = %e, "file tool rejected");
            }
        }
        self
    }

    /// The service that keeps the tunnels of the ways out open (ADR-0137): given before the tools that go out.
    pub fn with_tunnels(mut self, tunnels: Option<bragnan_ways_out::Tunnels>) -> Self {
        // Registered with the built-in tools, before the tunnels are known.
        let call = credentials::CallApi {
            tunnels: tunnels.clone(),
        };
        self.tools.insert(credentials::CALL_API, Arc::new(call));
        self.tunnels = tunnels;
        self
    }

    /// Adds the tools that search the web and scientific papers, read pages (ADR-0099) and look for places (ADR-0280).
    pub fn with_web(
        mut self,
        sources: &bragnan_core::config::ResearchSourcesConfig,
        documents: Arc<documents::Documents>,
    ) -> Self {
        let seen = web::Seen::new();
        let access = web::WebAccess {
            search: sources.web.clone(),
            documents,
            seen: seen.clone(),
            tunnels: self.tunnels.clone(),
        };
        for t in web::all(access)
            .into_iter()
            .chain(papers::all(sources.clone(), seen, self.tunnels.clone()))
            .chain(places::all(sources, self.tunnels.clone()))
        {
            if let Err(e) = self.register(t) {
                tracing::error!(error = %e, "web tool rejected");
            }
        }
        self
    }

    /// Adds the tools that create images, videos, music, sounds and speech (ADR-0086), with the
    /// services people connect.
    pub fn with_media(mut self, access: media::MediaAccess) -> Self {
        for t in media::all(access) {
            if let Err(e) = self.register(t) {
                tracing::error!(error = %e, "creating tool rejected");
            }
        }
        self
    }

    /// Adds the tools that reach the person's own computers (ADR-0144).
    pub fn with_computers(mut self, access: &computer::ComputerAccess) -> Self {
        for t in computer::all(access) {
            if let Err(e) = self.register(t) {
                tracing::error!(error = %e, "computer tool rejected");
            }
        }
        self
    }

    /// Adds the tools that use the person's connected drives (ADR-0072).
    pub fn with_drives(
        mut self,
        service: Arc<bragnan_drives::service::Service>,
        stores: Arc<bragnan_files::Stores>,
    ) -> Self {
        for t in drives::all(service, stores) {
            if let Err(e) = self.register(t) {
                tracing::error!(error = %e, "drive tool rejected");
            }
        }
        self
    }

    /// The built-in tools.
    pub fn builtin() -> Self {
        let mut r = Self::default();
        for t in builtin::all()
            .into_iter()
            .chain(crate::requests::all())
            .chain(crate::together::all())
            .chain([crate::helpers::tool(), crate::left_work::tool()])
            .chain(crate::erase::all())
            .chain(memory::all())
            .chain(tables::all())
            .chain(pages::all())
            .chain(spaces::all())
            .chain(things::all())
            .chain(tasks::all())
            .chain(goals::all())
            .chain(packs::all())
            .chain([Arc::new(bank::ReadBank) as Arc<dyn Tool>])
            .chain([Arc::new(health_data::ReadHealth { online: false }) as Arc<dyn Tool>])
            .chain(automations::all())
            .chain(automation_changes::all())
            .chain(reminders::all())
            .chain(finish_later::all())
            .chain(credentials::all())
            .chain(virtual_cards::all())
            .chain(files::all())
            .chain(notes::all())
            .chain(skills::all(Learning::Propose.into()))
            .chain(settings::all())
            .chain(show::all())
            .chain(my_phone::all())
            .chain(views::all())
            .chain(research::all())
        {
            // Built-ins are covered by tests; a failure here is a programming error.
            if let Err(e) = r.register(t) {
                tracing::error!(error = %e, "built-in tool rejected");
            }
        }
        r
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use serde_json::json;

    struct Named(ToolDef);
    impl Tool for Named {
        fn def(&self) -> &ToolDef {
            &self.0
        }
        fn call(&self, _: ToolCtx, _: Value) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
            Box::pin(async { Err(ToolError::Failed("unused".into())) })
        }
    }

    fn def(name: &'static str, parameters: Value) -> ToolDef {
        ToolDef {
            name,
            description: "d",
            title: "t",
            parameters,
            effect: Effect::Read,
            risk: Risk::Low,
            timeout: Duration::from_secs(1),
            internal: false,
            core: false,
        }
    }

    #[test]
    fn registry_refuses_permission_tools_and_bad_definitions() {
        let mut r = Registry::default();
        let obj = json!({"type": "object"});
        assert!(
            r.register(Arc::new(Named(def("set_policy", obj.clone()))))
                .is_err()
        );
        assert!(
            r.register(Arc::new(Named(def("grant_access", obj.clone()))))
                .is_err()
        );
        assert!(r.register(Arc::new(Named(def("Bad-Name", obj.clone())))).is_err());
        assert!(
            r.register(Arc::new(Named(def("ok", json!("not a schema")))))
                .is_err()
        );
        assert!(r.register(Arc::new(Named(def("ok", obj.clone())))).is_ok());
        assert!(r.register(Arc::new(Named(def("ok", obj)))).is_err());
    }

    #[test]
    fn builtins_register_cleanly() {
        let r = Registry::builtin();
        assert_eq!(
            r.defs().count(),
            builtin::all().len()
                + crate::requests::all().len()
                + crate::together::all().len()
                + 2 // tell_helpers, earlier_work
                + crate::erase::all().len()
                + memory::all().len()
                + tables::all().len()
                + pages::all().len()
                + spaces::all().len()
                + things::all().len()
                + tasks::all().len()
                + goals::all().len()
                + packs::all().len()
                + 1 // bank::ReadBank
                + 1 // health_data::ReadHealth
                + automations::all().len()
                + automation_changes::all().len()
                + reminders::all().len()
                + finish_later::all().len()
                + credentials::all().len()
                + virtual_cards::all().len()
                + files::all().len()
                + notes::all().len()
                + skills::all(Learning::Propose.into()).len()
                + settings::all().len()
                + show::all().len()
                + my_phone::all().len()
                + views::all().len()
                + research::all().len()
        );
    }

    #[test]
    fn mail_tools_register_cleanly() {
        let r = Registry::builtin().with_mail(bragnan_mail::Settings::default());
        assert_eq!(
            r.defs().count(),
            Registry::builtin().defs().count() + mail::all(Default::default()).len()
        );
        let send = r.get(mail::SEND).map(|t| t.def().clone());
        assert!(matches!(
            send,
            Some(ToolDef {
                risk: Risk::Critical,
                effect: Effect::External,
                ..
            })
        ));
    }

    #[test]
    fn calendar_tools_register_cleanly() {
        let r = Registry::builtin().with_calendar(bragnan_calendar::Settings::default());
        assert_eq!(
            r.defs().count(),
            Registry::builtin().defs().count() + calendar::all(Default::default()).len()
        );
        let outside = r.outside_content_tools();
        assert!(outside.contains(&calendar::LIST.to_owned()), "{outside:?}");
        assert_eq!(
            outside.len(),
            Registry::builtin().outside_content_tools().len() + 2
        );
    }

    /// Without an embedder only shared words count: asking about the calendar offers its tools.
    #[tokio::test]
    async fn calendar_requests_offer_the_calendar_tools() {
        use crate::toolset::{MAX_OFFERED, VectorCache, select};
        let r = Registry::builtin().with_calendar(bragnan_calendar::Settings::default());
        for (request, tool) in [
            ("What is on my calendar tomorrow?", calendar::LIST),
            ("Find free time for a one hour meeting next week", calendar::FREE),
            (
                "Create a calendar event for the dentist on Friday at 3pm",
                calendar::CREATE,
            ),
            ("Move my calendar event with Bob to Thursday", calendar::MOVE),
            ("Delete the calendar event called standup", calendar::DELETE),
        ] {
            let offered = select(&r, request, "en", None, &VectorCache::default(), MAX_OFFERED).await;
            assert!(offered.contains(tool), "{request}: {offered:?}");
        }
    }

    #[test]
    fn address_tools_register_only_with_relaynest() {
        let none = bragnan_addresses::Addresses {
            relaynest: None,
            dns_json_url: String::new(),
        };
        assert_eq!(
            Registry::builtin().with_addresses(none).defs().count(),
            Registry::builtin().defs().count()
        );
        let some = bragnan_addresses::Addresses {
            relaynest: bragnan_addresses::Relaynest::new(
                "http://relaynest-api:3333",
                "rn_ABCDEFGHIJ_0123456789abcdefghij0123456789ABCDEFGHIJ",
            ),
            dns_json_url: String::new(),
        };
        let r = Registry::builtin().with_addresses(some);
        assert_eq!(r.defs().count(), Registry::builtin().defs().count() + 6);
        let risk = |n: &str| r.get(n).map(|t| (t.def().risk, t.def().effect));
        assert_eq!(risk(addresses::SEND), Some((Risk::Critical, Effect::External)));
        assert_eq!(risk(addresses::CREATE), Some((Risk::Sensitive, Effect::External)));
        assert_eq!(risk(addresses::READ), Some((Risk::Low, Effect::Read)));
        // What arrives by mail is outside content (ADR-0039).
        for n in [addresses::INBOX, addresses::READ] {
            assert!(r.get(n).is_some_and(|t| t.outside_content()), "{n}");
        }
        assert!(r.get(addresses::LIST).is_some_and(|t| !t.outside_content()));
    }

    #[test]
    fn the_code_tool_registers_only_with_a_sandbox() {
        assert_eq!(
            Registry::builtin().with_sandbox(None).defs().count(),
            Registry::builtin().defs().count()
        );
        let client = bragnan_sandbox::client::SandboxClient::new(
            "http://127.0.0.1:8095",
            bragnan_core::redact::Secret::new("x".repeat(32)),
        )
        .unwrap();
        let r = Registry::builtin().with_sandbox(Some(client.clone()));
        // The code tools the sandbox brings move a run to the performance models (ADR-0076).
        for n in [
            code::RUN,
            code::RUN_ONLINE,
            automation_scripts::CREATE,
            automation_scripts::UPDATE,
            automation_scripts::TEST,
        ] {
            assert!(
                r.get(n).is_some() && crate::tiering::WRITES_CODE.contains(&n),
                "{n}"
            );
        }
        let def = r.get(code::RUN).map(|t| t.def().clone()).unwrap();
        assert_eq!((def.risk, def.effect), (Risk::Low, Effect::Read));
        // The tool with internet access is there, off until internet access is on (ADR-0045).
        let def = r.get(code::RUN_ONLINE).map(|t| t.def().clone()).unwrap();
        assert_eq!((def.risk, def.effect), (Risk::Sensitive, Effect::External));
        assert!(!r.sandbox_initial().internet);
        let off = r.without(&r.sandbox_initial().off_tools());
        assert!(off.get(code::RUN_ONLINE).is_none());
        assert!(off.get(code::RUN).is_some());
        let r = Registry::builtin().with_sandbox(Some(client.with_internet(true)));
        assert!(r.sandbox_initial().internet);
    }

    #[test]
    fn outside_content_comes_from_mail_the_web_and_other_services() {
        let client = bragnan_sandbox::client::SandboxClient::new(
            "http://127.0.0.1:8095",
            bragnan_core::redact::Secret::new("x".repeat(32)),
        )
        .unwrap();
        let r = Registry::builtin()
            .with_mail(bragnan_mail::Settings::default())
            .with_sandbox(Some(client.with_internet(true)));
        let tools = r.outside_content_tools();
        let expected = [
            "call_api",
            "mail_read",
            "mail_search",
            // What a person sends from their phone: a contact or an event somebody else may have written.
            "my_phone",
            "read_automation",
            "read_bank",
            "read_comments",
            "run_code_online",
            "test_automation_script",
        ];
        assert_eq!(tools, expected);
        let has = |name: &str| tools.iter().any(|t| t == name);
        assert!(
            has(automation_scripts::TEST),
            "a program reads web pages: {tools:?}"
        );
        assert!(has(credentials::CALL_API) && has(code::RUN_ONLINE), "{tools:?}");
        assert!(has(mail::READ) && has(mail::SEARCH), "{tools:?}");
        assert!(
            has(automation_changes::READ_AUTOMATION),
            "what a run answered or printed may come from a website: {tools:?}"
        );
    }

    /// Without an embedder only shared words count: asking for an email must offer the email tools.
    #[tokio::test]
    async fn email_requests_offer_the_email_tools() {
        use crate::toolset::{MAX_OFFERED, VectorCache, select};
        let r = Registry::builtin().with_mail(bragnan_mail::Settings::default());
        for (request, tool) in [
            ("Send an email to Bob about lunch on Thursday", mail::SEND),
            ("Write a draft reply to the email from my landlord", mail::DRAFT),
            ("Did I get an email from the bank this week?", mail::SEARCH),
            ("Archive the emails of this newsletter", mail::TIDY),
            ("Put these emails in the trash", mail::TIDY),
        ] {
            let offered = select(&r, request, "en", None, &VectorCache::default(), MAX_OFFERED).await;
            assert!(offered.contains(tool), "{request}: {offered:?}");
        }
    }

    #[test]
    fn arguments_are_validated_against_the_schema() {
        let d = def(
            "t",
            json!({"type": "object", "properties": {"n": {"type": "integer", "minimum": 1}}, "required": ["n"], "additionalProperties": false}),
        );
        assert!(validate(&d, &json!({"n": 2})).is_ok());
        let e = validate(&d, &json!({"n": 0, "x": 1})).unwrap_err();
        assert!(e.starts_with("invalid arguments"), "{e}");
        // What was cut in its middle is said to be so, without the whole of it.
        let e = validate(&d, &json!("{\"n\": 1, \"text\": \"a long")).unwrap_err();
        assert!(
            e.starts_with("invalid arguments") && e.contains("not complete JSON"),
            "{e}"
        );
        assert!(!e.contains("a long"), "{e}");
    }
}
