//! `about_bragnan` (ADR-0111): what Bragnan does, and where each thing stands for this person now. The
//! table is [`crate::about`].

use std::sync::{Arc, LazyLock};
use std::time::Duration;

use bragnan_db::db_err;
use bragnan_providers::BoxFuture;
use serde_json::{Value, json};

use super::{Effect, Risk, Tool, ToolCtx, ToolDef, ToolError, ToolOutput};
use crate::about::{Accounts, Parts, Person, THINGS, Thing, find};
use crate::feature_requests::Here;
use crate::lookup;
use crate::sandbox_features::{self as features, Features};

pub const ABOUT: &str = "about_bragnan";

/// `initial`: the features of the sandbox on until an administrator chooses. `tools`: every tool of the
/// instance.
pub fn tool(initial: Features, here: Here, tools: Vec<&'static str>) -> Arc<dyn Tool> {
    Arc::new(About { initial, here, tools })
}

struct About {
    initial: Features,
    here: Here,
    tools: Vec<&'static str>,
}

static DEF: LazyLock<ToolDef> = LazyLock::new(|| ToolDef {
    name: ABOUT,
    title: "Look up what Bragnan can do",
    description: "What Bragnan itself does, and where each feature stands for this person now: ready, \
                  off, not set up, nothing connected, not allowed. With a link to its screen. Look here \
                  before you say that something is not possible, when they ask what you can do, or how \
                  to set something up. Without a query, the whole list in short.",
    parameters: json!({
        "type": "object",
        "properties": {
            "query": { "type": "string", "maxLength": 200, "description": "English words, e.g. calendar" }
        },
        "additionalProperties": false
    }),
    effect: Effect::Read,
    risk: Risk::Low,
    timeout: Duration::from_secs(10),
    internal: false,
    core: true,
});

/// How to use what is listed, said once.
const HOW: &str = "Link to a screen in your answer as written here, [words](/address): it opens in the app. \
                   Never invent an address. find_settings lists the settings, with their addresses.";

/// The names of what was not found: what the person means may be one of them, in other words.
fn others(found: &[&Thing]) -> String {
    if found.is_empty() {
        return String::new();
    }
    let names: Vec<&str> = THINGS
        .iter()
        .map(|t| t.name)
        .filter(|name| found.iter().all(|t| t.name != *name))
        .collect();
    format!(
        "What else Bragnan does: {}. Look one of these up before you say that something does not exist.\n",
        names.join(", ")
    )
}

impl Tool for About {
    fn def(&self) -> &ToolDef {
        &DEF
    }

    fn call(&self, ctx: ToolCtx, args: Value) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let mut tx = ctx.db.scoped(ctx.scope).await?;
            let on = features::current(&mut tx, self.initial).await?;
            let accounts = Accounts::read(&mut tx).await?;
            let has = bragnan_db::capabilities(&mut tx).await?;
            let hidden = bragnan_identity::profile::preferences(&mut tx)
                .await?
                .hidden_features;
            tx.commit().await.map_err(db_err)?;
            let here = Here {
                features: on,
                ..self.here.clone()
            };
            let parts = Parts::read(&ctx.db, &here.setup, ctx.embedder.is_some()).await?;
            let person = Person {
                here: &here,
                parts,
                accounts,
                has,
                tools: &self.tools,
                hidden: &hidden,
            };
            let query = args["query"].as_str().unwrap_or_default();
            let mut found = find(query);
            // What means the same in other words comes after what has the words.
            let texts: Vec<String> = THINGS
                .iter()
                .map(|t| format!("{}: {}", t.name, t.about))
                .collect();
            for at in lookup::by_meaning(ctx.embedder.as_deref(), query, &texts).await {
                if found.iter().all(|t| t.name != THINGS[at].name) {
                    found.push(&THINGS[at]);
                }
            }
            let lines: Vec<String> = if found.is_empty() {
                THINGS.iter().map(|t| person.line(t, false)).collect()
            } else {
                found.iter().map(|t| person.line(t, true)).collect()
            };
            Ok(ToolOutput {
                content: format!("{}\n{}{HOW}{}", lines.join("\n"), others(&found), person.hidden()),
                summary: said!("Looked up {n} features of Bragnan.", n = lines.len()),
                subject: None,
            })
        })
    }
}
