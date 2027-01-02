//! `propose_setting` (ADR-0140): when something off, or set too low, keeps the assistant from doing what it
//! was asked, it shows a card under its answer with the setting filled in. The tool only keeps the proposal:
//! it changes nothing and sends nothing. The person's click does, with the checks of the screen, and someone
//! whose role does not cover the setting sends the card to those whose role does.
//!
//! A key is never proposed, nor what decides who signs in or whose code is trusted. Once the request has read
//! outside content, a page may be behind what the model writes: no address, no list and nothing that asks for
//! a password is filled in any more, the person gets the link to the screen.

use std::sync::{Arc, LazyLock};
use std::time::Duration;

use bragnan_core::app_links;
use bragnan_core::error::Error;
use bragnan_db::db_err;
use bragnan_providers::BoxFuture;
use bragnan_settings::{Accept, Environment, Kind, texts};
use serde_json::{Map, Value, json};

use super::{Effect, Risk, Subject, Tool, ToolCtx, ToolDef, ToolError, ToolOutput};
use crate::proposals::{self, MAX_NOTE, Thing, Wanted};
use crate::settings_catalog;

pub const PROPOSE: &str = "propose_setting";

pub fn tool(environment: Environment) -> Arc<dyn Tool> {
    Arc::new(ProposeSetting { environment })
}

struct ProposeSetting {
    environment: Environment,
}

static DEF: LazyLock<ToolDef> = LazyLock::new(|| ToolDef {
    name: PROPOSE,
    title: "Propose a setting",
    description: "Shows the person a card under your answer with a setting filled in, which they accept in \
                  one click, or send to their administrators when it is not theirs to change. Use it when a \
                  setting that is off, missing or too low keeps you from doing what they asked, instead of \
                  explaining where to click: a limit, a service to set up, a preference, a part of the \
                  server to install. Call it at once, without asking whether you should: the card is the \
                  question. Nothing changes until they accept. Take the id and the fields from \
                  find_settings, or `part.` with the name of a part. `show.` with a feature that the person hid puts its screens back in their \
                  own menus. Never propose a key or a password: the \
                  person types it. One card for one need, never a change nobody needs.",
    parameters: json!({
        "type": "object",
        "properties": {
            "id": {
                "type": "string",
                "maxLength": 64,
                "description": format!(
                    "The setting's id from find_settings, a part of the server ({}), or `{}` and a feature that your \
                     instructions say they hid",
                    proposals::PARTS.map(|p| format!("{}{p}", proposals::PART)).join(", "),
                    proposals::SHOW
                )
            },
            "values": {
                "type": "object",
                "description": "The fields to change, by name; `value` for a setting of the person. For a list, only what to add: what is in it stays. Empty for a part, and for a feature to show.",
                "additionalProperties": { "type": ["string", "number", "boolean"] }
            },
            "reason": {
                "type": "string",
                "minLength": 3,
                "maxLength": MAX_NOTE,
                "description": "What it is for, in a sentence, in the person's language. Administrators may read it: leave out private details."
            }
        },
        "required": ["id", "reason"],
        "additionalProperties": false
    }),
    effect: Effect::Write,
    risk: Risk::Low,
    timeout: Duration::from_secs(10),
    internal: false,
    core: false,
});

/// Where the person does it themselves.
fn screen(thing: Thing) -> String {
    match app_links::section(thing.section()) {
        Some(path) => format!("[its screen]({path})"),
        None => "its screen".into(),
    }
}

/// Whether outside content may be behind what is proposed in a way a click could miss.
fn too_much_for_outside(thing: Thing, wanted: &Wanted) -> bool {
    proposals::accept(thing) == Accept::Password
        || matches!(thing, Thing::Instance(unit) if wanted
            .keys()
            .filter_map(|name| unit.field(name))
            .any(|f| matches!(f.kind, Kind::Text | Kind::List)))
}

