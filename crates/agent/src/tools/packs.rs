//! Packs (ADR-0211) in a conversation: those that come with Bragnan, and adding one. A pack in a file is somebody
//! else's words: it is read on its screen, where the person sees all of it, never by the model. Taking one away is
//! there too.

use std::sync::{Arc, LazyLock};
use std::time::Duration;

use bragnan_core::error::Error;
use bragnan_providers::BoxFuture;
use serde_json::{Value, json};

use super::{Effect, Risk, Shown, Subject, Tool, ToolCtx, ToolDef, ToolError, ToolOutput};
use crate::packs::{self, Choice, Item, Kind, Source, State, View, Which};

pub const LIST_PACKS: &str = "list_packs";
pub const ADD_PACK: &str = "add_pack";

pub fn all() -> Vec<Arc<dyn Tool>> {
    vec![Arc::new(ListPacks), Arc::new(AddPack)]
}

/// What the model reads of a refusal.
fn refused(e: Error) -> ToolError {
    match e.fields.first().map(|f| (f.field.as_str(), f.code.as_str())) {
        Some(("items", "unknown")) => {
            ToolError::Invalid("this pack has no such item: use the keys of list_packs".into())
        }
        Some(("items", "required")) => {
            ToolError::Invalid("there is nothing left to add: the user has all of these already".into())
        }
        Some((field, code)) if field != "role" => ToolError::Invalid(format!("{field}: {code}")),
        _ => e.into(),
    }
}

fn kind(k: Kind) -> &'static str {
    match k {
        Kind::Skill => "skill",
        Kind::Automation => "automation",
        Kind::Connection => "connection",
        Kind::Instruction => "instruction",
    }
}

/// An item in a few words.
fn words(i: &Item) -> String {
    let (name, about) = (i.name.as_str(), i.about.as_str());
    match (name.is_empty(), about.is_empty()) {
        (true, _) => about.to_owned(),
        (_, true) => name.to_owned(),
        _ => format!("{name}: {about}"),
    }
}

fn line(i: &Item) -> String {
    let state = match i.state {
        State::New => "",
        State::There => " (the user has it)",
        State::Role => " (their role does not allow it)",
        State::ByHand => " (they add it themselves, on its screen)",
        State::Unknown => " (not in this version)",
    };
    format!("  - {} [{}] {}{state}", i.key, kind(i.kind), words(i))
}

fn whole(p: &View) -> String {
    let added = if p.added_id.is_some() { ", added" } else { "" };
    let id = p.id.as_deref().unwrap_or_default();
    let items: Vec<String> = p.items.iter().map(line).collect();
    format!("- {id} “{}”{added}: {}\n{}", p.name, p.about, items.join("\n"))
}

/// Those that come with Bragnan.
async fn ours(ctx: &ToolCtx) -> Result<Vec<View>, ToolError> {
    let mut all = packs::list(&ctx.db, ctx.scope).await?;
    all.retain(|p| p.source == Source::Bragnan);
    Ok(all)
}

async fn find(ctx: &ToolCtx, id: &str) -> Result<View, ToolError> {
    ours(ctx)
        .await?
        .into_iter()
        .find(|p| p.id.as_deref() == Some(id))
        .ok_or_else(|| ToolError::Invalid("no such pack: use an id of list_packs".into()))
}

fn keys(args: &Value) -> Option<Vec<String>> {
    let all = args["items"].as_array()?;
    Some(all.iter().filter_map(Value::as_str).map(str::to_owned).collect())
}

// ── list_packs ──────────────────────────────────────────────────────────────

struct ListPacks;

static LIST: LazyLock<ToolDef> = LazyLock::new(|| ToolDef {
    name: LIST_PACKS,
    title: "List packs",
    description: "Lists the packs there are for the user: sets of skills, automations, connections and instructions \
                  for a purpose (everyday life, self-employed work, looking for a job, studies, content creation, \
                  software development), with what each one holds and what the user already has of it. Use it when \
                  the user asks what you could do for them, says what their days or their work are made of, or wants \
                  to set you up for something.",
    parameters: json!({ "type": "object", "properties": {}, "additionalProperties": false }),
    effect: Effect::Read,
    risk: Risk::Low,
    timeout: Duration::from_secs(20),
    internal: false,
    core: false,
});

impl Tool for ListPacks {
    fn def(&self) -> &ToolDef {
        &LIST
    }

    fn call(&self, ctx: ToolCtx, _args: Value) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let all = ours(&ctx).await?;
            let lines: Vec<String> = all.iter().map(whole).collect();
            Ok(ToolOutput {
                content: format!(
                    "{}\nadd_pack adds one, or part of one. In [Packs](/skills/packs) the user sees them, adds one that \
                     came in a file, makes one to give to others, and takes one away.",
                    lines.join("\n")
                ),
                summary: said!("Listed {n} pack(s).", n = all.len()),
                subject: None,
            })
        })
    }
}