impl ProposeSetting {
    /// Why nothing is proposed, for the model.
    async fn pointless(&self, ctx: &ToolCtx, thing: Thing, wanted: &Wanted) -> Result<Option<String>, Error> {
        if proposals::accept(thing) == Accept::Never {
            return Ok(Some(format!(
                "This decides who signs in or what this server trusts: it is never proposed. Tell the person \
                 what to set, and where: {}.",
                screen(thing)
            )));
        }
        if ctx.outside && too_much_for_outside(thing, wanted) {
            return Ok(Some(format!(
                "This request has read content from outside, so this is not filled in for the person. Tell \
                 them what it would bring, and where they set it themselves: {}.",
                screen(thing)
            )));
        }
        let same = match thing {
            Thing::Instance(unit) => {
                if self.environment.editable(unit).is_err() {
                    return Ok(Some(
                        "This setting is fixed by whoever runs the server, and cannot be changed from the \
                         app. Tell the person."
                            .into(),
                    ));
                }
                let stored = bragnan_settings::load(ctx.db.system(), &ctx.envelope).await?;
                if let Err(e) = proposals::fits(&self.environment, unit, &stored, wanted) {
                    let Some(f) = e.fields.first() else {
                        return Err(e);
                    };
                    return Ok(Some(format!(
                        "The server would refuse this value of `{}` ({}).{} Correct it, or give the person the \
                         way to {}.",
                        f.field,
                        f.code,
                        texts::example(unit).map_or_else(String::new, |e| format!(" It accepts `{e}`.")),
                        screen(thing)
                    )));
                }
                proposals::changes(&self.environment, unit, &stored, wanted, "en").is_empty()
            }
            Thing::Personal(setting) => {
                let now = settings_catalog::snapshot(&ctx.db, ctx.scope).await?;
                proposals::my_changes(setting, &now, wanted, "en").is_empty()
            }
            Thing::Shown(f) => {
                let mut tx = ctx.db.scoped(ctx.scope).await?;
                let now = bragnan_identity::profile::preferences(&mut tx).await?;
                tx.commit().await.map_err(db_err)?;
                if !now.hidden_features.contains(&f.id) {
                    return Ok(Some(
                        "It is in their menus already. Give them the address of its screen from about_bragnan; when \
                         it is off on this instance, that says how to ask for it."
                            .into(),
                    ));
                }
                false
            }
            Thing::Part(_) | Thing::Feature(_) => false,
        };
        Ok(same.then(|| {
            "It already has this value: something else is in the way. Look again, and tell the person.".into()
        }))
    }
}

impl Tool for ProposeSetting {
    fn def(&self) -> &ToolDef {
        &DEF
    }

    fn minds_outside_content(&self) -> bool {
        true
    }

    fn call(&self, ctx: ToolCtx, args: Value) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let id = args["id"].as_str().unwrap_or_default();
            let thing = Thing::named(id).ok_or_else(|| {
                ToolError::Invalid(format!(
                    "“{id}” cannot be proposed: look for the setting with find_settings. What only its screen \
                     changes is given as a link."
                ))
            })?;
            let empty = Map::new();
            let wanted = thing
                .check(args["values"].as_object().unwrap_or(&empty))
                .map_err(|e| ToolError::Invalid(e.message))?;
            if wanted.is_empty() && matches!(thing, Thing::Instance(_)) {
                return Err(ToolError::Invalid("Say which values to set.".into()));
            }
            if let Some(why) = self.pointless(&ctx, thing, &wanted).await? {
                return Err(ToolError::Failed(why));
            }
            keep(&ctx, thing, &wanted, args["reason"].as_str().unwrap_or_default()).await
        })
    }
}

/// Keeps a proposal that was checked, and says to the model what the person sees.
pub(super) async fn keep(
    ctx: &ToolCtx,
    thing: Thing,
    wanted: &Wanted,
    reason: &str,
) -> Result<ToolOutput, ToolError> {
    let covered = match thing.capability() {
        None => true,
        Some(capability) => {
            let mut tx = ctx.db.scoped(ctx.scope).await?;
            let covered = bragnan_db::can(&mut tx, capability).await?;
            tx.commit().await.map_err(db_err)?;
            covered
        }
    };
    let kept = proposals::propose(
        &ctx.db,
        ctx.scope,
        Some(ctx.run_id),
        thing,
        wanted,
        reason,
        ctx.outside,
    )
    .await?;
    let Some(kept) = kept else {
        return Err(ToolError::Failed(
            "The person already sent this to their administrators, who have not answered yet. Tell them so \
             and do what you can without it."
                .into(),
        ));
    };
    let next = if covered {
        "It is theirs to decide, nobody else is asked: they accept it there, or open its screen."
    } else {
        "It is not theirs to change: the card sends it to their administrators, and they are told of the \
         answer."
    };
    Ok(ToolOutput {
        content: format!(
            "A card under your answer shows “{}” filled in. {next} Nothing has changed yet: say in a sentence \
             what it would bring, never that it is done, and do what you can without it.",
            thing.name("en")
        ),
        summary: said!("Proposed a setting."),
        subject: Subject::new("proposal", kept),
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn outside_content_never_fills_in_an_address_nor_what_asks_for_a_password() {
        let of = |id: &str, values: Value| {
            let thing = Thing::named(id).unwrap();
            let wanted = thing.check(values.as_object().unwrap()).unwrap();
            too_much_for_outside(thing, &wanted)
        };
        assert!(!of("max_upload", json!({ "value": 1024 })));
        assert!(!of("theme", json!({ "value": "dark" })));
        assert!(!of("web_search", json!({ "service": "brave" })));
        assert!(of(
            "web_search",
            json!({ "service": "searxng", "searxng_url": "http://other.example" })
        ));
        assert!(of("part.voice", json!({})));
    }
}