// ── add_pack ────────────────────────────────────────────────────────────────

struct AddPack;

static ADD: LazyLock<ToolDef> = LazyLock::new(|| ToolDef {
    name: ADD_PACK,
    title: "Add a pack",
    description: "Adds a pack of list_packs for the user, or only some of its items. Its skills are turned on, its \
                  instructions go to your memory, its connections wait for the user's key, and its automations arrive \
                  paused unless the user wants them to begin (each run costs like a request). Afterwards ask the user \
                  the two or three things you need to know for it to be useful (their trade, their diet, what they \
                  study), and remember the answers.",
    parameters: json!({
        "type": "object",
        "properties": {
            "pack": { "type": "string", "maxLength": 64, "description": "Its id, from list_packs." },
            "items": { "type": "array", "items": { "type": "string", "maxLength": 120 }, "maxItems": 80,
                       "description": "Keys of its items, to add only these. Without it: everything new but the connections." },
            "start_automations": { "type": "boolean", "description": "true only when the user said that the automations are to run from now on." }
        },
        "required": ["pack"],
        "additionalProperties": false
    }),
    effect: Effect::Write,
    risk: Risk::Sensitive,
    timeout: Duration::from_secs(30),
    internal: false,
    core: false,
});

impl Tool for AddPack {
    fn def(&self) -> &ToolDef {
        &ADD
    }

    /// The person agrees to what is in it, not to the name of a pack.
    fn approval_shown<'a>(&'a self, ctx: &'a ToolCtx, args: &'a Value) -> BoxFuture<'a, Option<Vec<Shown>>> {
        Box::pin(async move {
            let pack = find(ctx, args["pack"].as_str()?).await.ok()?;
            let chosen = keys(args);
            let of = |k: Kind| {
                pack.items
                    .iter()
                    .filter(|i| i.kind == k && i.state == State::New)
                    .filter(|i| chosen.as_ref().map_or(i.usual, |c| c.contains(&i.key)))
                    .map(words)
                    .collect::<Vec<_>>()
                    .join("\n")
            };
            let mut shown = vec![
                Shown::text("pack", pack.name.clone()),
                Shown::text("pack_skills", of(Kind::Skill)),
                Shown::text(
                    if args["start_automations"] == true {
                        "pack_automations_on"
                    } else {
                        "pack_automations"
                    },
                    of(Kind::Automation),
                ),
                Shown::text("pack_connections", of(Kind::Connection)),
                Shown::text("pack_instructions", of(Kind::Instruction)),
            ];
            shown.retain(|s| !s.text.is_empty());
            Some(shown)
        })
    }

    fn call(&self, ctx: ToolCtx, args: Value) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let id = args["pack"].as_str().unwrap_or_default().to_owned();
            let mut tx = ctx.db.scoped(ctx.scope).await?;
            super::automations::asked_by_the_person(&mut tx, ctx.run_id).await?;
            drop(tx);
            let before = find(&ctx, &id).await?;
            let chosen = keys(&args);
            let start = args["start_automations"] == true;
            let choice = Choice {
                items: chosen.as_deref(),
                start,
                by_agent: true,
            };
            let after = packs::add(&ctx.db, ctx.scope, Which::Named(&id), choice)
                .await
                .map_err(refused)?;
            let added: Vec<&Item> = after
                .items
                .iter()
                .zip(&before.items)
                .filter(|(a, b)| a.state == State::There && b.state != State::There)
                .map(|(a, _)| a)
                .collect();
            let lines: Vec<String> = added.iter().map(|i| line(i)).collect();
            let automations = if !added.iter().any(|i| i.kind == Kind::Automation) {
                ""
            } else if start {
                " Its automations run from now on."
            } else {
                " Its automations are paused: the user starts each one in [Automations](/automations), or asks you to."
            };
            let connections = if added.iter().any(|i| i.kind == Kind::Connection) {
                " Its connections wait for the user's key in [APIs](/account/apis)."
            } else {
                ""
            };
            Ok(ToolOutput {
                content: format!(
                    "Added from “{}”:\n{}\n{automations}{connections} Now ask the user the two or three things you \
                     need to know for it to be useful to them.",
                    after.name,
                    lines.join("\n")
                ),
                summary: said!(
                    "Added the pack “{name}”: {n} thing(s).",
                    name = after.name,
                    n = added.len()
                ),
                subject: Subject::new("pack", &id),
            })
        })
    }
}
